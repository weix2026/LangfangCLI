// Copyright 2026 weix2026.
// Licensed under the Apache License, Version 2.0.

use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
};

/// Process-compatible model boundary: stdin prompt, stdout JSON.
pub fn call(cmd: &[String], prompt: &str) -> Result<Value> {
    let (program, args) = cmd.split_first().context("empty model command")?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("spawn model {program}"))?;
    child
        .stdin
        .take()
        .context("model stdin unavailable")?
        .write_all(prompt.as_bytes())?;
    let output = child.wait_with_output()?;
    if !output.status.success() {
        bail!("model failed: {}", String::from_utf8_lossy(&output.stderr));
    }
    serde_json::from_slice(&output.stdout).with_context(|| {
        format!(
            "model output is not JSON: {}",
            String::from_utf8_lossy(&output.stdout[..output.stdout.len().min(300)])
        )
    })
}
