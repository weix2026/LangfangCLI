// Copyright 2026 weix2026.
// Licensed under the Apache License, Version 2.0.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TaskPack {
    pub id: String,
    pub goal: String,
    #[serde(default)]
    pub constraints: Vec<String>,
    #[serde(default)]
    pub forbidden: Vec<String>,
    #[serde(default)]
    pub deps: Vec<String>,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub context_files: Vec<String>,
    #[serde(default = "default_acceptance")]
    pub acceptance: String,
    #[serde(default)]
    pub gates: Vec<String>,
}

fn default_acceptance() -> String {
    "all gates must pass".to_owned()
}

impl TaskPack {
    pub fn load(path: &Path, max_bytes: u64) -> Result<Self> {
        let bytes = fs::read(path).with_context(|| format!("read task pack {}", path.display()))?;
        if bytes.len() as u64 > max_bytes {
            bail!("task pack {} exceeds {} bytes", path.display(), max_bytes);
        }
        let pack: Self = serde_json::from_slice(&bytes)
            .with_context(|| format!("parse task pack {}", path.display()))?;
        pack.validate()?;
        Ok(pack)
    }

    pub fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty() {
            bail!("task id is empty");
        }
        if self.goal.trim().is_empty() {
            bail!("task {} has empty goal", self.id);
        }
        if self.paths.is_empty() {
            bail!("task {} requires paths", self.id);
        }
        if self.gates.is_empty() {
            bail!("task {} requires gates", self.id);
        }
        for path in &self.paths {
            validate_relative(path).with_context(|| format!("task {} path", self.id))?;
        }
        Ok(())
    }

    pub fn path_bufs(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.paths.iter().map(PathBuf::from)
    }
}

fn validate_relative(path: &str) -> Result<()> {
    let p = Path::new(path);
    if p.is_absolute()
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        bail!("path must be relative and cannot contain ..: {path}");
    }
    Ok(())
}
