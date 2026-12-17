use crate::{
    PICTURE_LIMIT, Pair, Records, Verdict, bad, description, model_path, picture,
    server::{self, Shared},
};
use serde::Deserialize;
use serde_json::json;
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

const PAGE: &str = include_str!("viewer.html");
const MAX_BODY: usize = PICTURE_LIMIT + 65536;

enum Reply {
    Bytes(&'static str, Vec<u8>),
    File(&'static str, File),
    Error(&'static str, String),
}

fn json(data: &impl serde::Serialize) -> io::Result<Reply> {
    Ok(Reply::Bytes("application/json", serde_json::to_vec(data)?))
}

impl Reply {
    fn send(self, mut stream: TcpStream) -> io::Result<()> {
        let (status, mime, len, mut data): (_, _, _, Box<dyn Read>) = match self {
            Reply::File(mime, file) => ("200 OK", mime, file.metadata()?.len(), Box::new(file)),
            Reply::Bytes(mime, bytes) => (
                "200 OK",
                mime,
                bytes.len() as u64,
                Box::new(io::Cursor::new(bytes)),
            ),
            Reply::Error(status, error) => (
                status,
                "text/plain; charset=utf-8",
                error.len() as u64,
                Box::new(io::Cursor::new(error)),
            ),
        };
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {len}\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'\r\n\r\n"
        )?;
        io::copy(&mut data, &mut stream)?;
        Ok(())
    }
}

/// One silent pause may last this long, in either direction.
const PAUSE: Duration = Duration::from_secs(4);

/// The socket's own timeout restarts with every read, so a client that sends
/// a byte now and then could hold a worker for hours. Stop at a fixed time.
struct Until<'a> {
    socket: &'a TcpStream,
    end: Instant,
}

impl Read for Until<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.socket.set_read_timeout(Some(left.min(PAUSE)))?;
        let mut socket = self.socket;
        socket.read(buffer)
    }
}

pub(crate) fn handle(socket: TcpStream, shared: &Shared) {
    if socket
        .set_nonblocking(false)
        .and_then(|_| socket.set_write_timeout(Some(PAUSE)))
        .is_err()
    {
        return;
    }
    let reply = request(&socket, shared).unwrap_or_else(|err| match err.kind() {
        io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => {
            Reply::Error("400 Bad Request", err.to_string())
        }
        // A socket timeout is WouldBlock on Unix and TimedOut on Windows.
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Reply::Error(
            "408 Request Timeout",
            "The request took too long to arrive.".into(),
        ),
        _ => Reply::Error(
            "500 Internal Server Error",
            "Could not read or save the review. Check the project folder and try again.".into(),
        ),
    });
    let _ = reply.send(socket);
}

fn request(socket: &TcpStream, shared: &Shared) -> io::Result<Reply> {
    let Shared {
        root,
        writes,
        active,
        request_time,
    } = shared;
    let root = root.as_path();
    let mut reader = BufReader::new(Until {
        socket,
        end: Instant::now() + *request_time,
    });
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        if headers.len() >= 16384
            || reader
                .by_ref()
                .take((16384 - headers.len()) as u64)
                .read_line(&mut headers)?
                == 0
        {
            return Err(bad("incomplete or oversized HTTP headers"));
        }
    }
    let mut lines = headers.lines();
    let mut start = lines.next().unwrap_or_default().split_whitespace();
    let method = start.next();
    let url = start.next().unwrap_or_default();
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let (token, route) = path
        .strip_prefix('/')
        .and_then(|s| s.split_once('/'))
        .unwrap_or_default();
    let Some(&pair) = server::state(root)?.links.get(token) else {
        return Ok(Reply::Error(
            "403 Forbidden",
            "Invalid or expired review link.".into(),
        ));
    };
    *active.lock().unwrap() = Instant::now();
    let mut size = None;
    for line in lines.filter(|l| !l.is_empty()) {
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| bad("invalid HTTP header"))?;
        if name.eq_ignore_ascii_case("Content-Length") {
            if size.is_some() {
                return Err(bad("duplicate Content-Length"));
            }
            size = Some(
                value
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| bad("invalid Content-Length"))?,
            );
        }
        if name.eq_ignore_ascii_case("Transfer-Encoding") {
            return Err(bad("use Content-Length"));
        }
    }
    let size = size.unwrap_or(0);
    if size > MAX_BODY {
        return Ok(Reply::Error(
            "413 Content Too Large",
            "body too large, picture limit is 2 MiB".into(),
        ));
    }
    let Pair { revision, before } = pair;
    match (method, route) {
        (Some("GET"), "") => Ok(Reply::Bytes(
            "text/html; charset=utf-8",
            PAGE.as_bytes().to_vec(),
        )),
        (Some("GET"), "scene") => json(&json!({"after":description(root,revision)?,
            "before":before.map(|id|description(root,id)).transpose()?})),
        (Some("GET"), "model") => Ok(Reply::File(
            "model/gltf-binary",
            File::open(model_path(root, revision))?,
        )),
        (Some("GET"), "before") if before.is_some() => Ok(Reply::File(
            "model/gltf-binary",
            File::open(model_path(root, before.unwrap()))?,
        )),
        (Some("GET"), "pins") => json(&Records::read(root)?.visible(pair)),
        (Some("GET"), "picture") => {
            let number = query
                .strip_prefix("pin=")
                .and_then(|n| n.parse::<u64>().ok())
                .ok_or_else(|| bad("expected a pin number"))?;
            Records::read(root)?.find(pair, number)?;
            Ok(Reply::File(
                "image/png",
                File::open(root.join(picture(number)))?,
            ))
        }
        (Some("POST"), "pin" | "remove" | "answer") => {
            let mut body = vec![0; size];
            reader.read_exact(&mut body)?;
            let _guard = writes.lock().unwrap();
            let mut records = Records::read(root)?;
            match route {
                "pin" => {
                    let (line, picture) = body.split_at(
                        body.iter()
                            .position(|&b| b == b'\n')
                            .ok_or_else(|| bad("expected note JSON, newline and PNG picture"))?,
                    );
                    let note = serde_json::from_slice(line).map_err(bad)?;
                    records.add(root, &description(root, revision)?, note, &picture[1..])?;
                }
                "remove" => {
                    #[derive(Deserialize)]
                    #[serde(deny_unknown_fields)]
                    struct Remove {
                        pin: u64,
                    }
                    records.remove(
                        root,
                        pair,
                        serde_json::from_slice::<Remove>(&body).map_err(bad)?.pin,
                    )?;
                }
                _ => {
                    #[derive(Deserialize)]
                    #[serde(deny_unknown_fields)]
                    struct Answer {
                        pin: u64,
                        answer: Verdict,
                    }
                    let Answer { pin, answer } = serde_json::from_slice(&body).map_err(bad)?;
                    records.answer(root, pair, pin, answer)?;
                }
            }
            json(&records.visible(pair))
        }
        _ => Ok(Reply::Error(
            "404 Not Found",
            "Unknown review route or method.".into(),
        )),
    }
}
