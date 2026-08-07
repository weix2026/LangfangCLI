// Copyright 2026 weix2026.
// Licensed under the Apache License, Version 2.0.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Debug, Clone, Deserialize)]
pub struct ModelConfig {
    pub cmd: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Limits {
    #[serde(default = "default_resamples")]
    pub max_resamples: usize,
    #[serde(default = "default_task_bytes")]
    pub taskpack_max_bytes: u64,
}

fn default_resamples() -> usize {
    3
}
fn default_task_bytes() -> u64 {
    16_000
}

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub models: BTreeMap<String, ModelConfig>,
    #[serde(default)]
    pub limits: Limits,
    #[serde(default = "default_canary")]
    pub canary: String,
    #[serde(default)]
    pub required_env: Vec<String>,
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
}

fn default_canary() -> String {
    "#k7".to_owned()
}
fn default_concurrency() -> usize {
    32
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_resamples: default_resamples(),
            taskpack_max_bytes: default_task_bytes(),
        }
    }
}

impl Config {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join("langfang.json");
        let bytes = fs::read(&path).with_context(|| format!("read {}", path.display()))?;
        serde_json::from_slice(&bytes).with_context(|| format!("parse {}", path.display()))
    }

    pub fn model(&self, role: &str) -> Result<&ModelConfig> {
        self.models
            .get(role)
            .with_context(|| format!("missing model role: {role}"))
    }
}
