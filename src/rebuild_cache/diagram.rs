//! The cache drawn as text, for tests: what it holds, and when it forgets.

use super::RebuildCache;
use crate::context::ExecutionContext;
use crate::test_support::git;

impl RebuildCache {
    /// What the cache holds, a line per entry, with each id as <name> has
    /// it: the walks' steps kept in the file, then the rebuilds, published
    /// trees and last nested rebuilds kept in memory.
    pub(crate) fn diagram(&self, name: impl Fn(&str) -> String) -> String {
        let name = |id: &str| {
            if id.is_empty() {
                "-".to_string()
            } else {
                name(id)
            }
        };
        let without = |without_synced: bool| {
            if without_synced {
                " without synced"
            } else {
                ""
            }
        };
        let steps: Vec<String> = self
            .steps
            .iter()
            .map(|(key, rebuilt)| {
                format!(
                    "  {} at {}, walking the commits after {} onto {} -> {}",
                    key.path,
                    name(&key.at),
                    name(&key.after),
                    name(&key.onto),
                    name(rebuilt)
                )
            })
            .collect();
        let rebuilds: Vec<String> = self
            .rebuilds
            .iter()
            .map(|(key, (rebuilt, start))| {
                format!(
                    "  {} at {}{} -> {}, from {}",
                    key.path,
                    name(&key.at),
                    without(key.without_synced),
                    name(rebuilt.as_deref().unwrap_or_default()),
                    name(start.as_deref().unwrap_or_default())
                )
            })
            .collect();
        let published_trees: Vec<String> = self
            .published_trees
            .iter()
            .map(|(key, (tree, inside))| {
                format!(
                    "  {} at {}{}: {} -> {}{}",
                    key.path,
                    name(&key.at),
                    without(key.without_synced),
                    name(&key.content_tree),
                    name(tree),
                    if *inside { ", splices inside" } else { "" }
                )
            })
            .collect();
        let nested_rebuilds: Vec<String> = self
            .nested_rebuilds
            .iter()
            .map(|(path, last)| {
                format!(
                    "  {path} at {}{}, last synced at {} -> {}",
                    name(&last.at),
                    without(last.without_synced),
                    name(&last.last_sync),
                    name(last.rebuilt.as_deref().unwrap_or_default())
                )
            })
            .collect();
        let section = |title: &str, mut lines: Vec<String>| {
            lines.sort();
            if lines.is_empty() {
                lines.push("  none".to_string());
            }
            format!("{title}\n{}", lines.join("\n"))
        };
        [
            section("walks' last steps, in the file:", steps),
            section("rebuilds, in memory:", rebuilds),
            section("published trees, in memory:", published_trees),
            section("last nested rebuilds, in memory:", nested_rebuilds),
        ]
        .join("\n")
    }

    pub(crate) fn rebuilds_kept(&self) -> usize {
        self.rebuilds.len()
    }

    pub(crate) fn published_trees_kept(&self) -> usize {
        self.published_trees.len()
    }
}

/// An id as the diagram names it: a monorepo commit by its message, a
/// rebuilt one as A(message) or B(message), by its splice, and a tree by
/// its files, with the commit each .splice records. Telling A from B
/// relies on the splices of `mount_nested_splices`: only A's rebuilt
/// commits have the folder `b`.
fn name(id: &str) -> String {
    let object = id.trim_end_matches("^1");
    let parent = &id[object.len()..];
    if git(&["cat-file", "-t", object]) == "tree" {
        let files = git(&["ls-tree", "-r", "--format=%(path) %(objectname)", object]);
        let files: Vec<String> = files
            .lines()
            .map(|line| {
                let (path, blob) = line.split_once(' ').unwrap();
                let text = git(&["cat-file", "blob", blob]);
                if !path.ends_with(".splice") {
                    return format!("{path}: {text}");
                }
                let commit = text
                    .lines()
                    .find_map(|line| line.trim().strip_prefix("commit = "))
                    .map_or("-".to_string(), name);
                format!("{path}: records {commit}")
            })
            .collect();
        return format!("{{{}}}", files.join(", "));
    }
    let message = git(&["log", "-1", "--format=%s", object]);
    let in_monorepo = std::process::Command::new("git")
        .args(["merge-base", "--is-ancestor", object, "HEAD"])
        .status()
        .unwrap()
        .success();
    if in_monorepo {
        return format!("{message:?}{parent}");
    }
    let splice = if git(&["ls-tree", "--name-only", object, "b"]).is_empty() {
        "B"
    } else {
        "A"
    };
    format!("{splice}({message}){parent}")
}

/// Compares the rebuild cache, drawn with [`name`], to `expected`. Needs
/// the setup of `mount_nested_splices`.
pub(crate) fn assert_cache_diagram(
    context: &mut ExecutionContext,
    checkpoint: &str,
    expected: &str,
) {
    let diagram = context.rebuild_cache().diagram(name);
    println!("\n{checkpoint}\n{diagram}\n");
    assert_eq!(
        diagram, expected,
        "{checkpoint}: observed cache:\n{diagram}"
    );
}
