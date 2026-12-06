//! State shared by the operations in one execution.

use crate::execution::ExecutionEvent;
use crate::rebuild_cache::RebuildCache;
use crate::repo::STATE_FILE;
use crate::util::*;
use std::collections::HashMap;

type Observer = Box<dyn FnMut(&ExecutionEvent) + Send + Sync>;

/// State shared by the operations run in one repository. Use a new context
/// for another repository: it reads the rebuild cache of the first one.
#[derive(Default)]
pub struct ExecutionContext {
    observer: Option<Observer>,
    content_trees: HashMap<String, String>,
    pub(crate) supplied_rebuilds: HashMap<String, String>,
    rebuild_cache: Option<RebuildCache>,
    left_out: Vec<String>,
}

impl ExecutionContext {
    pub fn new() -> Self {
        Self::default()
    }

    /// The splices the last command failed for or left out, e.g. the ones a
    /// command over every splice leaves out because they are in the tree of
    /// a .splice that can't be read. Each says why as it happens; the
    /// command fails once it is done, naming them all.
    pub fn left_out(&self) -> &[String] {
        &self.left_out
    }

    /// <code>, or a failure if an operation left a splice out.
    pub fn exit_code(&self, code: i32) -> i32 {
        if self.left_out.is_empty() {
            code
        } else {
            code.max(1)
        }
    }

    /// Starts a command: what an earlier one left out is no longer its
    /// concern, and its rebuilds may differ now, e.g. after a fetch.
    pub(crate) fn start_command(&mut self) {
        self.left_out.clear();
        self.forget_rebuilds();
    }

    /// Forgets the rebuilds kept so far: a fetch or push can change them.
    pub(crate) fn forget_rebuilds(&mut self) {
        if let Some(cache) = &mut self.rebuild_cache {
            cache.forget_rebuilds();
        }
    }

    pub(crate) fn leave_out(&mut self, path: &str) {
        if !self.left_out.iter().any(|left| left == path) {
            self.left_out.push(path.to_string());
        }
    }

    /// Observes completed steps synchronously. No observer is installed by default.
    ///
    /// Configure progress reporting before passing the context to an operation:
    ///
    /// ```
    /// use git_splice::context::ExecutionContext;
    /// use git_splice::execution::ExecutionEvent;
    ///
    /// let mut context = ExecutionContext::new();
    /// context.set_observer(|event| {
    ///     if let ExecutionEvent::AfterPush { path, commit } = event {
    ///         eprintln!("Published {path} at {commit}");
    ///     }
    /// });
    /// // Pass &mut context to a library operation, then disable reporting.
    /// context.clear_observer();
    /// ```
    pub fn set_observer(&mut self, observer: impl FnMut(&ExecutionEvent) + Send + Sync + 'static) {
        self.observer = Some(Box::new(observer));
    }

    pub fn clear_observer(&mut self) {
        self.observer = None;
    }

    pub(crate) fn emit(&mut self, event: ExecutionEvent) {
        if let Some(observer) = &mut self.observer {
            observer(&event);
        }
    }

    /// The rebuilt commits of earlier runs, read on first use.
    pub(crate) fn rebuild_cache(&mut self) -> &mut RebuildCache {
        self.rebuild_cache.get_or_insert_with(RebuildCache::load)
    }

