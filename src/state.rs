//! A splice's sync state.

use crate::repo::*;
use crate::util::*;

impl Repo<'_> {
    /// Classifies the splice's sync state while the monorepo is on <branch>.
    /// Status, merge, push, diff and log all need it.
    pub fn classify_splice(&mut self, path: &str, branch: &str) -> Res<Classified> {
        self.require_splice_upstream(path)?;
        let target = self.resolve_upstream_target(path, branch)?;
        let mut c = Classified {
            upstream_branch: target.name.clone(),
            upstream_label: self.upstream_branch_label(path, &target.label()),
            synced: splice_config(path, "commit", "HEAD"),
            target: target.clone(),
            ..Classified::default()
        };
        self.classify_into(path, &target, &mut c)?;
        Ok(c)
    }

    fn classify_into(&mut self, path: &str, target: &Target, c: &mut Classified) -> Res<()> {
        let pinned = target.kind != TargetKind::Branch;
        // A pin that's here counts as fetched, though upstream has no branches.
        let pin_here = pinned && commit_of(&target.reference).is_some();
        // Made again before anything compares with it: a branch the upstream
        // doesn't have yet compares with its default branch, and an upstream
        // that's still empty has nothing to compare with, from the same
        // synced commit. An upstream never fetched has no key yet: a fetch
        // comes first.
        let fetch_tried = pin_here || !self.key_of(path).is_empty();
        let mut remade_early = None;
        if fetch_tried && !c.synced.is_empty() && !commit_here(&c.synced) {
            remade_early = Some(self.remake_synced(path, &c.synced.clone()));
        }
        if !self.splice_fetched(path) && !pin_here {
            // Without a synced commit, the splice came from init, which
            // records the key of its empty upstream: with a key, a fetch that
            // brings nothing is the expected state. Without one, e.g. in a
            // fresh clone of the monorepo, the upstream is unknown here. With
            // a synced commit that's here, a fetch happened, and the upstream
            // has no branches left. A pin that isn't here then is missing, not
            // a branch.
            c.state = if (c.synced.is_empty() && fetch_tried) || commit_here(&c.synced) {
                if pinned {
                    State::MissingPin
                } else {
                    State::MissingBranch
                }
            } else {
                State::NeverFetched
            };
            return Ok(());
        }

        c.target_ref = target.reference.clone();
        if pinned {
            if commit_of(&c.target_ref).is_none() {
                c.state = State::MissingPin;
                return Ok(());
            }
        } else if !ref_exists(&c.target_ref) {
            c.state = State::MissingBranch;
            return Ok(());
        }

        let local_tree = self.content_tree("HEAD", path)?;
        let remote_tree = tree_of(&c.target_ref);
        // A commit given with push --rebuilt-commit differs in its history,
        // not its files: only comparing commits tells whether it's there yet.
        if !self.context.supplied_rebuilds.contains_key(path)
            && local_tree.is_some()
            && local_tree == remote_tree
        {
            c.state = State::UpToDate;
            return Ok(());
        }

        let here = c.synced.is_empty() || commit_here(&c.synced);
        // A branch whose reflog here shows it had the synced commit was
        // rewritten or rewound upstream: that's not this branch's work.
        let had = || reflog_had(&c.target_ref, &c.synced);
        if !c.synced.is_empty()
            && (!here || (!is_ancestor(&c.synced, &c.target_ref) && !had()))
            && remade_early.unwrap_or_else(|| self.remake_synced(path, &c.synced.clone()))
        {
            // The commits above the newest one the upstream has may come from
            // another monorepo, so the warning doesn't call them this branch's.
            let fetched = git(&["merge-base", &c.synced, &c.target_ref])
                .out()
                .unwrap_or_default();
            let on_top = git(&["rev-list", "--count", &format!("{fetched}..{}", c.synced)])
                .out()
                .unwrap_or_default();
            log_warn(format!(
                "{path}: synced commit {} isn't on {} -- made it again here: {} and {} on top",
                short(&c.synced),
                c.upstream_label,
                short(&fetched),
                commits(&on_top)
            ));
            self.remade.insert(path.to_string(), fetched);
        } else if !here {
            c.state = State::MissingSynced;
            return Ok(());
        }

        let rebuilt = contained(self.splice_rebuild(path))?;
        c.rebuilt = rebuilt.unwrap_or_default();
        let remote_head = commit_of(&c.target_ref).unwrap_or_default();
        c.state = if c.rebuilt.is_empty() {
            State::UnrelatedHistory
        } else if c.rebuilt == remote_head {
            State::UpToDate
        } else if is_ancestor(&remote_head, &c.rebuilt) {
            State::Push
        } else if is_ancestor(&c.rebuilt, &remote_head) {
            State::Pull
        } else if git(&["merge-base", &c.rebuilt, &remote_head]).q().ok() {
            State::Diverged
        } else {
            State::UnrelatedHistory
        };
        Ok(())
    }

    /// For a splice whose upstream lacks the current branch, compares the
    /// rebuild with upstream's default branch instead, as a PR from the branch
    /// would. Commits from the monorepo branch the current one was cut from
    /// count too: upstream may never have taken them. A failure comes with the
    /// default branch's name, if known, for the message.
    pub fn compare_with_default_branch(&mut self, path: &str) -> Result<Compared, (Fail, String)> {
        let mut d = Compared {
            new_commits: "0".to_string(),
            behind_commits: "0".to_string(),
            ..Compared::default()
        };
        match self.compare_into(path, &mut d) {
            Ok(()) => Ok(d),
            Err(failure) => Err((failure, d.default_branch)),
        }
    }

    fn compare_into(&mut self, path: &str, d: &mut Compared) -> Res<()> {
        let target = self.resolve_default_target(path, None)?;
        if target.name.is_empty() {
            return Err(Fail::Soft);
        }
        d.default_branch = target.label();
        let rebuilt = contained(self.splice_rebuild(path))?;
        d.rebuilt = rebuilt.unwrap_or_default();
        if d.rebuilt.is_empty() {
            return Ok(());
        }
        let rebuilt = d.rebuilt.clone();
        if commit_of(&target.reference).is_some() {
            d.default_ref = target.reference.clone();
            let counts = git(&[
                "rev-list",
                "--left-right",
                "--count",
                &format!("{rebuilt}...{}", target.reference),
            ])
            .out()
            .ok_or(Fail::Soft)?;
            let mut counts = counts.split_whitespace();
            d.new_commits = counts.next().unwrap_or("0").to_string();
            d.behind_commits = counts.next().unwrap_or("0").to_string();
            if let Some(base) = git(&["merge-base", &rebuilt, &target.reference]).out() {
                if tree_of(&rebuilt) == tree_of(&base) {
                    d.no_changes = true;
                }
            }
        } else {
            d.new_commits = git(&["rev-list", "--count", &rebuilt])
                .out()
                .ok_or(Fail::Soft)?;
        }
        Ok(())
    }

    /// What's known when the splice's synced commit isn't here: a fetch gets it
    /// unless upstream lacks it.
    pub fn missing_synced_message(&self, path: &str, synced: &str) -> String {
        format!(
            "synced commit {} isn't here -- run 'git splice fetch {}{path}', or check that upstream has it",
            short(synced),
            self.upstream_option(path)
        )
    }

    /// Prints manual recovery commands for a splice with unrelated history.
    /// With no common ancestor there's no principled automatic merge, only a
    /// human decision about which side to keep.
    pub fn print_unrelated_history_guidance(&self, path: &str) {
        let q_path = shell_quote(path);
        let q_url = shell_quote(&self.url_in_use(path));
        log_warn(format!(
            "{path}: upstream and the splice share no history -- pick a side:"
        ));
        eprint_text(&format!(
            "\n  # keep the upstream version, discarding local changes under {path}:\n  git rm -r -q -- {q_path} && git commit -m {}\n  git splice clone -- {q_url} {q_path}\n\n  # OR: keep both, resolving every file that differs as a conflict:\n  git rm -q -- {} && git commit -m {}\n  git splice clone --merge -- {q_url} {q_path}\n\n  # OR: keep the monorepo version, overwriting upstream's branch:\n  git splice push {}--force -- {q_path}\n\n",
            shell_quote(&format!("remove {path}")),
            shell_quote(&format!("{path}/{STATE_FILE}")),
            shell_quote(&format!("unsplice {path}")),
            self.selection_options(path)
        ));
    }
}

