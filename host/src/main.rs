//! Serves NexusBridge's `pack.zip` to players. Run it beside the Minecraft server.

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const MAX_CLIENTS: usize = 64;

fn respond(mut stream: TcpStream, pack: &Path) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut request = Vec::new();
    let mut chunk = [0; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut chunk)?;
        if n == 0 || request.len() > 8192 || Instant::now() > deadline {
            return Ok(());
        }
        request.extend_from_slice(&chunk[..n]);
    }
    // Only one file is ever served, whatever the request says.
    let body = request
        .starts_with(b"GET /pack.zip")
        .then(|| std::fs::read(pack).ok())
        .flatten();
    let (status, body) = match body {
        Some(body) => ("200 OK", body),
        None => ("404 Not Found", Vec::new()),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(&body)
}

fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let pack = Arc::new(PathBuf::from(
        args.next()
            .unwrap_or_else(|| "plugins/data/NexusBridge/pack.zip".into()),
    ));
    let port: u16 = args.next().and_then(|p| p.parse().ok()).unwrap_or(8163);
    let listener = TcpListener::bind(("0.0.0.0", port))?;
    println!("Serving {} on port {port} at /pack.zip", pack.display());

    let clients = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming().flatten() {
        if clients.load(Ordering::Relaxed) >= MAX_CLIENTS {
            continue;
        }
        clients.fetch_add(1, Ordering::Relaxed);
        let (pack, clients) = (pack.clone(), clients.clone());
        std::thread::spawn(move || {
            let _ = respond(stream, &pack);
            clients.fetch_sub(1, Ordering::Relaxed);
        });
    }
    Ok(())
}
