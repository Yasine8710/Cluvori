//! A local fake Gemini server for tests: serves (status, body) replies in order and hands back
//! each request's first line, body and headers.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

pub fn serve(replies: Vec<(u16, String)>) -> (String, mpsc::Receiver<(String, String, String)>) {
    serve_slow(replies, Duration::ZERO)
}

/// Like `serve`, waiting `delay` before each reply (timeouts).
pub fn serve_slow(
    replies: Vec<(u16, String)>,
    delay: Duration,
) -> (String, mpsc::Receiver<(String, String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for (status, body) in replies {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = BufReader::new(stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut len = 0;
            let mut headers = String::new();
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                    break;
                }
                if let Some(v) = h.to_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
                headers.push_str(&h.to_lowercase());
            }
            let mut req = vec![0; len];
            let _ = reader.read_exact(&mut req);
            let _ = tx.send((first, String::from_utf8_lossy(&req).into_owned(), headers));
            std::thread::sleep(delay);
            let mut stream = reader.into_inner();
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (format!("http://{addr}"), rx)
}
