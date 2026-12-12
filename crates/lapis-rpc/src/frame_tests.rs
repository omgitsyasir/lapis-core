use tokio::io::BufReader;

use super::*;

async fn lines(input: &[u8]) -> (Vec<Vec<u8>>, Option<io::ErrorKind>) {
    // A small buffer, so that lines come in pieces.
    let mut reader = BufReader::with_capacity(7, input);
    let (mut all, mut line) = (Vec::new(), Vec::new());
    loop {
        match read_line(&mut reader, &mut line).await {
            Ok(true) => all.push(line.clone()),
            Ok(false) => return (all, None),
            Err(error) => {
                assert!(line.len() <= MAX_LINE);
                return (all, Some(error.kind()));
            }
        }
    }
}

#[tokio::test]
async fn lines_end_at_newlines() {
    let (all, error) = lines(b"one\n\ntwo two two\n").await;
    assert_eq!(all, [&b"one"[..], b"", b"two two two"]);
    assert_eq!(error, None);

    let (all, error) = lines(b"one\ncut").await;
    assert_eq!(all, [b"one"]);
    assert_eq!(error, Some(io::ErrorKind::UnexpectedEof));
}

#[tokio::test]
async fn a_line_may_be_as_long_as_the_limit_and_no_longer() {
    let mut input = vec![b'a'; MAX_LINE];
    input.push(b'\n');
    let (all, error) = lines(&input).await;
    assert_eq!(all.first().map(Vec::len), Some(MAX_LINE));
    assert_eq!(error, None);

    input.insert(0, b'a');
    let (all, error) = lines(&input).await;
    assert!(all.is_empty());
    assert_eq!(error, Some(io::ErrorKind::InvalidData));
}
