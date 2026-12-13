use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread;

use super::*;

#[test]
fn a_redirect_is_returned_and_not_followed() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut sent = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line.trim().is_empty() {
                break;
            }
            sent.push_str(&line);
        }
        let answer = format!(
            "HTTP/1.1 302 Found\r\nLocation: http://{address}/next\r\n\
             Content-Length: 4\r\nConnection: close\r\n\r\nbody"
        );
        stream.write_all(answer.as_bytes()).unwrap();
        sent
    });

    let request = Request {
        url: format!("http://{address}/first"),
        headers: vec![("Accept", "text/plain".to_owned())],
    };
    let mut response = Ureq::new().get(&request).unwrap();

    assert_eq!(response.status, 302);
    let location = ("location".to_owned(), format!("http://{address}/next"));
    assert!(response.headers.contains(&location));
    let mut body = String::new();
    response.body.read_to_string(&mut body).unwrap();
    assert_eq!(body, "body");

    let sent = server.join().unwrap().to_ascii_lowercase();
    assert!(sent.starts_with("get /first "), "{sent}");
    assert!(sent.contains("accept: text/plain"), "{sent}");
    assert!(sent.contains("user-agent: lapis-engine"), "{sent}");
}
