//! A stand-in for the model gateway, for runs whose agents call their model from Docker.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use app::config::tollgate::Tollgate;
use laravel::Application;
use laravel::testing::prelude::*;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};

use super::unique_dir;

/// One listener per test application, found again by the port its config names.
static LISTENERS: Mutex<Vec<TcpListener>> = Mutex::new(Vec::new());

/// Agents run in Docker, and the gateway port is a listener the test answers itself: the
/// test application serves no real HTTP, so this stands in for it on the host. It listens
/// on loopback only, as the real server does unless told otherwise.
pub fn docker_app() -> Application {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let port = listener.local_addr().unwrap().port();
    LISTENERS.lock().unwrap().push(listener);
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_GATEWAY_PORT", port.to_string())
        .create()
}

/// This test application's gateway port, taken so that only one stand-in answers it.
fn gateway_listener() -> TcpListener {
    let port = laravel::config().section::<Tollgate>().gateway_port;
    let mut listeners = LISTENERS.lock().unwrap();
    let index = listeners
        .iter()
        .position(|listener| listener.local_addr().unwrap().port() == port)
        .expect("a docker_app test");
    listeners.remove(index)
}

/// Answers one request to this test application's gateway with `reply` and returns
/// what was asked: the request line, headers and body.
pub fn answer_one(reply: &'static str) -> JoinHandle<String> {
    let listener = gateway_listener();
    std::thread::spawn(move || {
        // The relay first tries whether anything answers, and says nothing.
        let mut reader = loop {
            let (stream, _) = listener.accept().expect("the agent calls the gateway");
            let mut reader = BufReader::new(stream);
            if !reader.fill_buf().expect("a request").is_empty() {
                break reader;
            }
        };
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

/// The application's own gateway, served on this test application's gateway port.
/// Dropping it stops serving.
pub struct Served {
    /// One line per request answered: method, path with query, and status.
    pub calls: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Serves the gateway port with `app` itself, as a deployment does, so an agent in Docker
/// reaches the real gateway handler: its token, endpoint, model and tool checks, and
/// metering. Each request is answered in full and its connection closed.
pub fn serve_gateway(app: &Application) -> Served {
    let listener = gateway_listener();
    listener.set_nonblocking(true).unwrap();
    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let (app, log) = (app.clone(), calls.clone());
    let task = laravel::task::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (app, log) = (app.clone(), log.clone());
            laravel::task::spawn(async move {
                if let Some(call) = relay(&app, stream).await {
                    log.lock().unwrap().push(call);
                }
            });
        }
    });
    Served { calls, task }
}

/// Reads one HTTP/1.1 request from `stream`, hands it to `app` and writes back the reply.
async fn relay(app: &Application, mut stream: tokio::net::TcpStream) -> Option<String> {
    let (read, mut write) = stream.split();
    let mut reader = tokio::io::BufReader::new(read);
    let mut line = String::new();
    reader.read_line(&mut line).await.ok()?;
    let mut request_line = line.split_whitespace();
    let (method, target) = (request_line.next()?.to_string(), request_line.next()?.to_string());
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).await.ok()?;
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    let header = |name: &str| headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
    let mut body = Vec::new();
    if let Some(length) = header("content-length") {
        body.resize(length.parse().ok()?, 0);
        reader.read_exact(&mut body).await.ok()?;
    } else if header("transfer-encoding").is_some_and(|value| value.eq_ignore_ascii_case("chunked")) {
        loop {
            let mut size = String::new();
            reader.read_line(&mut size).await.ok()?;
            let size = usize::from_str_radix(size.trim().split(';').next()?, 16).ok()?;
            let mut chunk = vec![0; size + 2];
            reader.read_exact(&mut chunk).await.ok()?;
            if size == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..size]);
        }
    }

    let mut request = match method.as_str() {
        "POST" => app.post(&target),
        "GET" => app.get(&target),
        "PUT" => app.put(&target),
        "PATCH" => app.patch(&target),
        "DELETE" => app.delete(&target),
        _ => return Some(format!("{method} {target} unsupported")),
    };
    for (name, value) in &headers {
        // The test client frames the request itself, and an uncompressed reply can be
        // passed on as it is.
        if !matches!(
            name.as_str(),
            "host" | "content-length" | "transfer-encoding" | "connection" | "accept-encoding"
        ) {
            request = request.header(name, value);
        }
    }
    let response = request.body(body).await;
    let status = response.status();
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status.as_u16(),
        status.canonical_reason().unwrap_or("Status"),
        response.header("content-type").unwrap_or("application/octet-stream"),
        response.bytes().len()
    );
    write.write_all(head.as_bytes()).await.ok()?;
    write.write_all(response.bytes()).await.ok()?;
    write.shutdown().await.ok()?;
    Some(format!("{method} {target} {}", status.as_u16()))
}