/// Git's mode for a submodule's entry, a gitlink, as trees and the index
/// record it.
pub const GITLINK: &str = "160000";

/// Git's mode for a regular file, as trees and the index record it.
pub const REGULAR_FILE: &str = "100644";

/// A blob: splice <path>'s state file as committed in <rev>, or a new one, with
/// each (key, value) set (an empty value unsets it). A key without a section is
/// in [splice], e.g. "commit"; others are given in full, e.g.
/// "upstream.origin.url".
pub fn state_blob_in(path: &str, rev: &str, settings: &[(&str, &str)]) -> Res<String> {
    let file = contained(Temp::new())?;
    let current = git(&["cat-file", "blob", &format!("{rev}:{path}/{STATE_FILE}")])
        .q()
        .bytes()
        .unwrap_or_default();
    if let Err(error) = std::fs::write(&file.path, current) {
        return fail(format!(
            "can't write temporary state file for {path}: {error}"
        ));
    }
    let file_name = file.str();
    let mut failed = false;
    for (key, value) in settings {
        let key = if key.contains('.') {
            key.to_string()
        } else {
            format!("splice.{key}")
        };
        if value.is_empty() {
            git(&["config", "--file", &file_name, "--unset", &key])
                .q()
                .ok();
        } else if !git(&["config", "--file", &file_name, &key, value]).ok() {
            failed = true;
        }
    }
    if failed {
        return Err(Fail::Soft);
    }
    git(&["hash-object", "-w", "--no-filters", &file_name])
        .out()
        .ok_or(Fail::Soft)
}

