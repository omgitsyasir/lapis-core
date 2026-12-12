//! Seeded noise against the parser and both kinds of connection.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::parse::parse;
use crate::test_support::{Client, PATIENCE, request, server};

/// xorshift64*: the same lines every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let value = self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 16;
        usize::try_from(value).unwrap_or(0) % bound.max(1)
    }

    fn byte(&mut self) -> u8 {
        const LIKELY: &[u8] = b"{}[]\":,0e-.\\u \r\xff\x80\x00";
        match self.below(3) {
            0 => u8::try_from(self.below(256)).unwrap_or(0),
            _ => LIKELY[self.below(LIKELY.len())],
        }
    }

    /// A broken or odd line, never one with a newline.
    fn line(&mut self, seeds: &[String]) -> Vec<u8> {
        let mut line = seeds[self.below(seeds.len())].clone().into_bytes();
        match self.below(8) {
            0 => line = (0..self.below(200)).map(|_| self.byte()).collect(),
            1 => line.truncate(self.below(line.len())),
            2 => {
                let deep = if self.below(2) == 0 { "[" } else { "{\"a\":" };
                line = deep.repeat(self.below(3000)).into_bytes();
            }
            3 => {
                let at = self.below(line.len());
                let huge = "9".repeat(self.below(500) + 1);
                line.splice(at..at, huge.into_bytes());
            }
            _ => {
                for _ in 0..=self.below(6) {
                    let (at, byte) = (self.below(line.len()), self.byte());
                    match self.below(3) {
                        0 => line[at] = byte,
                        1 => line.insert(at, byte),
                        _ => {
                            line.remove(at);
                        }
                    }
                }
            }
        }
        line.retain(|&b| b != b'\n');
        line
    }
}

fn seeds() -> Vec<String> {
    let document = include_str!("../../../protocol/v1/lapis-ipc.md");
    let examples = document.lines().filter_map(|l| l.strip_prefix("> "));
    let mut seeds: Vec<String> = examples.map(str::to_owned).collect();
    seeds.push(request(1, "hello", serde_json::json!({"token": "nobody"})));
    seeds
}

#[test]
fn the_parser_takes_anything() {
    let (mut rng, seeds) = (Rng(0x1a915), seeds());
    for _ in 0..20_000 {
        let _ = parse(&rng.line(&seeds));
    }
}

#[tokio::test]
async fn a_server_fed_noise_still_answers() {
    let (server, _, endpoint) = server().await;
    let (mut rng, seeds) = (Rng(0x5eed), seeds());

    for _ in 0..5000 {
        let mut stranger = Client::connect(&endpoint).await;
        stranger.try_send(&rng.line(&seeds)).await;
        assert_eq!(stranger.rest().await, b"");
    }

    let Client {
        mut reader,
        mut writer,
    } = Client::hello(&endpoint, 1).await;
    // Read what comes back, or the answers would stall the server.
    let reading = tokio::spawn(async move {
        let mut sink = Vec::new();
        let _ = reader.read_to_end(&mut sink).await;
    });
    for _ in 0..5000 {
        let mut line = rng.line(&seeds);
        line.extend_from_slice(b"\n");
        let sent = tokio::time::timeout(PATIENCE, writer.write_all(&line)).await;
        sent.expect("the write stalled").expect("closed");
    }
    reading.abort();
    tokio::time::sleep(Duration::from_millis(10)).await;

    let mut fresh = Client::hello(&endpoint, 2).await;
    let line = request(9, "saveFlush", serde_json::json!({"platform": "steam"}));
    assert_eq!(fresh.ask(&line).await["id"], 9);
    server.shutdown().await;
}
