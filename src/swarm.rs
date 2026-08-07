// Copyright 2026 weix2026.
// Licensed under the Apache License, Version 2.0.

use anyhow::{Context, Result, bail};
use rayon::prelude::*;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
};

use crate::{config::Config, ledger, model, scope, task::TaskPack};

const MAX_BATCH_SCAN: usize = 16_384;
const SANDBOX_DIR: &str = ".langfang/rust-swarm";

#[derive(Debug, Clone)]
pub struct ResultRow {
    pub task_id: String,
    pub status: String,
    pub attempts: usize,
    pub detail: String,
    changes: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct Swarm {
    pub root: PathBuf,
    pub config: Config,
}

impl Swarm {
    pub fn run(&self, paths: &[PathBuf]) -> Result<Vec<ResultRow>> {
        let packs = self.load_packs(paths)?;
        let order = topo_order(&packs)?;
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(self.config.concurrency.max(1))
            .build()?;
        let result = pool.install(|| self.run_batches(&packs, &order));
        let _ = fs::remove_dir_all(self.root.join(SANDBOX_DIR));
        result
    }

    fn run_batches(
        &self,
        packs: &HashMap<String, TaskPack>,
        order: &[String],
    ) -> Result<Vec<ResultRow>> {
        let results = Arc::new(Mutex::new(HashMap::<String, ResultRow>::new()));
        let mut pending: HashSet<String> = order.iter().cloned().collect();
        let mut completed = HashSet::new();
        let mut failed = HashSet::new();

        while !pending.is_empty() {
            let ready: Vec<String> = order
                .iter()
                .filter(|id| {
                    pending.contains(*id)
                        && packs[*id].deps.iter().all(|d| completed.contains(d))
                        && !packs[*id].deps.iter().any(|d| failed.contains(d))
                })
                .cloned()
                .collect();
            let blocked: Vec<String> = order
                .iter()
                .filter(|id| {
                    pending.contains(*id) && packs[*id].deps.iter().any(|d| failed.contains(d))
                })
                .cloned()
                .collect();
            if !blocked.is_empty() {
                let mut out = results.lock().unwrap();
                for id in blocked {
                    pending.remove(&id);
                    failed.insert(id.clone());
                    out.insert(
                        id.clone(),
                        ResultRow {
                            task_id: id,
                            status: "blocked".into(),
                            attempts: 0,
                            detail: "dependency failed".into(),
                            changes: Vec::new(),
                        },
                    );
                }
            }
            if ready.is_empty() {
                if pending.is_empty() {
                    break;
                }
                bail!("scheduler stalled: unresolved dependency graph");
            }

            let batch = maximal_disjoint_batch(&ready, packs);
            let rows: Vec<_> = batch
                .par_iter()
                .map(|id| self.run_one(&packs[id]))
                .collect();
            let mut out = results.lock().unwrap();
            for mut row in rows {
                pending.remove(&row.task_id);
                if row.status == "pass" {
                    if let Err(error) = self.integrate(&packs[&row.task_id], &row.changes) {
                        row.status = "error".into();
                        row.detail = error.to_string();
                    }
                }
                if row.status == "pass" {
                    completed.insert(row.task_id.clone());
                } else {
                    failed.insert(row.task_id.clone());
                }
                out.insert(row.task_id.clone(), row);
            }
        }

        let mut out = Arc::try_unwrap(results)
            .unwrap()
            .into_inner()
            .unwrap()
            .into_values()
            .collect::<Vec<_>>();
        out.sort_by_key(|row| {
            order
                .iter()
                .position(|id| id == &row.task_id)
                .unwrap_or(usize::MAX)
        });
        Ok(out)
    }

    fn load_packs(&self, paths: &[PathBuf]) -> Result<HashMap<String, TaskPack>> {
        let mut packs = HashMap::new();
        for path in paths {
            let pack = TaskPack::load(path, self.config.limits.taskpack_max_bytes)?;
            if packs.insert(pack.id.clone(), pack).is_some() {
                bail!("duplicate task id");
            }
        }
        let merged = self.merged_ids();
        for pack in packs.values() {
            for dep in &pack.deps {
                if !packs.contains_key(dep) && !merged.contains(dep) {
                    bail!("task {} has unknown dependency {}", pack.id, dep);
                }
            }
        }
        validate_scope_graph(&packs)?;
        Ok(packs)
    }

