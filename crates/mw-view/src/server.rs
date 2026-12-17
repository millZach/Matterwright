use crate::{Pair, bad, http, publish};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File},
    io,
    net::{SocketAddr, TcpListener},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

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
        .open(root.join("review").join(name))
}

pub(crate) fn state(root: &Path) -> io::Result<Server> {
    Ok(serde_json::from_slice(&fs::read(
        root.join("review/server.json"),
    )?)?)
}

fn running(root: &Path) -> io::Result<bool> {
    match lock(root, "running")?.try_lock() {
        Ok(()) => Ok(false),
        Err(fs::TryLockError::WouldBlock) => Ok(true),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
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
    let line = format!(r#""{app}" review-server "{root}" {address}"#);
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
    let guard = lock(root, "launch")?;
    guard.lock()?;
    if !running(root)? {
        let endpoint = root.join("review/server.json");
        let error = root.join("review/startup-error");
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
    publish(&root.join("review/server.json"), &server)?;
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
    if !root.join("review").is_dir() {
        return Ok(false);
    }
    let guard = lock(root, "launch")?;
    guard.lock()?;
    if !running(root)? {
        return Ok(false);
    }
    fs::remove_file(root.join("review/server.json"))?;
    let start = Instant::now();
    while running(root)? {
        if start.elapsed() > Duration::from_secs(10) {
            return Err(io::Error::other("review server stop timed out"));
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(true)
}

pub fn serve(root: &Path, address: SocketAddr) -> io::Result<()> {
    run(root, address, Duration::from_secs(1800)).inspect_err(|e| {
        let _ = fs::write(root.join("review/startup-error"), e.to_string());
    })
}

pub(crate) fn run(root: &Path, address: SocketAddr, idle: Duration) -> io::Result<()> {
    let lifetime = lock(root, "running")?;
    lifetime.try_lock()?;
    let listener = TcpListener::bind(address)?;
    listener.set_nonblocking(true)?;
    let path = root.join("review/server.json");
    let server = Server {
        address: listener.local_addr()?,
        pid: std::process::id(),
        links: HashMap::new(),
    };
    publish(&path, &server)?;
    let launch = lock(root, "launch")?;
    let mut changed = path.metadata()?.modified()?;
    let active = Arc::new(Mutex::new(Instant::now()));
    let writes = Arc::new(Mutex::new(()));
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
            *active.lock().unwrap() = Instant::now();
        }
        if workers.is_empty()
            && active.lock().unwrap().elapsed() >= idle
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
        match listener.accept() {
            Ok((socket, _)) if workers.len() < 8 => {
                let root = root.to_path_buf();
                let writes = Arc::clone(&writes);
                let active = Arc::clone(&active);
                workers.push(thread::spawn(move || {
                    http::handle(socket, &root, &writes, &active)
                }));
            }
            Ok(_) => (),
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
