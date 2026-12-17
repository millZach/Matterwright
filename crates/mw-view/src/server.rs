use crate::{ENDPOINT, FOLDER, Pair, bad, http, publish};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File},
    io,
    net::{SocketAddr, TcpListener},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

/// Held for a server's whole life. A crashed server releases it.
const LIFETIME: &str = "running";
/// Held while a server is started or stopped.
const LAUNCH: &str = "launch";
const STARTUP_ERROR: &str = "review/startup-error";
const IDLE_TIME: Duration = Duration::from_secs(1800);
/// One client may take this long to send a request.
const REQUEST_TIME: Duration = Duration::from_secs(8);
/// A stopping server finishes its open requests within this time.
const STOP_TIME: Duration = Duration::from_secs(10);
/// Requests answered at once. Further connections wait in the listen queue.
const WORKERS: usize = 8;

/// What the requests of one server share.
pub(crate) struct Shared {
    pub root: PathBuf,
    /// Held while the records change.
    pub writes: Mutex<()>,
    /// When the last request with a valid link arrived.
    pub active: Mutex<Instant>,
    pub request_time: Duration,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Server {
    address: SocketAddr,
    pid: u32,
    pub links: HashMap<String, Pair>,
}

fn lock(root: &Path, name: &str) -> io::Result<File> {
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(FOLDER).join(name))
}

pub(crate) fn state(root: &Path) -> io::Result<Server> {
    Ok(serde_json::from_slice(&fs::read(root.join(ENDPOINT))?)?)
}