    fn merged_ids(&self) -> HashSet<String> {
        Command::new("git")
            .args(["log", "--format=%s"])
            .current_dir(&self.root)
            .output()
            .ok()
            .map(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .filter_map(|line| line.strip_prefix("lf: ").map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn run_one(&self, pack: &TaskPack) -> ResultRow {
        let model = match self.config.model("weak") {
            Ok(model) => model,
            Err(error) => {
                return ResultRow {
                    task_id: pack.id.clone(),
                    status: "error".into(),
                    attempts: 0,
                    detail: error.to_string(),
                    changes: Vec::new(),
                };
            }
        };
        for attempt in 1..=self.config.limits.max_resamples.max(1) {
            let sandbox = match self.make_sandbox(&pack.id, attempt) {
                Ok(path) => path,
                Err(error) => return self.error_row(pack, attempt, error),
            };
            let prompt = render_prompt(pack, &self.config.canary);
            let result = model::call(&model.cmd, &prompt)
                .and_then(|reply| self.apply_reply(pack, &reply, &sandbox));
            let _ = fs::remove_dir_all(&sandbox);
            match result {
                Ok(changes) => {
                    let _ = ledger::record(
                        &self.root,
                        ledger::Entry {
                            task_id: pack.id.clone(),
                            attempt,
                            outcome: "pass".into(),
                            category: "ok".into(),
                            detail: String::new(),
                            ts: 0,
                        },
                    );
                    return ResultRow {
                        task_id: pack.id.clone(),
                        status: "pass".into(),
                        attempts: attempt,
                        detail: String::new(),
                        changes,
                    };
                }
                Err(error) => {
                    let detail = error.to_string();
                    let _ = ledger::record(
                        &self.root,
                        ledger::Entry {
                            task_id: pack.id.clone(),
                            attempt,
                            outcome: "fail".into(),
                            category: "worker_or_gate".into(),
                            detail: detail.clone(),
                            ts: 0,
                        },
                    );
                    if attempt == self.config.limits.max_resamples.max(1) {
                        return ResultRow {
                            task_id: pack.id.clone(),
                            status: "spec_suspect".into(),
                            attempts: attempt,
                            detail,
                            changes: Vec::new(),
                        };
                    }
                }
            }
        }
        unreachable!()
    }

    fn error_row(&self, pack: &TaskPack, attempt: usize, error: anyhow::Error) -> ResultRow {
        ResultRow {
            task_id: pack.id.clone(),
            status: "error".into(),
            attempts: attempt,
            detail: error.to_string(),
            changes: Vec::new(),
        }
    }

    fn make_sandbox(&self, task_id: &str, attempt: usize) -> Result<PathBuf> {
        let safe_id: String = task_id
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
            .collect();
        let sandbox = self
            .root
            .join(SANDBOX_DIR)
            .join(format!("{safe_id}.{attempt}"));
        fs::create_dir_all(&sandbox)?;
        copy_tree(&self.root, &sandbox, true)?;
        Ok(sandbox)
    }

    fn apply_reply(
        &self,
        pack: &TaskPack,
        reply: &Value,
        sandbox: &Path,
    ) -> Result<Vec<(String, String)>> {
        if reply.get("canary").and_then(Value::as_str) != Some(self.config.canary.as_str()) {
            bail!("canary missing");
        }
        let files = reply
            .get("files")
            .and_then(Value::as_object)
            .context("files missing")?;
        if files.is_empty() {
            bail!("files empty");
        }
        let mut changes = Vec::with_capacity(files.len());
        for (rel, content) in files {
            if !safe_relative(rel)
                || !pack
                    .paths
                    .iter()
                    .any(|scope_path| scope::path_overlap(scope_path, rel))
            {
                bail!("path out of scope: {rel}");
            }
            let text = content.as_str().context("file content must be string")?;
            let path = sandbox.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, text)?;
            changes.push((rel.clone(), text.to_owned()));
        }
        for gate in &pack.gates {
            let status = Command::new("sh")
                .arg("-c")
                .arg(gate)
                .current_dir(sandbox)
                .status()?;
            if !status.success() {
                bail!("gate failed: {gate}");
            }
        }
        Ok(changes)
    }

    fn integrate(&self, pack: &TaskPack, changes: &[(String, String)]) -> Result<()> {
        for (rel, content) in changes {
            let path = self.root.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, content)?;
        }
        let mut add = Command::new("git");
        add.args(["add", "--"]).current_dir(&self.root);
        for path in &pack.paths {
            add.arg(path);
        }
        if !add.status()?.success() {
            bail!("git add failed for {}", pack.id);
        }
        let status = Command::new("git")
            .args([
                "-c",
                "user.email=lf@local",
                "-c",
                "user.name=langfang",
                "commit",
                "-q",
                "-m",
                &format!("lf: {}", pack.id),
                "--allow-empty",
            ])
            .current_dir(&self.root)
            .status()?;
        if !status.success() {
            bail!("git commit failed for {}", pack.id);
        }
        Ok(())
    }
}

fn render_prompt(pack: &TaskPack, canary: &str) -> String {
    format!(
        "# Task {}\n{}\n## Constraints (binding)\n{}\n## Acceptance\n{}\n## Reply protocol\nRespond with JSON: {{\"files\": {{path: content}}, \"canary\": \"{}\"}}",
        pack.id,
        pack.goal,
        pack.constraints
            .iter()
            .map(|constraint| format!("- {constraint}"))
            .collect::<Vec<_>>()
            .join("\n"),
        pack.acceptance,
        canary
    )
}

fn copy_tree(source: &Path, destination: &Path, root: bool) -> Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if root && matches!(name.to_str(), Some(".git" | ".langfang" | "target")) {
            continue;
        }
        let source_path = entry.path();
        let destination_path = destination.join(&name);
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            fs::create_dir_all(&destination_path)?;
            copy_tree(&source_path, &destination_path, false)?;
        } else if file_type.is_file() {
            if fs::hard_link(&source_path, &destination_path).is_err() {
                fs::copy(&source_path, &destination_path)?;
            }
        }
    }
    Ok(())
}

