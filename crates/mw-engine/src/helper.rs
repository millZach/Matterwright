use crate::{Request, Response};
use std::{
    io::{self, BufWriter, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    thread::{self, ScopedJoinHandle},
};

pub(crate) fn send(helper: &Path, project: &Path, request: &Request) -> Result<Response, String> {
    let child = Command::new(helper)
        .arg("request")
        .arg("--project")
        .arg(project)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            format!(
                "cannot start helper {} (no exit status or stderr): {e}",
                helper.display()
            )
        })?;

    exchange(child, request)
}

fn drain(mut pipe: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn drain_tail(mut pipe: impl Read) -> io::Result<Vec<u8>> {
    let mut tail = vec![0; 2048];
    let mut end = 0;
    let mut full = false;
    loop {
        match pipe.read(&mut tail[end..]) {
            Ok(0) => break,
            Ok(n) => end += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
        if end == tail.len() {
            end = 0;
            full = true;
        }
    }
    if full {
        tail.rotate_left(end);
    } else {
        tail.truncate(end);
    }
    Ok(tail)
}

fn join<T>(worker: io::Result<ScopedJoinHandle<'_, io::Result<T>>>) -> io::Result<T> {
    worker?
        .join()
        .map_err(|_| io::Error::other("helper pipe thread panicked"))?
}

fn exchange(mut child: Child, request: &Request) -> Result<Response, String> {
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    // The helper can fill either output pipe before reading a byte of the request.
    // Close each pipe in its owner and finish all I/O and wait before propagating errors.
    let (sent, stdout, stderr, status) = thread::scope(|scope| {
        let writer = thread::Builder::new().spawn_scoped(scope, move || {
            let mut input = BufWriter::new(stdin);
            serde_json::to_writer(&mut input, request)?;
            input.flush()
        });
        let errors = thread::Builder::new().spawn_scoped(scope, move || drain_tail(stderr));
        let stdout = drain(stdout);
        (join(writer), stdout, join(errors), child.wait())
    });
    let status = status.map_err(|e| format!("waiting for helper: {e}"))?;
    let stderr = stderr.map_err(|e| format!("helper ({status}), reading stderr: {e}"))?;
    let failed = |reason: &str| {
        format!(
            "helper {reason} ({status}), stderr: {}",
            String::from_utf8_lossy(&stderr).trim_end()
        )
    };
    if !status.success() {
        return Err(failed("failed"));
    }
    sent.map_err(|e| failed(&format!("request write failed: {e}")))?;
    let stdout = stdout.map_err(|e| failed(&format!("reading stdout: {e}")))?;
    // Serde also accepts positional arrays for structs. The wire format is an object.
    if !stdout.trim_ascii_start().starts_with(b"{") {
        return Err(failed("invalid response envelope"));
    }
    let response: Response =
        serde_json::from_slice(&stdout).map_err(|e| failed(&format!("invalid response: {e}")))?;
    #[derive(serde::Deserialize)]
    struct ErrorMessage {
        #[serde(rename = "message")]
        _message: String,
    }
    let valid = match (response.ok, &response.result, &response.error) {
        (true, Some(result), None) => result.get().starts_with('{'),
        (false, None, Some(error)) => {
            error.get().starts_with('{')
                && serde_json::from_str::<ErrorMessage>(error.get()).is_ok()
        }
        _ => false,
    };
    if !valid || response.id != request.id {
        return Err(failed("invalid response envelope or id"));
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stderr_storage_is_bounded_before_formatting_the_diagnostic() {
        let tail = drain_tail(io::repeat(b'x').take(256 * 1024)).unwrap();
        assert_eq!(tail.len(), 2048);
        assert_eq!(tail.capacity(), 2048);
    }

    #[test]
    fn early_output_does_not_block_a_large_request() {
        const CHILD: &str = "MW_TEST_EARLY_OUTPUT";
        if std::env::var_os(CHILD).is_some() {
            let block = vec![b'x'; 256 * 1024];
            eprintln!("discard this prefix");
            io::stderr().write_all(&block).unwrap();
            io::stdout().write_all(&block).unwrap();
            eprintln!("final marker");
            std::process::exit(23);
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "helper::tests::early_output_does_not_block_a_large_request",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let request = serde_json::from_value(serde_json::json!({
            "request":"run", "script":"x".repeat(1024 * 1024)
        }))
        .unwrap();
        let message = exchange(child, &request).unwrap_err();
        let (_, tail) = message.split_once("stderr: ").unwrap();
        assert_eq!(tail.len(), 2048 - 1); // The final LF is trimmed.
        assert!(tail.starts_with('x') && !tail.contains("discard this prefix"));
        assert!(
            message.contains("23") && message.ends_with("final marker"),
            "{message}"
        );
    }
}
