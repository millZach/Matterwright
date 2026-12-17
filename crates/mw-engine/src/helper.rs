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
        let errors = thread::Builder::new().spawn_scoped(scope, move || drain(stderr));
        let stdout = drain(stdout);
        (join(writer), stdout, join(errors), child.wait())
    });
    let status = status.map_err(|e| format!("waiting for helper: {e}"))?;
    let stderr = stderr.map_err(|e| format!("helper ({status}), reading stderr: {e}"))?;
    let failed = |reason: &str| {
        let tail = &stderr[stderr.len().saturating_sub(2048)..];
        format!(
            "helper {reason} ({status}), stderr: {}",
            String::from_utf8_lossy(tail).trim_end()
        )
    };
    if !status.success() {
        return Err(failed("failed"));
    }
    sent.map_err(|e| failed(&format!("request write failed: {e}")))?;
    let stdout = stdout.map_err(|e| failed(&format!("reading stdout: {e}")))?;
    let response: Response =
        serde_json::from_slice(&stdout).map_err(|e| failed(&format!("invalid response: {e}")))?;
    let valid = match (response.ok, &response.result, &response.error) {
        (true, Some(result), None) => result.get().starts_with('{'),
        (false, None, Some(_)) => true,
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
    fn early_output_does_not_block_a_large_request() {
        const CHILD: &str = "MW_TEST_EARLY_OUTPUT";
        if std::env::var_os(CHILD).is_some() {
            let block = vec![b'x'; 256 * 1024];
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
        assert!(
            message.contains("23") && message.ends_with("final marker"),
            "{message}"
        );
    }
}