    /// Folder tree <tree> without its state file. The same folder tree recurs
    /// in every commit that doesn't touch it.
    pub(crate) fn strip_state_tree(&mut self, tree: &str) -> Res<String> {
        if let Some(stripped) = self.content_trees.get(tree) {
            return Ok(stripped.clone());
        }
        // NUL-separated throughout: a file name may contain anything but NUL.
        let entries = git(&["ls-tree", "-z", tree]).bytes().ok_or(Fail::Soft)?;
        let mut stripped: Vec<u8> = Vec::new();
        let mut found = false;
        for entry in entries.split(|&byte| byte == 0).filter(|e| !e.is_empty()) {
            let name = entry
                .iter()
                .position(|&byte| byte == b'\t')
                .map_or(entry, |tab| &entry[tab + 1..]);
            if name == STATE_FILE.as_bytes() {
                found = true;
            } else {
                stripped.extend_from_slice(entry);
                stripped.push(0);
            }
        }
        let result = if found {
            git(&["mktree", "-z"])
                .input(stripped)
                .out()
                .ok_or(Fail::Soft)?
        } else {
            tree.to_string()
        };
        self.content_trees.insert(tree.to_string(), result.clone());
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::{Kind, Repo, Uncommitted};
    use crate::util::test_repo::{git, mount_splice, with_repository};

    fn rebuilt(context: &mut ExecutionContext) -> String {
        let mut repo = Repo::new(context, Default::default());
        repo.open().unwrap();
        repo.rebuild_splice("vendor/a", "HEAD").unwrap().unwrap()
    }

    /// Splice vendor/a with vendor/a/b inside, both mounted in commit
    /// "mount"; then "change b" changes b.
    fn mount_nested_splices() {
        for (dir, id) in [("vendor/a", "a"), ("vendor/a/b", "b")] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(
                format!("{dir}/.splice"),
                format!("[splice]\n id = {id}\n[upstream \"origin\"]\n url = ../{id}.git\n"),
            )
            .unwrap();
            std::fs::write(format!("{dir}/file"), "one").unwrap();
        }
        git(&["add", "."]);
        git(&["commit", "-qm", "mount"]);
        std::fs::write("vendor/a/b/file", "two").unwrap();
        git(&["commit", "-qam", "change b"]);
    }

    /// An id as the diagram names it: a monorepo commit by its message, a
    /// rebuilt one as A(message) or B(message), by its splice, and a tree by
    /// its files, with the commit each .splice records.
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

    fn assert_cache_diagram(context: &mut ExecutionContext, checkpoint: &str, expected: &str) {
        let diagram = context.rebuild_cache().diagram(name);
        println!("\n{checkpoint}\n{diagram}\n");
        assert_eq!(
            diagram, expected,
            "{checkpoint}: observed cache:\n{diagram}"
        );
    }

    #[test]
    fn the_rebuild_cache_keeps_walks_in_its_file_and_whole_rebuilds_until_a_fetch() {
        with_repository(|| {
            mount_nested_splices();
            let head = git(&["rev-parse", "HEAD"]);
            let mut context = ExecutionContext::new();
            let mut repo = Repo::new(&mut context, Default::default());
            repo.open().unwrap();
            repo.rebuild_splice("vendor/a", &head).unwrap();
            assert_cache_diagram(
                repo.context,
                "a rebuilt at \"change b\"",
                r#"walks' last steps, in the file:
  vendor/a/b: onto -, commits after -, up to "mount" -> B(mount)
whole rebuilds, in memory:
  vendor/a at "change b" -> A(change b), from "mount"
  vendor/a/b at "mount" -> B(mount), from "mount"
folder trees, in memory:
  vendor/a at "change b": {b/.splice: records -, b/file: two, file: one} -> {b/.splice: records B(change b), b/file: two, file: one}, splices inside
  vendor/a at "mount": {b/.splice: records -, b/file: one, file: one} -> {b/.splice: records B(mount), b/file: one, file: one}, splices inside
  vendor/a/b at "change b": {file: two} -> {file: two}
  vendor/a/b at "mount": {file: one} -> {file: one}"#,
            );

            repo.select_paths(Kind::Overview, "fetch").unwrap();
            let entries = repo.used_upstream_entry(&repo.selected.clone());
            repo.fetch_all("main", &entries).unwrap();
            let forgotten = r#"walks' last steps, in the file:
  vendor/a/b: onto -, commits after -, up to "mount" -> B(mount)
whole rebuilds, in memory:
  none
folder trees, in memory:
  none"#;
            assert_cache_diagram(repo.context, "fetched, here unsuccessfully", forgotten);

            repo.rebuild_splice("vendor/a", &head).unwrap();
            assert_cache_diagram(
                repo.context,
                "a rebuilt again: the file's step answers b at \"mount\"",
                r#"walks' last steps, in the file:
  vendor/a/b: onto -, commits after -, up to "mount" -> B(mount)
whole rebuilds, in memory:
  vendor/a at "change b" -> A(change b), from "mount"
  vendor/a/b at "mount" -> B(mount), from "mount"
folder trees, in memory:
  vendor/a at "change b": {b/.splice: records -, b/file: two, file: one} -> {b/.splice: records B(change b), b/file: two, file: one}, splices inside
  vendor/a at "mount": {b/.splice: records -, b/file: one, file: one} -> {b/.splice: records B(mount), b/file: one, file: one}, splices inside
  vendor/a/b at "change b": {file: two} -> {file: two}"#,
            );

            Repo::new(&mut context, Default::default());
            assert_cache_diagram(&mut context, "the next command started", forgotten);
        });
    }

