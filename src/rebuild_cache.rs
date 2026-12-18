//! What the rebuild computed already, in the words of the rebuild module:
//! walks' steps, rebuilds, published trees and the last nested rebuilds.
//! The first three are kept by their inputs, their key: the same inputs
//! read the kept result, new ones compute it and keep it.
//!
//! - **Steps** ([`StepKey`]): where earlier runs' walks ended, kept in the
//!   file `splice-rebuilds` in the repository's common Git directory, so a
//!   rebuild only walks the commits added since (#245). Only a walk's last
//!   step is kept, which a later walk on the same branch goes on from. Keys
//!   never change meaning, so nothing needs forgetting, except where Git
//!   reads some commits as others, through replace refs or grafts, or hides
//!   parents, in a shallow clone: then nothing is kept in the file, as Git
//!   doesn't use its commit-graph file then either. Losing the file costs
//!   time only: each step is computed again.
//! - **Rebuilds** ([`RebuildKey`]) and **published trees**
//!   ([`PublishedTreeKey`]): kept in memory, until the command ends,
//!   fetches, pushes or makes a synced commit again, even where Git reads
//!   commits as others: a command sees the same replace refs throughout. A
//!   splice inside another is rebuilt at the same commit for each splice
//!   around it, and for each commit of their walks; each walk of a splice
//!   around it asks for its published tree again. Rebuilds aren't kept in the file: the steps are, and a
//!   later run goes on from them. A fetch or push updates the upstreams'
//!   refs, which tell whether an upstream rewrote a commit, so a rebuild
//!   can come out differently after one.
//! - **Last nested rebuilds** ([`LastNestedRebuild`]): in memory too, and
//!   not by their inputs but one per splice inside another: its latest
//!   rebuild for a published tree of the splice around it. That splice's
//!   walk asks for the next commit next, and the rebuild walks on from the
//!   latest one instead of from the last sync.

use crate::trace::trace;
use crate::util::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[cfg(test)]
pub(crate) mod diagram;

/// The file's format. A file of another one is started over.
const VERSION: u32 = 4;
/// Started over past this many steps, so the file can't grow without bound.
const MAX_STEPS: usize = 10_000;

/// A step of a walk of splice <path>: the monorepo commit <at>, reached by
/// walking the commits after <after>, onto upstream commit <onto>. Its value
/// is the rebuilt commit after that step.
#[derive(Hash, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StepKey {
    pub path: String,
    /// Nothing: the walk makes a new root commit.
    pub onto: String,
    /// Nothing: the walk starts at the monorepo's first commit.
    pub after: String,
    pub at: String,
}

#[derive(Default)]
pub(crate) struct RebuildCache {
    file: Option<PathBuf>,
    /// The rebuilt commit after each step.
    steps: HashMap<StepKey, String>,
    rebuilds: HashMap<RebuildKey, Rebuilt>,
    published_trees: HashMap<PublishedTreeKey, PublishedTree>,
    /// By the nested splice's path.
    nested_rebuilds: HashMap<String, LastNestedRebuild>,
}

/// The latest rebuild of a splice inside another: at monorepo commit <at>,
/// whose last sync is <last_sync>.
#[derive(Clone)]
pub(crate) struct LastNestedRebuild {
    pub last_sync: String,
    pub at: String,
    pub without_synced: bool,
    pub rebuilt: Option<String>,
}

/// The rebuild of splice <path> at monorepo commit <at>, for the splice
/// that is <name> in HEAD.
#[derive(Hash, PartialEq, Eq)]
pub(crate) struct RebuildKey {
    pub path: String,
    /// A fixed revision, see [`is_fixed`].
    pub at: String,
    /// The splice's path in HEAD, whose upstreams tell whether one rewrote
    /// a commit; and its name in messages.
    pub name: String,
    pub without_synced: bool,
}

/// The rebuilt commit, and the monorepo commit the rebuild starts from: the
/// last sync, or the mount before any sync.
pub(crate) type Rebuilt = (Option<String>, Option<String>);

/// The published tree of splice <path>'s content tree <content_tree> at
/// monorepo commit <at>: each splice inside recorded at its rebuild, which
/// depends on `without_synced` too.
#[derive(Hash, PartialEq, Eq)]
pub(crate) struct PublishedTreeKey {
    pub path: String,
    /// A fixed revision, see [`is_fixed`].
    pub at: String,
    pub content_tree: String,
    pub without_synced: bool,
}

/// The published tree, and whether there are splices inside it.
pub(crate) type PublishedTree = (String, bool);

