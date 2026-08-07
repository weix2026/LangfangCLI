// Copyright 2026 weix2026.
// Licensed under the Apache License, Version 2.0.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub task_id: String,
    pub attempt: usize,
    pub outcome: String,
    pub category: String,
    pub detail: String,
    pub ts: u64,
}

pub fn record(root: &Path, mut entry: Entry) -> Result<()> {
    entry.ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let dir = root.join(".langfang");
    fs::create_dir_all(&dir)?;
    let path = dir.join("ledger.jsonl");
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("open {}", path.display()))?;
    serde_json::to_writer(&mut file, &entry)?;
    file.write_all(b"\n")?;
    Ok(())
}

pub fn read(root: &Path) -> Result<Vec<Entry>> {
    let path = root.join(".langfang/ledger.jsonl");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(path)?;
    content
        .lines()
        .map(|line| serde_json::from_str(line).map_err(Into::into))
        .collect()
}