    #[test]
    fn a_rebuild_at_a_commit_id_is_kept_for_the_rest_of_the_command() {
        with_repository(|| {
            let commit = mount_splice();
            let mut context = ExecutionContext::new();
            let mut repo = Repo::new(&mut context, Default::default());
            repo.open().unwrap();
            let first = repo.rebuild_splice("vendor/a", &commit).unwrap();
            assert_eq!(repo.context.rebuild_cache().rebuilds_kept(), 1);
            assert_eq!(repo.rebuild_splice("vendor/a", &commit).unwrap(), first);
            assert_eq!(repo.context.rebuild_cache().rebuilds_kept(), 1);
        });
    }

    #[test]
    fn a_rebuild_at_a_name_such_as_head_is_not_kept() {
        with_repository(|| {
            mount_splice();
            let mut context = ExecutionContext::new();
            rebuilt(&mut context);
            assert_eq!(context.rebuild_cache().rebuilds_kept(), 0);
        });
    }

    #[test]
    fn a_new_command_on_a_reused_context_keeps_no_rebuild_of_the_one_before() {
        with_repository(|| {
            let commit = mount_splice();
            let mut context = ExecutionContext::new();
            let mut repo = Repo::new(&mut context, Default::default());
            repo.open().unwrap();
            repo.rebuild_splice("vendor/a", &commit).unwrap();
            Repo::new(&mut context, Default::default());
            assert_eq!(context.rebuild_cache().rebuilds_kept(), 0);
        });
    }

    #[test]
    fn a_command_on_a_reused_context_starts_with_nothing_left_out() {
        with_repository(|| {
            let mut context = ExecutionContext::new();
            context.leave_out("vendor/a");
            Repo::new(&mut context, Default::default());
            assert!(context.left_out().is_empty());
            assert_eq!(context.exit_code(0), 0);
        });
    }

    #[test]
    fn shared_context_reuses_immutable_trees_but_reads_current_history_and_worktree() {
        with_repository(|| {
            std::fs::create_dir_all("vendor/a").unwrap();
            std::fs::write(
                "vendor/a/.splice",
                "[splice]\n id = test\n[upstream \"origin\"]\n url = ../upstream.git\n",
            )
            .unwrap();
            std::fs::write("vendor/a/file", "one").unwrap();
            git(&["add", "."]);
            git(&["commit", "-qm", "mount"]);
            let mut context = ExecutionContext::new();
            let first = rebuilt(&mut context);
            let cached = context.content_trees.len();
            assert!(cached > 0);
            git(&["commit", "--allow-empty", "-qm", "empty"]);
            assert_eq!(rebuilt(&mut context), first);
            assert_eq!(context.content_trees.len(), cached);

            std::fs::write("vendor/a/file", "two").unwrap();
            git(&["add", "."]);
            git(&["commit", "-qm", "changed"]);
            let changed = rebuilt(&mut context);
            assert_ne!(changed, first);
            let cached = context.content_trees.len();
            git(&["commit", "--amend", "-qm", "reworded"]);
            assert_ne!(rebuilt(&mut context), changed);
            assert_eq!(context.content_trees.len(), cached);

            crate::status::run(&mut context, &[]).unwrap();
            let mut repo = Repo::new(&mut context, Default::default());
            assert!(matches!(
                repo.has_uncommitted_changes("vendor/a"),
                Uncommitted::NoChanges
            ));
            std::fs::write("vendor/a/file", "uncommitted").unwrap();
            let mut repo = Repo::new(&mut context, Default::default());
            assert!(matches!(
                repo.has_uncommitted_changes("vendor/a"),
                Uncommitted::Changes
            ));
        });
    }
}