/// A full object id, SHA-1 or SHA-256.
pub(crate) fn is_id(text: &str) -> bool {
    (text.len() == 40 || text.len() == 64)
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// A commit named by an id, or by its first parent. Anything else, such as
/// HEAD, could name another commit later.
pub(crate) fn is_fixed(rev: &str) -> bool {
    is_id(rev.strip_suffix("^1").unwrap_or(rev))
}

/// A walk's range starts after a fixed commit, or it has no start.
pub(crate) fn is_fixed_after(after: &str) -> bool {
    after.is_empty() || is_fixed(after)
}

/// The file, in JSON: each step as a pair of its key and its rebuilt commit,
/// since a JSON object's keys are strings.
#[derive(Serialize, Deserialize)]
struct File<Steps> {
    version: u32,
    steps: Steps,
}

/// The steps in <data>; None if it isn't such a file. A wrong key never
/// matches, and a wrong rebuilt commit isn't found, which costs a full walk.
fn parse(data: &[u8]) -> Option<HashMap<StepKey, String>> {
    let file: File<Vec<(StepKey, String)>> = serde_json::from_slice(data).ok()?;
    (file.version == VERSION).then(|| file.steps.into_iter().collect())
}

fn write(steps: &HashMap<StepKey, String>) -> Option<Vec<u8>> {
    let steps: Vec<_> = steps.iter().collect();
    serde_json::to_vec(&File {
        version: VERSION,
        steps,
    })
    .ok()
}

/// Whether Git may read a commit other than as it was made under its id:
/// through replace refs, grafts, or a shallow clone's cut-off parents.
/// Unsure counts as yes.
fn commits_altered() -> bool {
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

impl RebuildCache {
    pub(crate) fn load() -> Self {
        if commits_altered() {
            return Self::default();
        }
        let Some(dir) = git(&["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .q()
            .bytes()
            .and_then(|dir| path_from_output(dir).ok())
        else {
            return Self::default();
        };
        let file = dir.join("splice-rebuilds");
        let steps = std::fs::read(&file)
            .ok()
            .and_then(|data| parse(&data))
            .filter(|steps| steps.len() <= MAX_STEPS)
            .unwrap_or_default();
        Self {
            file: Some(file),
            steps,
            rebuilds: HashMap::new(),
            published_trees: HashMap::new(),
            nested_rebuilds: HashMap::new(),
        }
    }

    pub(crate) fn get(&self, key: &StepKey) -> Option<&String> {
        self.steps.get(key)
    }

    /// Forgets what's kept in memory so far, because of <why>.
    pub(crate) fn forget_rebuilds(&mut self, why: &str) {
        let rebuilds = self.rebuilds.len() + self.nested_rebuilds.len();
        let trees = self.published_trees.len();
        if rebuilds + trees > 0 {
            let count =
                |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
            trace(|| {
                format!(
                    "forgot {} and {}: {why}",
                    count(rebuilds, "rebuild"),
                    count(trees, "published tree")
                )
            });
        }
        self.rebuilds.clear();
        self.published_trees.clear();
        self.nested_rebuilds.clear();
    }

    pub(crate) fn rebuilt(&self, key: &RebuildKey) -> Option<&Rebuilt> {
        self.rebuilds.get(key)
    }

    pub(crate) fn remember_rebuild(&mut self, key: RebuildKey, rebuilt: Rebuilt) {
        self.rebuilds.insert(key, rebuilt);
    }

    pub(crate) fn published_tree(&self, key: &PublishedTreeKey) -> Option<&PublishedTree> {
        self.published_trees.get(key)
    }

    pub(crate) fn last_nested_rebuild(&self, path: &str) -> Option<&LastNestedRebuild> {
        self.nested_rebuilds.get(path)
    }

    pub(crate) fn remember_nested_rebuild(&mut self, path: String, rebuild: LastNestedRebuild) {
        self.nested_rebuilds.insert(path, rebuild);
    }

    pub(crate) fn remember_published_tree(&mut self, key: PublishedTreeKey, tree: PublishedTree) {
        self.published_trees.insert(key, tree);
    }

    /// Adds the step and writes the file again, whole. Failing to is no
    /// error: the next run computes the steps again. Two runs writing at once
    /// keep the steps of the one that renames last.
    pub(crate) fn remember(&mut self, key: StepKey, rebuilt: String) {
        let Some(file) = &self.file else { return };
        self.steps.insert(key, rebuilt);
        let Some(bytes) = write(&self.steps) else {
            return;
        };
        let temporary = file.with_extension(format!("{}.tmp", std::process::id()));
        if std::fs::write(&temporary, bytes).is_err() || std::fs::rename(&temporary, file).is_err()
        {
            let _ = std::fs::remove_file(&temporary);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "1111111111111111111111111111111111111111";
    const B: &str = "2222222222222222222222222222222222222222";

    fn key() -> StepKey {
        StepKey {
            path: "vendor/a b".into(),
            onto: A.into(),
            after: format!("{B}^1"),
            at: B.into(),
        }
    }

    fn file() -> Vec<u8> {
        write(&HashMap::from([(key(), A.to_string())])).unwrap()
    }

    #[test]
    fn a_written_step_reads_back() {
        assert_eq!(parse(&file()).unwrap()[&key()], A);
    }

    #[test]
    fn a_file_cut_off_of_another_version_or_not_json_is_ignored() {
        let data = file();
        for cut in 1..data.len() {
            assert!(parse(&data[..data.len() - cut]).is_none(), "cut {cut}");
        }
        let other = String::from_utf8(data)
            .unwrap()
            .replace(&format!("\"version\":{VERSION}"), "\"version\":2");
        assert!(parse(other.as_bytes()).is_none());
        assert!(parse(b"git-splice rebuilds 2\n").is_none());
    }

    #[test]
    fn only_ids_and_their_first_parents_are_fixed_afters() {
        assert!(is_fixed_after(""));
        assert!(!is_fixed(""));
        assert!(is_fixed_after(A));
        assert!(is_fixed_after(&format!("{A}^1")));
        assert!(!is_fixed_after("HEAD"));
        assert!(!is_fixed_after(&format!("{A}^2")));
        assert!(!is_fixed_after(&A[..7]));
    }
}
