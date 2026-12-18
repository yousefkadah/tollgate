//! A stand-in for the model gateway, for runs whose agents call their model from Docker.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;
use std::thread::JoinHandle;

use app::config::tollgate::Tollgate;
use laravel::Application;

use super::unique_dir;

/// One listener per test application, found again by the port its config names.
static LISTENERS: Mutex<Vec<TcpListener>> = Mutex::new(Vec::new());

/// Agents run in Docker, and the gateway port is a listener the test answers itself: the
/// test application serves no real HTTP, so this stands in for it on the host.
pub fn docker_app() -> Application {
    let listener = TcpListener::bind("0.0.0.0:0").expect("a free port");
    let port = listener.local_addr().unwrap().port();
    LISTENERS.lock().unwrap().push(listener);
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_GATEWAY_PORT", port.to_string())
        .create()
}

/// Answers one request to this test application's gateway with `reply` and returns
/// what was asked: the request line, headers and body.
pub fn answer_one(reply: &'static str) -> JoinHandle<String> {
    let port = laravel::config().section::<Tollgate>().gateway_port;
    let listener = {
        let mut listeners = LISTENERS.lock().unwrap();
        let index = listeners
            .iter()
            .position(|listener| listener.local_addr().unwrap().port() == port)
            .expect("a docker_app test");
        listeners.remove(index)
    };
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("the agent calls the gateway");
        let mut reader = BufReader::new(stream);
        let mut head = String::new();
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
            head.push_str(&line);
            if line == "\r\n" || line.is_empty() {
                break;
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        write!(
            reader.get_mut(),
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )
        .unwrap();
        head + &String::from_utf8_lossy(&body)
    })
}
