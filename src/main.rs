//! Copyright 2026 weix2026.
//! Licensed under the Apache License, Version 2.0.

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::{fs, path::PathBuf};

use langfang::{config::Config, ledger, swarm::Swarm};

#[derive(Parser, Debug)]
#[command(name = "langfang", version, about = "langfang native runtime")]
struct Cli {
    #[arg(short, long, default_value = ".")]
    root: PathBuf,
    #[arg(short, long)]
    concurrency: Option<usize>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Run path-partitioned task packs with a native parallel scheduler.
    Swarm { packs: Vec<PathBuf> },
    /// Show the native ledger.
    Stats,
    /// Validate that task packs can be loaded and their paths are safe.
    Check { packs: Vec<PathBuf> },
    /// Benchmark the SIMD prefix helper.
    BenchSimd {
        #[arg(default_value_t = 1_000_000)]
        iterations: usize,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let config = Config::load(&cli.root)?;
    match cli.command {
        Command::Swarm { packs } => {
            let paths = if packs.is_empty() {
                discover_packs(&cli.root.join("tasks"))?
            } else {
                packs
            };
            let mut runtime = Swarm {
                root: cli.root.clone(),
                config,
            };
            if let Some(n) = cli.concurrency {
                runtime.config.concurrency = n;
            }
            let rows = runtime.run(&paths)?;
            for row in &rows {
                println!("{}\t{}\t{}", row.task_id, row.status, row.attempts);
            }
            if rows.iter().any(|r| r.status != "pass") {
                std::process::exit(2);
            }
        }
        Command::Stats => {
            let entries = ledger::read(&cli.root)?;
            println!(
                "entries={} failures={} passes={}",
                entries.len(),
                entries.iter().filter(|e| e.outcome == "fail").count(),
                entries.iter().filter(|e| e.outcome == "pass").count()
            );
        }
        Command::Check { packs } => {
            let paths = if packs.is_empty() {
                discover_packs(&cli.root.join("tasks"))?
            } else {
                packs
            };
            for path in paths {
                let p = langfang::TaskPack::load(&path, config.limits.taskpack_max_bytes)?;
                println!("OK\t{}\t{}", p.id, p.paths.join(","));
            }
        }
        Command::BenchSimd { iterations } => {
            let a = b"src/components/very-long-component-name/file.rs";
            let b = b"src/components/very-long-component-name/other.rs";
            let start = std::time::Instant::now();
            let mut total = 0usize;
            for _ in 0..iterations {
                total += langfang::simd::common_prefix_len(a, b);
            }
            println!(
                "iterations={} total={} elapsed_us={}",
                iterations,
                total,
                start.elapsed().as_micros()
            );
        }
    }
    Ok(())
}

fn discover_packs(dir: &PathBuf) -> Result<Vec<PathBuf>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json") {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}
