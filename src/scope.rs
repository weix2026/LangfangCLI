// Copyright 2026 weix2026.
// Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeSet, HashMap};

use crate::simd;

/// Scope overlap is on path components, not string prefixes:
/// `src/a` overlaps `src/a/x`, but not `src/ab`.
#[inline]
pub fn overlaps(left: &[String], right: &[String]) -> bool {
    left.iter()
        .any(|a| right.iter().any(|b| path_overlap(a, b)))
}

#[inline]
pub fn path_overlap(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    let prefix = simd::common_prefix_len(left.as_bytes(), right.as_bytes());
    if prefix == left.len() {
        return right.as_bytes().get(prefix) == Some(&b'/');
    }
    if prefix == right.len() {
        return left.as_bytes().get(prefix) == Some(&b'/');
    }
    false
}

/// Find overlapping task scopes in O(P log P + K), where P is path count and
/// K is the number of actual overlap pairs.
pub fn overlap_pairs(tasks: &HashMap<String, Vec<String>>) -> Vec<(String, String)> {
    let mut paths: Vec<(&str, &str)> = tasks
        .iter()
        .flat_map(|(task_id, values)| {
            values
                .iter()
                .map(move |path| (path.as_str(), task_id.as_str()))
        })
        .collect();
    paths.sort_unstable_by(|left, right| left.0.cmp(right.0).then(left.1.cmp(right.1)));

    let mut pairs = BTreeSet::new();
    for index in 0..paths.len() {
        let (path, task_id) = paths[index];
        let mut next = index + 1;
        while next < paths.len() {
            let (other, other_task) = paths[next];
            if !other.starts_with(path) {
                break;
            }
            if task_id != other_task && path_overlap(path, other) {
                let pair = if task_id < other_task {
                    (task_id.to_owned(), other_task.to_owned())
                } else {
                    (other_task.to_owned(), task_id.to_owned())
                };
                pairs.insert(pair);
            }
            next += 1;
        }
    }
    pairs.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_component_overlap_without_string_prefix_false_positive() {
        assert!(path_overlap("src/a", "src/a/x"));
        assert!(path_overlap("src/a", "src/a"));
        assert!(!path_overlap("src/a", "src/ab"));
    }

    #[test]
    fn indexes_only_real_overlap_pairs() {
        let tasks = HashMap::from([
            ("one".into(), vec!["src/a".into()]),
            ("two".into(), vec!["src/a/x".into()]),
            ("three".into(), vec!["src/ab".into()]),
        ]);
        assert_eq!(overlap_pairs(&tasks), vec![("one".into(), "two".into())]);
    }
}
