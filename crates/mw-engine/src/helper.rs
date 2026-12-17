use crate::{Request, Response};
use std::{
    io::{BufWriter, Write},
    path::Path,
    process::{Command, Stdio},
};

pub(crate) fn send(helper: &Path, project: &Path, request: &Request) -> Result<Response, String> {
    let mut child = Command::new(helper)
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

    // Close stdin before waiting. Reap the child even if it dropped the pipe early.
    let sent = (|| -> std::io::Result<()> {
        let mut input = BufWriter::new(child.stdin.take().unwrap());
        serde_json::to_writer(&mut input, request)?;
        input.flush()
    })();
    let output = child
        .wait_with_output()
        .map_err(|e| format!("waiting for helper: {e}"))?;
    let failed = |reason: &str| {
        let tail = &output.stderr[output.stderr.len().saturating_sub(2048)..];
        format!(
            "helper {reason} ({}), stderr: {}",
            output.status,
            String::from_utf8_lossy(tail).trim_end()
        )
    };
    if !output.status.success() {
        return Err(failed("failed"));
    }
    sent.map_err(|e| failed(&format!("request write failed: {e}")))?;
    let response: Response = serde_json::from_slice(&output.stdout)
        .map_err(|e| failed(&format!("invalid response: {e}")))?;
    if response.id != request.id
        || !matches!(
            (&response.ok, &response.result, &response.error),
            (true, Some(serde_json::Value::Object(_)), None) | (false, None, Some(_))
        )
    {
        return Err(failed("invalid response envelope or id"));
    }
    Ok(response)
}