fn running(root: &Path) -> io::Result<bool> {
    match lock(root, LIFETIME)?.try_lock() {
        Ok(()) => Ok(false),
        Err(fs::TryLockError::WouldBlock) => Ok(true),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

/// Quote one argument of a Windows command line. A backslash before the
/// closing quote would escape it, so double the backslashes that end the text.
#[cfg(any(windows, test))]
pub(crate) fn quoted(argument: &str) -> String {
    let trailing = argument.len() - argument.trim_end_matches('\\').len();
    format!("\"{argument}{}\"", "\\".repeat(trailing))
}

// Command::spawn on Windows inherits even the caller's redirected, unused
// pipe handles. A shell or mw serve would then wait for the server to exit.
#[cfg(windows)]
fn launch(root: &Path, executable: &Path, address: SocketAddr) -> io::Result<()> {
    let app = executable
        .to_str()
        .ok_or_else(|| bad("expected UTF-8 executable path"))?;
    let root = root
        .to_str()
        .ok_or_else(|| bad("expected UTF-8 project path"))?;
    let line = format!("{} review-server {} {address}", quoted(app), quoted(root));
    let _child = winsafe::CreateProcess(
        Some(app),
        Some(&line),
        None,
        None,
        false,
        winsafe::co::CREATE::NO_WINDOW,
        &[],
        None,
        &mut winsafe::STARTUPINFO::default(),
    )
    .map_err(|e| io::Error::other(e.to_string()))?;
    Ok(())
}

#[cfg(not(windows))]
fn launch(root: &Path, executable: &Path, address: SocketAddr) -> io::Result<()> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(executable)
        .arg("review-server")
        .arg(root)
        .arg(address.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    thread::spawn(move || child.wait());
    Ok(())
}

/// Serialize starts and stops independently of the lifetime lock. A crashed
/// process releases the lifetime lock even if it leaves a stale endpoint.
pub fn start(
    root: &Path,
    executable: &Path,
    address: SocketAddr,
    pair: Pair,
) -> io::Result<(String, u32)> {
    let guard = lock(root, LAUNCH)?;
    guard.lock()?;
    let endpoint = root.join(ENDPOINT);
    // A server without its endpoint is finishing its last requests.
    let waiting = Instant::now();
    while running(root)? && !endpoint.try_exists()? {
        if waiting.elapsed() >= STOP_TIME {
            return Err(io::Error::other(
                "the review server is still stopping, try again",
            ));
        }
        thread::sleep(Duration::from_millis(20));
    }
    if !running(root)? {
        let error = root.join(STARTUP_ERROR);
        for old in [&endpoint, &error] {
            if old.try_exists()? {
                fs::remove_file(old)?;
            }
        }
        launch(root, executable, address)?;
        let start = Instant::now();
        while !endpoint.try_exists()? {
            if error.try_exists()? {
                return Err(io::Error::other(fs::read_to_string(error)?));
            }
            if start.elapsed() >= Duration::from_secs(5) {
                return Err(io::Error::other("review server startup timed out"));
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
    let mut server = state(root)?;
    if server.address.ip() != address.ip()
        || (address.port() != 0 && server.address.port() != address.port())
    {
        return Err(bad(
            "review server already uses a different address, stop it first",
        ));
    }
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    let token: String = bytes.into_iter().map(|b| format!("{b:02x}")).collect();
    server.links.insert(token.clone(), pair);
    publish(&endpoint, &server)?;
    let mut url_addr = server.address;
    if url_addr.ip().is_unspecified() {
        url_addr.set_ip(if url_addr.is_ipv4() {
            std::net::Ipv4Addr::LOCALHOST.into()
        } else {
            std::net::Ipv6Addr::LOCALHOST.into()
        });
    }
    Ok((format!("http://{url_addr}/{token}/"), server.pid))
}

pub fn stop(root: &Path) -> io::Result<bool> {
    if !root.join(FOLDER).is_dir() {
        return Ok(false);
    }
    let guard = lock(root, LAUNCH)?;
    guard.lock()?;
    if !running(root)? {
        return Ok(false);
    }
    // An earlier stop may already have removed the endpoint.
    match fs::remove_file(root.join(ENDPOINT)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let start = Instant::now();
    while running(root)? {
        if start.elapsed() > STOP_TIME {
            return Err(io::Error::other("review server stop timed out"));
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(true)
}

pub fn serve(root: &Path, address: SocketAddr) -> io::Result<()> {
    run(root, address, IDLE_TIME, REQUEST_TIME).inspect_err(|e| {
        let _ = fs::write(root.join(STARTUP_ERROR), e.to_string());
    })
}

pub(crate) fn run(
    root: &Path,
    address: SocketAddr,
    idle: Duration,
    request_time: Duration,
) -> io::Result<()> {
    let lifetime = lock(root, LIFETIME)?;
    lifetime.try_lock()?;
    let listener = TcpListener::bind(address)?;
    listener.set_nonblocking(true)?;
    let path = root.join(ENDPOINT);
    let server = Server {
        address: listener.local_addr()?,
        pid: std::process::id(),
        links: HashMap::new(),
    };
    publish(&path, &server)?;
    let launch = lock(root, LAUNCH)?;
    let mut changed = path.metadata()?.modified()?;
    let shared = Arc::new(Shared {
        root: root.to_path_buf(),
        writes: Mutex::new(()),
        active: Mutex::new(Instant::now()),
        request_time,
    });
    let mut workers: Vec<thread::JoinHandle<()>> = Vec::new();
    loop {
        workers.retain(|worker| !worker.is_finished());
        let stamp = match path.metadata() {
            Ok(metadata) => metadata.modified()?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(e),
        };
        if stamp != changed {
            changed = stamp;
            *shared.active.lock().unwrap() = Instant::now();
        }
        if workers.is_empty()
            && shared.active.lock().unwrap().elapsed() >= idle
            && launch.try_lock().is_ok()
        {
            // A new review may have arrived just before we took the lock.
            if path.metadata()?.modified()? == changed {
                fs::remove_file(&path)?;
                drop(lifetime);
                break;
            }
            launch.unlock()?;
        }
        if workers.len() == WORKERS {
            thread::sleep(Duration::from_millis(20));
            continue;
        }
        match listener.accept() {
            Ok((socket, _)) => {
                let shared = Arc::clone(&shared);
                workers.push(thread::spawn(move || http::handle(socket, &shared)));
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20))
            }
            Err(e) => return Err(e),
        }
    }
    drop(listener);
    for worker in workers {
        let _ = worker.join();
    }
    Ok(())
}