fn safe_relative(path: &str) -> bool {
    let candidate = Path::new(path);
    !candidate.is_absolute()
        && !candidate
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
}

fn topo_order(packs: &HashMap<String, TaskPack>) -> Result<Vec<String>> {
    let mut indeg: HashMap<&str, usize> = packs
        .iter()
        .map(|(id, pack)| {
            (
                id.as_str(),
                pack.deps
                    .iter()
                    .filter(|dep| packs.contains_key(*dep))
                    .count(),
            )
        })
        .collect();
    let mut ready: Vec<String> = indeg
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(id, _)| (*id).to_owned())
        .collect();
    ready.sort();
    let mut out = Vec::with_capacity(packs.len());
    while let Some(id) = ready.pop() {
        out.push(id.clone());
        for (child, pack) in packs {
            if pack.deps.iter().any(|dep| dep == &id) {
                let count = indeg.get_mut(child.as_str()).unwrap();
                *count -= 1;
                if *count == 0 {
                    ready.push(child.clone());
                }
            }
        }
    }
    if out.len() != packs.len() {
        bail!("dependency cycle detected");
    }
    Ok(out)
}

fn maximal_disjoint_batch(ready: &[String], packs: &HashMap<String, TaskPack>) -> Vec<String> {
    let mut batch = Vec::new();
    for id in ready.iter().take(MAX_BATCH_SCAN) {
        if batch
            .iter()
            .all(|other| !scope::overlaps(&packs[id].paths, &packs[other].paths))
        {
            batch.push(id.clone());
        }
    }
    batch
}

fn validate_scope_graph(packs: &HashMap<String, TaskPack>) -> Result<()> {
    let scopes: HashMap<_, _> = packs
        .iter()
        .map(|(id, pack)| (id.clone(), pack.paths.clone()))
        .collect();
    for (left_id, right_id) in scope::overlap_pairs(&scopes) {
        let related = packs[&left_id].deps.iter().any(|dep| dep == &right_id)
            || packs[&right_id].deps.iter().any(|dep| dep == &left_id);
        if !related {
            bail!("tasks {left_id} and {right_id} overlap without dependency");
        }
    }
    Ok(())
}