pub fn state_blob(path: &str, settings: &[(&str, &str)]) -> Res<String> {
    state_blob_in(path, "HEAD", settings)
}

/// The state file a new splice at <path> starts with: of upstream <url>,
/// synced at <commit>, if upstream has one yet, with the default upstream's
/// <default_branch> and <pin>, where it has them.
pub struct InitialState<'a> {
    pub path: &'a str,
    pub url: &'a str,
    pub commit: Option<&'a str>,
    pub default_branch: Option<&'a str>,
    pub pin: Option<&'a str>,
}

impl InitialState<'_> {
    /// The state file as a blob, under a new splice id. Like state_blob, it
    /// starts from <path>/.splice at HEAD, which a new splice has none of.
    pub fn blob(&self) -> Res<String> {
        let id = new_splice_id(self.path, self.url, self.commit.unwrap_or_default());
        let settings = self.settings(&id);
        let settings: Vec<(&str, &str)> = settings
            .iter()
            .map(|(key, value)| (key.as_str(), *value))
            .collect();
        state_blob(self.path, &settings).map_err(|_| Fail::Hard)
    }

    /// The state file's settings, as state_blob takes them: only those with a
    /// value.
    fn settings<'a>(&'a self, id: &'a str) -> Vec<(String, &'a str)> {
        let upstream = |key: &str| format!("upstream.{DEFAULT_UPSTREAM}.{key}");
        [
            ("id".to_string(), Some(id)),
            ("commit".to_string(), self.commit),
            (upstream("url"), Some(self.url)),
            (upstream("default-branch"), self.default_branch),
            (upstream("default-pin"), self.pin),
        ]
        .into_iter()
        .filter_map(|(key, value)| Some((key, value?)))
        .collect()
    }
}

