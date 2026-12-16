use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::time::sleep;

use crate::daemon_channel::DaemonChannel;
use crate::process::SidecarProcess;
use crate::test_support::fake_sidecar;

#[tokio::test(start_paused = true)]
async fn stderr_lines_reach_the_log_cut_to_8_kib() {
    let (mut process, mut remote) = fake_sidecar();
    let pipes = process.take_pipes().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&log);
    let (_channel, _notes, _) =
        DaemonChannel::start(pipes, Arc::new(move |line| sink.lock().unwrap().push(line)));
    remote
        .stderr
        .write_all(format!("hello\n{}\n", "e".repeat(9000)).as_bytes())
        .await
        .unwrap();
    sleep(Duration::from_millis(10)).await;

    let log = log.lock().unwrap().clone();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0], "hello");
    assert_eq!(log[1].len(), 8192);
}
