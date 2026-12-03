//! When a revision names the same commit, tree or blob for good: the rule both
//! caches rest on, the rebuild cache across runs and the git query cache
//! within one.
//!
//! A full object id names the same object forever, and so does its first
//! parent. Names such as HEAD or a branch can point elsewhere later. Git can
//! read a commit other than as it was made, though, through replace refs,
//! grafts, or a shallow clone's cut-off parents: then nothing counts as fixed.

use crate::util::{git, path_from_output};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

/// A full object id, SHA-1 or SHA-256.
pub(crate) fn is_id(text: &str) -> bool {
    (text.len() == 40 || text.len() == 64)
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// An object id, or its first parent (<id>^1).
pub(crate) fn is_fixed(rev: &str) -> bool {
    is_id(rev.strip_suffix("^1").unwrap_or(rev))
}

/// A walk's range starts after a fixed commit, or it has no start.
pub(crate) fn is_fixed_lower(lower: &str) -> bool {
    lower.is_empty() || is_fixed(lower)
}

/// Whether Git may read a commit other than as it was made under its id:
/// through replace refs, grafts, or a shallow clone's cut-off parents.
/// Unsure counts as yes. Asked once per directory for the process.
pub(crate) fn commits_altered() -> bool {
    static ANSWERS: LazyLock<Mutex<HashMap<PathBuf, bool>>> = LazyLock::new(Default::default);
    let directory = std::env::current_dir().unwrap_or_default();
    if let Some(&altered) = ANSWERS.lock().unwrap().get(&directory) {
        return altered;
    }
    let altered = ask_commits_altered();
    ANSWERS.lock().unwrap().insert(directory, altered);
    altered
}

fn ask_commits_altered() -> bool {
    let replaced = git(&["replace", "--list"])
        .q()
        .out()
        .is_none_or(|refs| !refs.is_empty());
    // --git-path gives GIT_GRAFT_FILE where it's set.
    let grafts = git(&[
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "info/grafts",
    ])
    .q()
    .bytes()
    .and_then(|path| path_from_output(path).ok());
    let shallow = git(&["rev-parse", "--is-shallow-repository"])
        .q()
        .out()
        .is_none_or(|shallow| shallow != "false");
    replaced || shallow || grafts.is_none_or(|file| file.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "1111111111111111111111111111111111111111";

    #[test]
    fn only_ids_and_their_first_parents_are_fixed() {
        assert!(is_fixed(A));
        assert!(is_fixed(&format!("{A}^1")));
        assert!(!is_fixed("HEAD"));
        assert!(!is_fixed("HEAD^1"));
        assert!(!is_fixed(&format!("{A}^2")));
        assert!(!is_fixed(&format!("{A}:path")));
        assert!(!is_fixed(&A[..7]));
    }

    #[test]
    fn a_walk_without_a_start_or_after_a_fixed_commit_has_a_fixed_lower() {
        assert!(is_fixed_lower(""));
        assert!(is_fixed_lower(A));
        assert!(is_fixed_lower(&format!("{A}^1")));
        assert!(!is_fixed_lower("HEAD"));
    }
}