/// Tree <tree> (or commit <tree>'s) with each (folder, tree) of <folders> in
/// place of that folder (none: no folder), then each (file, blob) of <files>
/// written as a regular file. Uses a temporary index, so neither the worktree
/// nor the real index changes.
pub fn tree_with(
    tree: &str,
    folders: &[(String, Option<String>)],
    files: &[(String, String)],
) -> Res<String> {
    if folders.is_empty() && files.is_empty() {
        return Ok(tree.to_string());
    }
    let index = contained(Temp::new())?;
    let indexed = |args: &[&str]| git(args).env("GIT_INDEX_FILE", &index.path);
    let mut ok = indexed(&["read-tree", tree]).ok();
    for (folder, content) in folders {
        let spec = format!(":(top,literal){folder}");
        ok = ok
            && indexed(&[
                "rm",
                "-r",
                "-q",
                "-f",
                "--cached",
                "--ignore-unmatch",
                "--",
                &spec,
            ])
            .ok();
        if let (true, Some(content)) = (ok, content) {
            ok = indexed(&["read-tree", &format!("--prefix={folder}/"), content]).ok();
        }
    }
    for (file, blob) in files {
        let entry = format!("{REGULAR_FILE},{blob},{file}");
        ok = ok && indexed(&["update-index", "--add", "--cacheinfo", &entry]).ok();
    }
    if !ok {
        return Err(Fail::Soft);
    }
    indexed(&["write-tree"]).out().ok_or(Fail::Soft)
}

/// A tree: commit <rev>'s, with folder <path> replaced by <folder> (none: no
/// folder) plus state file blob <blob> (none: none).
pub fn reroot_tree(path: &str, folder: Option<&str>, blob: Option<&str>, rev: &str) -> Res<String> {
    let folders = [(path.to_string(), folder.map(str::to_string))];
    let files: Vec<(String, String)> = blob
        .map(|blob| (format!("{path}/{STATE_FILE}"), blob.to_string()))
        .into_iter()
        .collect();
    tree_with(rev, &folders, &files)
}

/// Commits the state files <files>, each a (path, blob) pair, on top of HEAD.
/// Git moves the index and worktree to them as a checkout does: it refuses to
/// overwrite local changes and applies checkout attributes. Then 'git commit'
/// commits just these files, as for any commit of the user's.
pub fn commit_state_files(files: &[(String, String)], message: &str) -> Res<()> {
    let tree = tree_with("HEAD", &[], files)?;
    git(&["update-index", "-q", "--refresh"]).q().ok();
    let (ok, output) = git_merged_output(&["read-tree", "-m", "-u", "HEAD", &tree]);
    if !ok {
        eprint_text(&format!("{}\n", output.trim_end()));
        return Err(Fail::Soft);
    }
    let mut commit = vec!["commit", "--quiet", "-m", message, "--"];
    commit.extend(files.iter().map(|(file, _)| file.as_str()));
    if git(&commit).run() != 0 {
        return Err(Fail::Soft);
    }
    Ok(())
}

/// Splices upstream content into <path> as one ordinary commit: a three-way
/// merge of HEAD's folder with <new_folder>, using <base_folder> as the merge
/// base. The state file goes from <base_blob> to <new_blob> in the same commit.
/// Both sides are re-rooted into the monorepo's layout as two throwaway
/// commits, and the second is cherry-picked. Only <path> differs between them,
/// so only the splice can conflict. Fails on a conflict, leaving it to be
/// resolved like any other.
pub fn splice_in(
    path: &str,
    base_folder: Option<&str>,
    base_blob: Option<&str>,
    new_folder: &str,
    new_blob: &str,
    message: &str,
) -> Res<bool> {
    let base_tree = reroot_tree(path, base_folder, base_blob, "HEAD")?;
    let new_tree = reroot_tree(path, Some(new_folder), Some(new_blob), "HEAD")?;
    let base = git(&[
        "commit-tree",
        "--no-gpg-sign",
        &base_tree,
        "-m",
        &format!("base for {message}"),
    ])
    .out()
    .ok_or(Fail::Soft)?;
    let theirs = git(&[
        "commit-tree",
        "--no-gpg-sign",
        &new_tree,
        "-p",
        &base,
        "-m",
        message,
    ])
    .out()
    .ok_or(Fail::Soft)?;
    // Git's own hints would suggest `cherry-pick --continue` or `--skip`; the
    // message below says what fits a splice instead.
    let (ok, output) = git_merged_output(&[
        "-c",
        "advice.mergeConflict=false",
        "-c",
        "advice.resolveConflict=false",
        "cherry-pick",
        &theirs,
    ]);
    if ok {
        return Ok(true);
    }
    if picked_nothing() {
        git(&["cherry-pick", "--quit"]).q().ok();
        return Ok(false);
    }
    // "could not apply <theirs>" names the throwaway commit: no use to anyone.
    for line in output.lines() {
        if !line.starts_with("error: could not apply ") {
            eprint_text(&format!("{line}\n"));
        }
    }
    if git(&["rev-parse", "--quiet", "--verify", "CHERRY_PICK_HEAD"])
        .q()
        .ok()
    {
        log_err(format!(
            "{path}: conflict -- resolve it, then 'git commit' (or 'git cherry-pick --abort' to give up)"
        ));
    }
    Err(Fail::Soft)
}

