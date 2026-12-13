use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::thread;

use super::*;
use crate::github::GitHubReleases;
use crate::{ExtensionError, ReleaseAsset, ReleaseSource};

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

/// Reads the request off `stream` and sends the headers of a body of `length` bytes.
fn answer(stream: &mut TcpStream, length: usize) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap() > 0 && line != "\r\n" {
        line.clear();
    }
    let headers = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n");
    stream.write_all(headers.as_bytes()).unwrap();
}

/// Sends ten bytes of a hundred and then nothing, holding the socket until told.
fn stalling_server() -> (String, mpsc::Sender<()>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/asset", listener.local_addr().unwrap());
    let (release, held) = mpsc::channel();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        answer(&mut stream, 100);
        stream.write_all(b"0123456789").unwrap();
        let _ = held.recv();
    });
    (url, release, server)
}

fn get(ureq: &Ureq, url: &str) -> io::Result<Response> {
    ureq.get(&Request {
        url: url.to_owned(),
        headers: Vec::new(),
    })
}

/// Sends every request to the local server, after `GitHubReleases` checked its address.
#[derive(Debug)]
struct Local(Ureq, String);

impl Transport for Local {
    fn get(&self, request: &Request) -> io::Result<Response> {
        self.0.get(&Request {
            url: self.1.clone(),
            headers: request.headers.clone(),
        })
    }
}

#[test]
fn a_stalled_body_times_out() {
    let (url, release, server) = stalling_server();
    let idle = Duration::from_millis(500);
    let mut response = get(&Ureq::with_idle_timeout(idle), &url).unwrap();

    let error = response.body.read_to_end(&mut Vec::new()).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{error:?}");
    release.send(()).unwrap();
    server.join().unwrap();
}

#[test]
fn a_stalled_download_fails() {
    let (url, release, server) = stalling_server();
    let ureq = Ureq::with_idle_timeout(Duration::from_millis(500));
    let github = GitHubReleases::with_transport(Box::new(Local(ureq, url)));
    let asset = ReleaseAsset {
        name: "extension.zip".into(),
        size: 100,
        api_url: "https://api.github.com/repos/o/r/releases/assets/1".into(),
        browser_url: "https://github.com/o/r/releases/download/v1/extension.zip".into(),
    };

    let cancel = AtomicBool::new(false);
    let error = github
        .download(&asset, None, &mut Vec::new(), &cancel)
        .unwrap_err();

    assert!(
        matches!(&error, ExtensionError::DownloadFailed(why) if why.contains("timed out")),
        "{error:?}"
    );
    release.send(()).unwrap();
    server.join().unwrap();
}

#[test]
fn a_slow_body_that_keeps_coming_is_not_cut_off() {
    const CHUNKS: usize = 14;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/asset", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        answer(&mut stream, CHUNKS);
        // Longer in all than the idle limit.
        for _ in 0..CHUNKS {
            thread::sleep(Duration::from_millis(200));
            stream.write_all(b"x").unwrap();
        }
    });
    let idle = Duration::from_secs(2);
    let mut response = get(&Ureq::with_idle_timeout(idle), &url).unwrap();

    let mut body = Vec::new();
    response.body.read_to_end(&mut body).unwrap();

    assert_eq!(body.len(), CHUNKS);
    server.join().unwrap();
}