/// A cherry-pick that stopped without a conflict, because its changes are
/// already in HEAD: nothing is unmerged, and the index is HEAD's.
fn picked_nothing() -> bool {
    git(&["rev-parse", "--quiet", "--verify", "CHERRY_PICK_HEAD"])
        .q()
        .ok()
        && git(&["ls-files", "--unmerged"])
            .out()
            .unwrap_or_default()
            .is_empty()
        && git(&["diff", "--cached", "--quiet", "HEAD"]).q().ok()
}

/// A new id for a splice that clone or init mounts at <path> from upstream <url>
/// at <commit> (none for init). The id stays with the splice wherever its
/// .splice goes, so the rebuild can tell it from another splice at the same
/// path. It's derived from all of these and HEAD, not random, so the same
/// command on the same commit writes the same file, and the docs' output is
/// reproducible. The URL and commit tell apart two splices mounted at the same
/// path on branches from the same commit.
pub fn new_splice_id(path: &str, url: &str, commit: &str) -> String {
    let head = git(&["rev-parse", "--verify", "--quiet", "HEAD"])
        .out()
        .unwrap_or_default();
    let id = git(&["hash-object", "--stdin"])
        .input(format!("{path}\0{head}\0{url}\0{commit}\0"))
        .out()
        .unwrap_or_default();
    id[..id.len().min(16)].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn initial_state<'a>() -> InitialState<'a> {
        InitialState {
            path: "vendor/lib",
            url: "https://example.com/lib.git",
            commit: None,
            default_branch: None,
            pin: None,
        }
    }

    #[test]
    fn initial_state_without_commit_default_branch_or_pin_leaves_those_keys_out() {
        let state = initial_state();
        let settings = state.settings("0123456789abcdef");
        assert_eq!(
            settings,
            [
                ("id".to_string(), "0123456789abcdef"),
                (
                    format!("upstream.{DEFAULT_UPSTREAM}.url"),
                    "https://example.com/lib.git"
                ),
            ]
        );
    }

    #[test]
    fn initial_state_records_its_commit_default_branch_and_pin_for_the_default_upstream() {
        let state = InitialState {
            commit: Some("c0ffee"),
            default_branch: Some("trunk"),
            pin: Some("v1.0"),
            ..initial_state()
        };
        let settings = state.settings("0123456789abcdef");
        assert_eq!(
            settings[1..],
            [
                ("commit".to_string(), "c0ffee"),
                (
                    format!("upstream.{DEFAULT_UPSTREAM}.url"),
                    "https://example.com/lib.git"
                ),
                (
                    format!("upstream.{DEFAULT_UPSTREAM}.default-branch"),
                    "trunk"
                ),
                (format!("upstream.{DEFAULT_UPSTREAM}.default-pin"), "v1.0"),
            ]
        );
    }

    #[test]
    fn initial_state_blob_holds_only_the_keys_it_has_values_for() {
        use crate::util::test_repo::{git, with_repository};
        with_repository(|| {
            git(&["commit", "-q", "--allow-empty", "-m", "start"]);
            let state = InitialState {
                commit: Some("c0ffee"),
                ..initial_state()
            };
            let blob = state.blob().unwrap();
            let file = Temp::new().unwrap();
            std::fs::write(&file.path, git(&["cat-file", "blob", &blob])).unwrap();
            let keys = git(&["config", "--file", &file.str(), "--name-only", "--list"]);
            assert_eq!(
                keys,
                format!("splice.id\nsplice.commit\nupstream.{DEFAULT_UPSTREAM}.url")
            );
        });
    }
}
