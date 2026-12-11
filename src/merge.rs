//! git splice merge.

use crate::args::parse_args;
use crate::context::ExecutionContext;
use crate::execution::ExecutionEvent;
use crate::fetch::{FetchFailures, FetchPlan, FetchResults};
use crate::message::{self, Message, KNOWN};
use crate::repo::*;
use crate::state::*;
use crate::tree::{Step, Task};
use crate::util::*;
use std::collections::HashMap;

pub const USAGE: &str = include_str!("usage/merge.txt");

/// "merge" -> "merged", "pull" -> "pulled".
fn past_tense(verb: &str) -> String {
    if verb == "merge" {
        "merged".to_string()
    } else {
        format!("{verb}ed")
    }
}

/// Succeeds if upstream commit <target> is newer than synced commit <synced>,
/// or there's no synced commit: the only ones --bump moves to.
fn newer_than_synced(synced: &str, target: &str) -> bool {
    synced.is_empty() || (target != synced && is_ancestor(synced, target))
}

/// Succeeds if the upstream branch has exactly the rebuild's files, as after
/// push --rebuilt-commit, though not the rebuild's history.
fn has_rebuilt_files(c: &Classified) -> bool {
    !c.rebuilt.is_empty()
        && tree_of(&c.target_ref).is_some_and(|tree| Some(tree) == tree_of(&c.rebuilt))
}

/// What a pull does with an upstream commit the folder already has the files of.
#[derive(PartialEq)]
pub enum EqualTree {
    /// Records it as the synced commit: it isn't part of the rebuild, or
    /// there's no rebuild to compare with, without the synced commit here.
    Record,
    /// Only --bump records it: it's part of the rebuild, after the synced
    /// commit.
    Bump,
    /// Nothing records it: it's the synced commit or older.
    Keep,
}

fn state_file_blob(rev: &str, path: &str) -> Option<String> {
    git(&[
        "rev-parse",
        "--verify",
        "--quiet",
        &format!("{rev}:{path}/{STATE_FILE}"),
    ])
    .out()
}

impl Repo<'_> {
    /// Fetches the upstreams of the splices below <path>, as the commit a
    /// conflicted pull of <path> brings in has them, that aren't fetched yet,
    /// or lack the synced commit or pin recorded there: once the conflict is
    /// resolved, those are the splices below.
    fn fetch_below_conflict(
        &mut self,
        path: &str,
        branch: &str,
    ) -> Res<(Option<ExecutionEvent>, FetchFailures)> {
        // The commit cherry-picked, or with --rebase the pull commit the
        // monorepo's own commits are rebased onto, by either backend.
        let onto = ["rebase-merge/onto", "rebase-apply/onto"]
            .iter()
            .filter_map(|state| git(&["rev-parse", "--git-path", state]).out())
            .find_map(|file| std::fs::read_to_string(file).ok());
        let theirs = match commit_of("CHERRY_PICK_HEAD") {
            Some(commit) => commit,
            None => match onto.and_then(|onto| commit_of(onto.trim())) {
                Some(onto) => onto,
                None => return Ok((None, Vec::new())),
            },
        };
        let inside = format!("{path}/");
        let below: Vec<String> = self
            .nested_splices(&theirs)
            .into_iter()
            .filter(|below| below.starts_with(&inside))
            .collect();
        // The upstream the splice was pulled from, e.g. --upstream's: the
        // splices below follow its default branch.
        let used = self.name_of(path);
        let plan = self.with_state_rev(&theirs, |repo| {
            if quietly(|| contained(repo.require_upstream_list(path))).is_ok() && !used.is_empty() {
                let _ = quietly(|| repo.use_upstreams(&used, &[path.to_string()]));
            }
            let mut entries = Vec::new();
            for below in &below {
                // One that can't be loaded: its merge says why, after the
                // conflict.
                if quietly(|| contained(repo.require_upstream_list(below))).is_err() {
                    continue;
                }
                let synced = splice_config(below, "commit", &theirs);
                let lacks_synced = !synced.is_empty() && !commit_here(&synced);
                for name in repo.upstream_lists[below].clone() {
                    repo.use_upstream(below, &name)?;
                    if lacks_synced || !repo.splice_fetched(below) || !repo.pin_here(below) {
                        entries.push((below.clone(), name));
                    }
                }
            }
            if entries.is_empty() {
                return Ok(None);
            }
            repo.prepare_fetch(branch, &entries).map(Some)
        })?;
        let Some(plan) = plan else {
            return Ok((None, Vec::new()));
        };
        let (failures, event) = self.download(plan).finish()?;
        Ok((Some(event), failures))
    }

    /// record_equal_tree's choice, which push --rebuilt-commit asks too.
    pub fn equal_tree_outcome(&mut self, path: &str, target: &str) -> Res<EqualTree> {
        let synced = splice_config(path, "commit", "HEAD");
        if synced.is_empty() || commit_here(&synced) {
            let rebuilt = contained(self.rebuild_splice(path, "HEAD"))?;
            if rebuilt.is_some_and(|rebuilt| is_ancestor(target, &rebuilt)) {
                return Ok(if newer_than_synced(&synced, target) {
                    EqualTree::Bump
                } else {
                    EqualTree::Keep
                });
            }
        }
        Ok(EqualTree::Record)
    }

    /// Merges one splice from its already-fetched upstream branch. <verb> (merge
    /// or pull) only selects the wording of the messages.
    /// What --message-template gets for <command>'s commit that syncs
    /// <path> to <target>.
    fn message_for<'a>(
        c: &'a Classified,
        command: &'a str,
        path: &'a str,
        target: &'a str,
    ) -> Message<'a> {
        Message {
            command,
            path,
            upstream: Some(&c.upstream_label),
            old: Some(&c.synced)
                .filter(|synced| !synced.is_empty())
                .map(String::as_str),
            new: Some(target),
        }
    }

    fn merge_one(&mut self, path: &str, branch: &str, verb: &str) -> Res<()> {
        let c = &self.classify_splice(path, branch)?;
        let option = self.upstream_words(path);
        let label = c.upstream_label.clone();
        match c.state {
            State::NoLocalBranches if verb != "pull" => {
                log_warn(
                    Status::new(format!("{path}: no upstream branches recorded"))
                        .hint("fetch first:")
                        .command(
                            cmd(["git", "splice", "fetch"])
                                .args(&option)
                                .operands([path]),
                        ),
                );
                return Err(Fail::Soft);
            }
            State::MissingPin => {
                return fail(
                    Status::new(format!("{path}: {} isn't here", c.target.description()))
                        .hint("fetch it, or check that upstream has it:")
                        .command(
                            cmd(["git", "splice", "fetch"])
                                .args(&option)
                                .operands([path]),
                        ),
                );
            }
            State::NoLocalBranches | State::MissingBranch => {
                if self.branch_arg_applies(path) {
                    return fail(format!(
                        "{path}: upstream has no '{label}' branch, which --branch names"
                    ));
                }
                if !self.tracked_branch(path, branch).is_empty() {
                    return fail(Status::new(format!("{path}: upstream has no '{label}' branch, which branch.{branch}.splice tracks")).hint("to track another branch:").command(cmd(["git", "splice", "fetch", "--branch"]).fill_in("<name>").args(["--track"]).operands([path])).hint("or none:").command(cmd(["git", "splice", "fetch", "--no-track"]).operands([path])));
                }
                let behind = match quietly(|| self.compare_with_default_branch(path)) {
                    Ok(d) if d.behind_commits != "0" => {
                        format!(
                            " ('{}' has {} this splice lacks)",
                            d.default_branch,
                            commits(&d.behind_commits)
                        )
                    }
                    _ => String::new(),
                };
                log_ok(
                    Status::new(format!("{path}: upstream has no '{label}' branch"))
                        .hint(format!("nothing to {verb}{behind}")),
                );
                return Ok(());
            }
            State::UpToDate => return self.record_equal_tree(c, path, verb),
            State::Push => {
                if self.merge_bump {
                    return self.bump_synced(c, path);
                }
                log_ok(format!("{path}: nothing to {verb}"));
                return Ok(());
            }
            State::MissingSynced => {
                // A pull fetched it by its id, if upstream still had it.
                if verb != "pull" {
                    log_warn(
                        self.missing_synced_message(path, &c.synced)
                            .prefix(&format!("{path}: ")),
                    );
                    return Err(Fail::Soft);
                }
                // The pull fetched only the upstream it pulls from.
                if self.several_upstreams(path) {
                    log_err(Status::new(format!("{path}: its synced commit {} isn't on {}, the upstream this pull fetched", short(&c.synced), self.name_of(path))).hint("to fetch every upstream:").command(cmd(["git", "splice", "fetch"]).operands([path])));
                    return Err(Fail::Soft);
                }
                log_err(format!(
                    "{path}: its synced commit {} isn't on its upstream any more",
                    short(&c.synced)
                ));
                self.print_unrelated_history_guidance(path);
                return Err(Fail::Soft);
            }
            State::UnrelatedHistory => {
                self.print_unrelated_history_guidance(path);
                return Err(Fail::Soft);
            }
            State::Pull | State::Diverged => {}
        }
        if self.merge_bump && has_rebuilt_files(c) {
            return self.record_bump(c, path);
        }
        if self.merge_rebase {
            return self.rebase_onto_pull(c, path, branch, verb);
        }

        // The merge base is the newest upstream commit both sides contain: the
        // synced commit, or a later one this branch pushed since. After a
        // rewrite upstream, e.g. a patch branch rebased onto a new release,
        // Git's merge base is older, and the patches would look like changes on
        // both sides. Like git pull --rebase, the merge then starts at the fork
        // point: where the fetched branch was before the rewrite.
        let target = commit_of(&c.target_ref).unwrap_or_default();
        if upstream_has_state_file(&target) {
            return fail(format!(
                "{path}: upstream has a {STATE_FILE} at its root, which would replace {path}/{STATE_FILE}"
            ));
        }
        let merge_base = if let Some(fork) = self.fork_point(c) {
            // Only a folder that ends up with exactly the rewritten branch's
            // files lets the rebuild start there again. Anything else is
            // rebuilt on top of the fork point, and joined in as a merge.
            if !merge_gives(&c.rebuilt, &fork, &target) {
                return fail(Status::new(format!("{path}: upstream rewrote '{label}' since {}, and the folder has changes '{label}' lacks", short(&fork))).hint(format!("a {verb} now would publish the rewritten-away commits again with the next push; to redo the changes on top:")).command(cmd(["git", "splice", verb, "--rebase"]).args(self.selection_words(path)).operands([path])));
            }
            fork
        } else {
            git(&["merge-base", &c.rebuilt, &target])
                .out()
                .unwrap_or_default()
        };
        refuse_changed_submodule(path, &merge_base, &target)?;
        let since = Some(merge_base.as_str()).filter(|base| !base.is_empty());
        self.refuse_unreadable_state_files(path, since, &target, verb, FIX_UPSTREAM)?;
        self.refuse_missing_lfs_content(path, &merge_base, &target)?;
        let base_folder = self.own_records_in(path, &merge_base, &target)?;
        let base_blob = state_file_blob("HEAD", path).ok_or(Fail::Soft)?;
        let new_blob = state_blob(path, &[("commit", &target)])?;
        let message =
            self.commit_message(message::DEFAULT, Self::message_for(c, verb, path, &target))?;
        if splice_in(
            path,
            Some(&base_folder),
            Some(&base_blob),
            &format!("{target}^{{tree}}"),
            &new_blob,
            &message,
        )
        .is_err()
        {
            return fail(format!("{path}: {verb} failed"));
        }
        log_ok(format!("{path}: {} {}", past_tense(verb), short(&target)));
        Ok(())
    }

    /// For --rebase: the newest first-parent commit since the synced commit
    /// was recorded whose folder has exactly its files.
    fn sync_point_commit(&mut self, path: &str, synced: &str) -> Res<Option<String>> {
        let synced_tree = tree_of(synced);
        let history = git(&["rev-list", "--first-parent", "HEAD"])
            .out()
            .unwrap_or_default();
        for commit in history.lines() {
            if splice_config(path, "commit", commit) != synced {
                break;
            }
            if self.folder_is(commit, path, synced_tree.as_ref())? {
                return Ok(Some(commit.to_string()));
            }
        }
        Ok(None)
    }

    /// For --rebase: a synced commit made again here has commits of this
    /// branch's own above the newest one its upstream has, which can sit
    /// below the last sync, e.g. the bump that recorded it: replaying them
    /// is left to a plain pull, which merges them.
    fn refuse_remade(&self, path: &str, synced: &str) -> Res<()> {
        if let Some(fetched) = self.remade.get(path) {
            return fail(
                Status::new(format!(
                    "{path}: synced commit {} was made again here",
                    short(synced)
                ))
                .hint(format!(
                    "--rebase doesn't replay what's above {}; pull without --rebase",
                    short(fetched)
                )),
            );
        }
        Ok(())
    }

    /// The folder of merge base <base> for a merge of <theirs> into splice
    /// <path>, with the records of the splices inside it set so that each
    /// side is compared with the base in its own terms. <base> may be a copy
    /// the monorepo's rebuild made of its commit Y, whose records the rebuild
    /// wrote: <theirs> changed a record if it differs from <base>'s, the
    /// monorepo if HEAD's differs from Y's. Where <theirs> changed it, the
    /// base gets Y's: the merge takes <theirs> if HEAD's is still Y's, and
    /// they conflict unless they agree if not. Where it didn't: <base>'s as it
    /// is, so the merge keeps HEAD's.
    fn own_records_in(&mut self, path: &str, base: &str, theirs: &str) -> Res<String> {
        let tree = tree_of(base).ok_or(Fail::Soft)?;
        let mut original = None;
        let mut files = Vec::new();
        for dir in self.nested_splices(&tree) {
            if splice_config(&dir, "commit", theirs) == splice_config(&dir, "commit", base) {
                continue;
            }
            let original = match &original {
                Some(found) => found,
                None => original.insert(self.original_of(path, base)?),
            };
            let Some(y) = original else {
                continue;
            };
            let monorepo_then = splice_config(&format!("{path}/{dir}"), "commit", y);
            let blob = state_blob_in(&dir, &tree, &[("commit", &monorepo_then)])?;
            files.push((format!("{dir}/{STATE_FILE}"), blob));
        }
        tree_with(&tree, &[], &files)
    }

    /// The first-parent commit of the monorepo that upstream commit <copy>
    /// is the rebuild's copy of, for splice <path>: the same author,
    /// committer, dates and message, and its folder the copy's files.
    fn original_of(&mut self, path: &str, copy: &str) -> Res<Option<String>> {
        const FORMAT: &str = "%an%x00%ae%x00%ad%x00%cn%x00%ce%x00%cd%x00%B";
        let Some(key) = git(&[
            "log",
            "-1",
            "--date=raw",
            &format!("--format={FORMAT}"),
            copy,
        ])
        .out() else {
            return Ok(None);
        };
        let spec = format!(":(top,literal){path}");
        let Some(log) = git(&[
            "log",
            "--first-parent",
            "--date=raw",
            &format!("--format=%H%x00{FORMAT}%x01"),
            "HEAD",
            "--",
            &spec,
        ])
        .out() else {
            return Ok(None);
        };
        let tree = tree_of(copy);
        for entry in log.split('\u{1}') {
            let entry = entry.trim_start_matches('\n');
            let Some((commit, rest)) = entry.split_once('\0') else {
                continue;
            };
            if rest.trim_end() == key.trim_end() && self.folder_is(commit, path, tree.as_ref())? {
                return Ok(Some(commit.to_string()));
            }
        }
        Ok(None)
    }

    /// For --rebase: takes the splice's upstream branch in on top of X, the
    /// newest first-parent commit since the synced commit was recorded whose
    /// folder has exactly its files, and rebases the commits after X onto that.
    /// From X's folder, the synced commit, the upstream branch merges without a
    /// conflict: the pull commit gets exactly its files, so the rebuild starts
    /// there, and the rebased commits follow it. That drops the synced commit's
    /// changes if the upstream branch lacks them, which is wanted only after
    /// the upstream rewrote the branch: it refuses unless the branch's reflog
    /// shows it had them.
    fn rebase_onto_pull(
        &mut self,
        c: &Classified,
        path: &str,
        branch: &str,
        verb: &str,
    ) -> Res<()> {
        let target = commit_of(&c.target_ref).unwrap_or_default();
        if upstream_has_state_file(&target) {
            return fail(format!(
                "{path}: upstream has a {STATE_FILE} at its root, which would replace {path}/{STATE_FILE}"
            ));
        }
        if c.synced.is_empty() {
            return fail(
                Status::new(format!(
                    "{path}: no synced commit recorded yet, e.g. after init"
                ))
                .hint(format!("nothing to rebase onto; {verb} without --rebase")),
            );
        }
        self.refuse_unreadable_state_files(path, None, &target, verb, FIX_UPSTREAM)?;
        self.refuse_remade(path, &c.synced)?;
        refuse_lacking_synced(c, path)?;
        let base = self.sync_point_commit(path, &c.synced)?;
        let Some(base) = base else {
            return fail(Status::new(format!("{path}: no commit since the synced commit {} has exactly its files, e.g. after a {verb} that merged local changes", short(&c.synced))).hint(format!("nothing to rebase onto; {verb} without --rebase")));
        };
        if Some(&base) == git(&["rev-parse", "HEAD"]).out().as_ref() {
            self.merge_rebase = false;
            let result = self.merge_one(path, branch, verb);
            self.merge_rebase = true;
            return result;
        }
        refuse_changed_submodule(path, &c.synced, &target)?;
        if let Some(blocker) = rebase_blocker(&base) {
            return fail(match blocker {
                RebaseBlocker::Merge => Status::new(format!("{path}: there's a merge commit since {}, whose own changes --rebase would drop", short(&base))).hint(format!("{verb} without --rebase")),
                RebaseBlocker::Published(published) => Status::new(format!("{path}: '{published}' has commits since {}, which --rebase would rewrite", short(&base))).hint(format!("{verb} on a branch nobody else has, e.g. a pull request's")),
            });
        }
        self.refuse_missing_lfs_content(path, &c.synced, &target)?;
        let blob = state_blob_in(path, &base, &[("commit", &target)])?;
        let theirs = tree_of(&target).ok_or(Fail::Soft)?;
        let folder = self.in_monorepo_terms(&base, path, &theirs)?;
        let tree = reroot_tree(path, Some(&folder), Some(&blob), &base)?;
        let message =
            self.commit_message(message::DEFAULT, Self::message_for(c, verb, path, &target))?;
        let pull = git(&["commit-tree", &tree, "-p", &base, "-m", &message])
            .out()
            .ok_or(Fail::Soft)?;
        let count = git(&["rev-list", "--count", &format!("{base}..HEAD")])
            .out()
            .unwrap_or_default();
        match rebase_onto(&pull, &base, None) {
            Rebased::Done => {}
            Rebased::Conflict => {
                return fail(
                    Status::new(format!("{path}: conflict while rebasing onto the {verb}"))
                        .hint("resolve it, then:")
                        .command(cmd(["git", "rebase", "--continue"]))
                        .hint("or to give up:")
                        .command(cmd(["git", "rebase", "--abort"])),
                );
            }
            Rebased::NotStarted => {
                return fail(
                    Status::new(format!("{path}: git rebase didn't start, see above"))
                        .hint("nothing changed"),
                );
            }
        }
        log_ok(format!(
            "{path}: {} {}, and rebased {} onto it",
            past_tense(verb),
            short(&target),
            commits(&count)
        ));
        Ok(())
    }

    /// Refuses before the checkout starts when it would need Git LFS content
    /// that isn't here: Git LFS would ask the monorepo's LFS server, which
    /// gets it only with the push of this merge. Merge downloads nothing; fetch
    /// does.
    fn refuse_missing_lfs_content(&self, path: &str, base: &str, target: &str) -> Res<()> {
        let file = match crate::fetch::lfs_content_missing(base, target) {
            Ok(Some(file)) => file,
            Ok(None) => return Ok(()),
            Err(reason) => {
                return fail(format!(
                    "{path}: {reason}, so can't tell whether its Git LFS content is here"
                ))
            }
        };
        fail(format!(
            "{path}: the Git LFS content of {path}/{file} in {} isn't here -- 'git splice fetch {}{}' downloads it",
            short(target),
            self.selection_options(path),
            shell_path(path)
        ))
    }

    /// For pull --rebase --recursive, before it moves anywhere: whether splice
    /// <path> has something to pull. Refuses as --rebase of the splice alone
    /// would when its upstream branch lacks the synced commit.
    pub fn pull_to_rebase(&mut self, path: &str, branch: &str) -> Res<bool> {
        let c = self.classify_splice(path, branch)?;
        if !matches!(c.state, State::Pull | State::Diverged) {
            return Ok(false);
        }
        self.refuse_remade(path, &c.synced)?;
        refuse_lacking_synced(&c, path)?;
        Ok(true)
    }

    /// Where the fetched upstream branch was before a rewrite took the
    /// rebuild's commits out of it: its fork point, the newest commit the
    /// branch's reflog has that the rebuild has too, if the branch doesn't have
    /// it any more. Nothing without a rewrite, without a reflog, or with
    /// --no-fork-point.
    fn fork_point(&self, c: &Classified) -> Option<String> {
        if self.merge_no_fork_point {
            return None;
        }
        let fork = git(&["merge-base", "--fork-point", &c.target_ref, &c.rebuilt])
            .q()
            .out()?;
        (!is_ancestor(&fork, &c.target_ref)).then_some(fork)
    }

    /// For a splice that's up to date: records the upstream branch as the
    /// synced commit, in a commit that only changes the state file, if the
    /// folder already has its files but it isn't part of the rebuild's history.
    /// That happens when the upstream rewrote its history to the same files,
    /// squash-merged what this branch pushed, or got the rebuild edited before
    /// the push. Without the record, the rebuild would keep the monorepo's
    /// original commits, and publish them with the next push.
    fn record_equal_tree(&mut self, c: &Classified, path: &str, verb: &str) -> Res<()> {
        let target = commit_of(&c.target_ref).unwrap_or_default();
        if self.equal_tree_outcome(path, &target)? != EqualTree::Record {
            if self.merge_bump {
                return self.bump_synced(c, path);
            }
            log_ok(format!("{path}: nothing to {verb}"));
            return Ok(());
        }
        let folder = tree_of(&target).ok_or(Fail::Soft)?;
        self.commit_synced(c, path, &folder, &folder, &target, verb)?;
        log_ok(
            Status::new(format!(
                "{path}: recorded {} as the synced commit",
                short(&target)
            ))
            .hint("the folder already has its files"),
        );
        Ok(())
    }

    /// For --bump: records the upstream branch as the synced commit, though
    /// it's already part of the rebuild's history, in a commit that changes
    /// only state files (see record_bump). Never moves the synced commit
    /// backwards.
    fn bump_synced(&mut self, c: &Classified, path: &str) -> Res<()> {
        let target = commit_of(&c.target_ref).unwrap_or_default();
        if target == c.synced {
            log_ok(
                Status::new(format!("{path}: nothing to bump"))
                    .hint(format!("already synced at {}", short(&target))),
            );
            return Ok(());
        }
        if !newer_than_synced(&c.synced, &target) {
            log_ok(
                Status::new(format!("{path}: nothing to bump")).hint(format!(
                    "the fetched '{}' is older than the synced commit",
                    c.upstream_label
                )),
            );
            return Ok(());
        }
        self.record_bump(c, path)
    }

    /// For --bump: records the upstream branch as the synced commit. One with
    /// exactly the rebuild's files brings the records of the splices below
    /// with it, where their upstreams have the commits it names; otherwise the
    /// folder stays as it is, whatever its history.
    fn record_bump(&mut self, c: &Classified, path: &str) -> Res<()> {
        let target = commit_of(&c.target_ref).unwrap_or_default();
        let folder = git(&["rev-parse", &format!("HEAD:{path}")])
            .out()
            .ok_or(Fail::Soft)?;
        let (bumped, below) = match tree_of(&target) {
            Some(tree) if has_rebuilt_files(c) => match self.records_below(path, &tree) {
                Some(below) => (tree, below),
                None => (folder.clone(), Vec::new()),
            },
            _ => (folder.clone(), Vec::new()),
        };
        self.commit_synced(c, path, &folder, &bumped, &target, "bump")?;
        log_ok(format!(
            "{path}: bumped the synced commit to {}",
            short(&target)
        ));
        for (nested, recorded) in below {
            log_ok(
                Status::new(format!(
                    "{nested}: bumped the synced commit to {}",
                    short(&recorded)
                ))
                .hint(format!("{path} records it at {}", short(&target))),
            );
        }
        Ok(())
    }

    /// The splices below <path> that upstream tree <tree> records at another
    /// commit than the folder does, with that commit; none if one of those
    /// commits isn't on a fetched branch or tag of any upstream its splice
    /// names.
    fn records_below(&mut self, path: &str, tree: &str) -> Option<Vec<(String, String)>> {
        let mut changed = Vec::new();
        for below in self.nested_splices(tree) {
            let recorded = git(&[
                "config",
                "--blob",
                &format!("{tree}:{below}/{STATE_FILE}"),
                "splice.commit",
            ])
            .out()
            .unwrap_or_default();
            let nested = format!("{path}/{below}");
            if recorded == splice_config(&nested, "commit", "HEAD") {
                continue;
            }
            if !self.on_an_upstream_of(&nested, &recorded) {
                return None;
            }
            changed.push((nested, recorded));
        }
        Some(changed)
    }

    /// Succeeds if commit <commit> is on a fetched branch or tag of any
    /// upstream splice <path> names: the pull above fetches them all.
    fn on_an_upstream_of(&mut self, path: &str, commit: &str) -> bool {
        if quietly(|| contained(self.require_upstream_list(path))).is_err() {
            return false;
        }
        let names = self.upstream_lists.get(path).cloned().unwrap_or_default();
        names.iter().any(|name| {
            let url = self.url_of(path, name);
            let key = self.upstream_key(&url).unwrap_or_default();
            !key.is_empty()
                && git(&[
                    "for-each-ref",
                    "--count=1",
                    "--contains",
                    commit,
                    &format!("refs/splices/{key}/"),
                ])
                .out()
                .is_some_and(|refs| !refs.is_empty())
        })
    }

    /// Commits <target> as the synced commit of splice <path>, with the
    /// message of <verb>: the folder goes from tree <folder> to tree <new>,
    /// whose own state file is replaced.
    fn commit_synced(
        &mut self,
        c: &Classified,
        path: &str,
        folder: &str,
        new: &str,
        target: &str,
        verb: &str,
    ) -> Res<()> {
        let base_blob = state_file_blob("HEAD", path).ok_or(Fail::Soft)?;
        let new_blob = state_blob(path, &[("commit", target)])?;
        let message =
            self.commit_message(message::DEFAULT, Self::message_for(c, verb, path, target))?;
        if splice_in(
            path,
            Some(folder),
            Some(&base_blob),
            new,
            &new_blob,
            &message,
        )
        .is_err()
        {
            return fail(format!("{path}: {verb} failed"));
        }
        Ok(())
    }

    /// The tag or commit the default-pin of the splice's upstream in use names
    /// is here, or it has none.
    fn pin_here(&self, path: &str) -> bool {
        let pin = self.upstream_setting(path, &self.name_of(path), "default-pin");
        if pin.is_empty() {
            true
        } else if is_commit_id(&pin) {
            commit_here(&pin)
        } else {
            let key = self.key_of(path);
            ref_exists(&format!(
                "refs/splices/{}/tags/{pin}",
                if key.is_empty() { "." } else { &key }
            ))
        }
    }

    /// Reloads upstream selection after a parent changes a .splice. Pull gets
    /// a plan for newly named upstreams or missing history; merge checks that
    /// required history was fetched already. None means no download is needed.
    fn prepare_splice_reload(
        &mut self,
        path: &str,
        branch: &str,
        verb: &str,
        upstream: Option<&str>,
    ) -> Res<Option<FetchPlan>> {
        let old_urls: Vec<String> = self
            .upstream_lists
            .get(path)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|name| self.url_of(path, name))
            .collect();
        contained(self.load_splice_upstream(path))?;
        if let Some(upstream) = upstream {
            contained(self.use_upstreams(upstream, &[path.to_string()]))?;
        }
        let mut entries = Vec::new();
        let mut used_is_new = false;
        for name in self.upstream_lists[path].clone() {
            if !old_urls.contains(&self.url_of(path, &name)) {
                if name == self.name_of(path) {
                    used_is_new = true;
                }
                entries.push((path.to_string(), name));
            }
        }
        // Any upstream the splice names may have them: the pull above may have
        // taken them from another one than this pull uses.
        if !synced_commit_here(path) || !self.pin_here(path) {
            if upstream.is_some() {
                used_is_new = true;
            }
            for entry in self.every_upstream_entry(&[path.to_string()])? {
                if !entries.contains(&entry) {
                    entries.push(entry);
                }
            }
        }
        if entries.is_empty() {
            return Ok(None);
        }
        if verb == "pull" {
            return self.prepare_fetch(branch, &entries).map(Some);
        } else if used_is_new && (!self.splice_fetched(path) || !synced_commit_here(path)) {
            log_warn(
                Status::new(format!("{path}: no upstream branches recorded"))
                    .hint("fetch first:")
                    .command(
                        cmd(["git", "splice", "fetch"])
                            .args(self.upstream_words(path))
                            .operands([path]),
                    ),
            );
            return Err(Fail::Soft);
        }
        Ok(None)
    }

    fn complete_splice_reload(&mut self, path: &str, failures: FetchFailures) -> Res<()> {
        if !failures.is_empty() {
            return Err(Fail::Soft);
        }
        // A fetch by hash can fail quietly when no upstream has the commit.
        if !synced_commit_here(path) {
            let synced = splice_config(path, "commit", "HEAD");
            return fail(format!(
                "{path}: its synced commit {}, from a pull above, isn't on its upstream any more",
                short(&synced)
            ));
        }
        Ok(())
    }

    /// Merges every given path, stopping at the first one that leaves a
    /// conflict: another cherry-pick can't start before it's resolved. Top-down:
    /// a splice goes before the ones below it, whose .splice its merge may
    /// change, and a failure stops them. Fails if anything was skipped or failed.
    pub fn merge_paths(&mut self, branch: &str, verb: &str, given: &[String]) -> Res<()> {
        let mut progress = MergeProgress::new(self, branch, verb, given);
        while !progress.done() {
            progress.advance(self)?;
        }
        progress.finish(self)
    }

    /// Prepares one descendant's changed .splice for reload after a merge.
    /// A failed preparation blocks its descendants.
    fn prepare_below_path(
        &mut self,
        path: &str,
        branch: &str,
        verb: &str,
        selected: &[String],
        (before, loaded): (&str, &mut HashMap<String, Option<String>>),
        failures: &mut Vec<String>,
    ) -> Res<Option<FetchPlan>> {
        if first_above(path, failures).is_some() {
            return Ok(None);
        }
        let blob = state_file_blob("HEAD", path);
        let last = loaded
            .entry(path.to_string())
            .or_insert_with(|| state_file_blob(before, path));
        // An unchanged .splice whose synced commit is missing was reported
        // by an earlier run, whose merge above is committed: report it again.
        if blob.is_none() || (*last == blob && synced_commit_here(path)) {
            return Ok(None);
        }
        loaded.insert(path.to_string(), blob);
        // --upstream names one of the selected splice's upstreams.
        let upstream = if selected.iter().any(|selected| selected == path) {
            Some(self.args.upstream.clone())
        } else if verb == "merge" {
            // Nothing to fetch, and nothing of its own to merge: only the
            // upstreams the splices below it follow.
            if contained(self.load_splice_upstream(path)).is_err() {
                failures.push(path.to_string());
            }
            return Ok(None);
        } else {
            None
        };
        match self.prepare_splice_reload(path, branch, verb, upstream.as_deref()) {
            Err(Fail::Hard) => return Err(Fail::Hard),
            Err(_) => failures.push(path.to_string()),
            Ok(plan) => return Ok(plan),
        }
        Ok(None)
    }
}

enum MergePhase {
    Merge,
    Discover(String),
    Reload {
        paths: Vec<String>,
        next: usize,
    },
    FetchReload {
        paths: Vec<String>,
        next: usize,
        plan: FetchPlan,
    },
    FetchedReload {
        paths: Vec<String>,
        next: usize,
        results: FetchResults,
    },
    Done,
}

pub(crate) struct MergeProgress {
    paths: Vec<String>,
    next: usize,
    before: String,
    loaded: HashMap<String, Option<String>>,
    failures: Vec<String>,
    skipped: Vec<String>,
    /// What became of each path merged so far, as decided.
    outcomes: Vec<(String, Task)>,
    /// The path whose merge left a conflict, which the ones after it wait on.
    conflict: Option<String>,
    recursive: bool,
    branch: String,
    verb: String,
    tracked_branch: Option<String>,
    phase: MergePhase,
}

impl MergeProgress {
    pub(crate) fn new(repo: &Repo, branch: &str, verb: &str, given: &[String]) -> Self {
        Self {
            paths: splices_in_order(false, given),
            next: 0,
            before: git(&["rev-parse", "HEAD"]).out().unwrap_or_default(),
            loaded: HashMap::new(),
            failures: Vec::new(),
            skipped: Vec::new(),
            outcomes: Vec::new(),
            conflict: None,
            recursive: repo.args.has_flag("--recursive") || (verb == "pull" && repo.args.all),
            branch: branch.to_string(),
            verb: verb.to_string(),
            tracked_branch: repo
                .args
                .has_flag("--track")
                .then(|| repo.args.branch.clone()),
            phase: MergePhase::Merge,
        }
    }

    pub(crate) fn done(&self) -> bool {
        matches!(self.phase, MergePhase::Done)
    }

    /// What became of each path so far, and each still to merge.
    pub(crate) fn tasks(&self) -> Vec<(String, Task)> {
        self.paths
            .iter()
            .map(|path| {
                let task = self
                    .outcomes
                    .iter()
                    .find(|(settled, _)| settled == path)
                    .map(|(_, task)| task.clone())
                    .unwrap_or_else(|| {
                        if self.failures.contains(path) {
                            Task::Failed
                        } else if let Some(failed) = first_above(path, &self.failures)
                            .or_else(|| first_below(path, &self.failures))
                        {
                            Task::Blocked { by: failed }
                        } else {
                            Task::Pending { step: Step::Merge }
                        }
                    });
                (path.clone(), task)
            })
            .collect()
    }

    fn settle(&mut self, path: &str, task: Task) {
        self.outcomes.push((path.to_string(), task));
    }

    pub(crate) fn advance(&mut self, repo: &mut Repo) -> Res<()> {
        if let Some(event) = self.advance_event(repo)? {
            repo.context.emit(event);
        }
        Ok(())
    }

    pub(crate) fn advance_event(&mut self, repo: &mut Repo) -> Res<Option<ExecutionEvent>> {
        let branch = self.branch.as_str();
        let verb = self.verb.as_str();
        match std::mem::replace(&mut self.phase, MergePhase::Done) {
            MergePhase::Done => Ok(None),
            MergePhase::Merge => {
                if self.next >= self.paths.len() {
                    return Ok(None);
                }
                self.phase = MergePhase::Merge;
                let track = self.tracked_branch.is_some();
                let wanted = self.tracked_branch.clone().unwrap_or_default();
                let state_file_here = |path: &str| {
                    git(&["cat-file", "-e", &format!("HEAD:{path}/{STATE_FILE}")])
                        .q()
                        .ok()
                };
                let path = &self.paths[self.next].clone();
                self.next += 1;
                if splice_in_progress() {
                    self.skipped.push(path.clone());
                    let waits_on = self.conflict.clone().unwrap_or_default();
                    self.settle(path, Task::Blocked { by: waits_on });
                    return Ok(None);
                }
                // Reading its .splice again after a merge above failed, e.g. the
                // fetch of the upstream it names now; the reason came then.
                if self.failures.contains(path) {
                    log_err(format!(
                        "{path}: not {}, since its {STATE_FILE} from a merge above failed to load",
                        past_tense(verb)
                    ));
                    self.settle(path, Task::Failed);
                    return Ok(None);
                }
                if let Some(failed) = first_above(path, &self.failures) {
                    log_err(format!(
                        "{path}: not {}, since {failed} above it failed",
                        past_tense(verb)
                    ));
                    self.failures.push(path.clone());
                    self.settle(path, Task::Blocked { by: failed });
                    return Ok(None);
                }
                // Its merge could change the .splice of the failed one again: then
                // that one's failure would be about a file that's gone.
                if let Some(failed) = first_below(path, &self.failures) {
                    log_err(format!(
                        "{path}: not {}, since {failed} below it failed",
                        past_tense(verb)
                    ));
                    self.failures.push(path.clone());
                    self.settle(path, Task::Blocked { by: failed });
                    return Ok(None);
                }
                // A pull of a splice above this one may have removed it.
                if !state_file_here(path) {
                    let named = repo.args.paths.iter().any(|p| normalize_path(p) == *path);
                    match first_above(path, &self.paths) {
                        Some(above) if self.recursive && !named => {
                            log_ok(format!("{path}: removed by the {verb} of {above}"));
                        }
                        _ => log_ok(
                            Status::new(format!("{path}: not a splice any more"))
                                .hint(format!("nothing to {verb}")),
                        ),
                    }
                    self.settle(path, Task::Removed);
                    return Ok(None);
                }
                // A copy of a splice it's inside, by its id: pulling it brings in
                // another copy below, and that one the next, so recursion ends.
                let named = repo.args.paths.iter().any(|p| normalize_path(p) == *path);
                let id = splice_config(path, "id", "HEAD");
                if self.recursive && !named && !id.is_empty() {
                    let copied = repo
                        .all_paths
                        .iter()
                        .filter(|above| path.starts_with(&format!("{above}/")))
                        .find(|above| splice_config(above, "id", "HEAD") == id);
                    if let Some(above) = copied {
                        log_ok(
                            Status::new(format!("{path}: a copy of {above}, which it's inside"))
                                .hint(format!("not {}", past_tense(verb))),
                        );
                        let above = above.clone();
                        self.settle(path, Task::Copy { of: above });
                        return Ok(None);
                    }
                }
                let observed_head = commit_of("HEAD");
                match repo.merge_one(path, branch, verb) {
                    Err(Fail::Hard) => return Err(Fail::Hard),
                    Err(_) => self.failures.push(path.clone()),
                    Ok(()) => {
                        if track && !splice_in_progress() {
                            match repo.track_branch(path, branch, &wanted) {
                                Err(Fail::Hard) => return Err(Fail::Hard),
                                Err(_) => self.failures.push(path.clone()),
                                Ok(()) => {}
                            }
                        }
                    }
                }
                let pull_stopped = verb == "pull" && splice_in_progress();
                let outcome = if splice_in_progress() {
                    self.conflict = Some(path.clone());
                    Task::Conflict
                } else if self.failures.contains(path) {
                    Task::Failed
                } else {
                    Task::Done
                };
                self.settle(path, outcome);
                // The pull stops here: the splices the conflicted merge brings
                // in are fetched now, as a merge without a conflict would.
                // A failure here was reported; the run's summary still comes.
                if pull_stopped {
                    return match repo.fetch_below_conflict(path, &self.branch) {
                        Err(Fail::Hard) => Err(Fail::Hard),
                        Err(_) => Ok(None),
                        Ok((event, failures)) => {
                            for failed in failures {
                                if !self.failures.contains(&failed) {
                                    self.failures.push(failed);
                                }
                            }
                            Ok(event)
                        }
                    };
                }
                if !splice_in_progress() && !self.failures.contains(path) {
                    self.phase = MergePhase::Discover(path.clone());
                }
                if let Some(before) = observed_head {
                    if !splice_in_progress() {
                        if let Some(after) = commit_of("HEAD") {
                            if before != after {
                                return Ok(Some(ExecutionEvent::AfterMerge {
                                    path: path.clone(),
                                    head_before: before,
                                    head_after: after,
                                }));
                            }
                        }
                    }
                }

                Ok(None)
            }
            MergePhase::Discover(path) => {
                self.phase = MergePhase::Merge;
                let path = &path;
                // A splice its pull added is known from now on, so the
                // reading below fetches it; a recursive pull pulls it too.
                let added = if self.recursive || verb == "pull" {
                    repo.discover_below(path)?
                } else {
                    Vec::new()
                };
                if self.recursive {
                    for added in added {
                        // Below a selected splice, as the ones found before
                        // the pull: --branch names its upstream branch too.
                        if repo.selected.contains(path) && !repo.selected.contains(&added) {
                            repo.selected.push(added.clone());
                        }
                        let at = self
                            .paths
                            .iter()
                            .rposition(|known| added.starts_with(&format!("{known}/")))
                            .map_or(self.paths.len(), |above| above + 1);
                        self.paths.insert(at.max(self.next), added);
                    }
                }
                self.phase = MergePhase::Reload {
                    paths: splices_in_order(false, &repo.all_paths)
                        .into_iter()
                        .filter(|below| below.starts_with(&format!("{path}/")))
                        .collect(),
                    next: 0,
                };
                Ok(None)
            }
            MergePhase::Reload { paths, next } => {
                if let Some(path) = paths.get(next) {
                    let plan = repo.prepare_below_path(
                        path,
                        branch,
                        verb,
                        &self.paths,
                        (&self.before, &mut self.loaded),
                        &mut self.failures,
                    )?;
                    self.phase = match plan {
                        Some(plan) => MergePhase::FetchReload { paths, next, plan },
                        None => MergePhase::Reload {
                            paths,
                            next: next + 1,
                        },
                    };
                } else {
                    self.phase = MergePhase::Merge;
                }
                Ok(None)
            }
            MergePhase::FetchReload { paths, next, plan } => {
                self.phase = MergePhase::FetchedReload {
                    paths,
                    next,
                    results: repo.download(plan),
                };
                Ok(None)
            }
            MergePhase::FetchedReload {
                paths,
                next,
                results,
            } => {
                let reported = results.finish();
                let event = reported.as_ref().ok().map(|(_, event)| event.clone());
                let completed = reported
                    .and_then(|(failures, _)| repo.complete_splice_reload(&paths[next], failures));
                match completed {
                    Err(Fail::Hard) => return Err(Fail::Hard),
                    Err(_) => self.failures.push(paths[next].clone()),
                    Ok(()) => {}
                }
                self.phase = MergePhase::Reload {
                    paths,
                    next: next + 1,
                };
                Ok(event)
            }
        }
    }

    pub(crate) fn finish(&self, repo: &mut Repo) -> Res<()> {
        if !self.done() {
            return die("merge still has pending work");
        }
        let verb = self.verb.as_str();
        if !self.skipped.is_empty() {
            let conclude = if rebase_in_progress() {
                cmd(["git", "rebase", "--continue"])
            } else {
                cmd(["git", "commit"])
            };
            log_err(
                Status::new(format!(
                    "Not {} yet: {}",
                    past_tense(verb),
                    self.skipped.join(" ")
                ))
                .hint("resolve the conflict, then:")
                .command(conclude)
                .hint(format!("and re-run {verb}")),
            );
        }
        for failed in &self.failures {
            repo.context.leave_out(failed);
        }
        if self.skipped.is_empty() && self.failures.is_empty() {
            Ok(())
        } else {
            Err(Fail::Hard)
        }
    }
}

fn refuse_lacking_synced(c: &Classified, path: &str) -> Res<()> {
    if lacks_synced_by_reflog(c) {
        return fail(Status::new(format!("{path}: '{}' lacks the synced commit {}, and its reflog here doesn't show it ever had it", c.upstream_label, short(&c.synced))).hint("--rebase would drop that commit's changes"));
    }
    Ok(())
}

/// For --rebase: the upstream branch lacks the synced commit, and its
/// reflog doesn't show it had it: taking its files would drop the synced
/// commit's changes. That can't tell a branch that never had it from one
/// rewritten before this clone's reflog of it starts: nothing records which.
/// A tag or a commit that's pinned has no branch history to tell, and
/// passes.
fn lacks_synced_by_reflog(c: &Classified) -> bool {
    if c.target.kind != TargetKind::Branch || is_ancestor(&c.synced, &c.target_ref) {
        return false;
    }
    !reflog_had(&c.target_ref, &c.synced)
}

/// Merging <target> into rebuild <rebuilt> from <base> gives exactly
/// <target>'s files, without a conflict.
fn merge_gives(rebuilt: &str, base: &str, target: &str) -> bool {
    let merged = git(&[
        "merge-tree",
        "--write-tree",
        &format!("--merge-base={base}"),
        rebuilt,
        target,
    ])
    .q()
    .out();
    merged.is_some_and(|merged| merged.lines().next().map(str::to_string) == tree_of(target))
}

/// The splice's synced commit is here, or it has none.
pub fn synced_commit_here(path: &str) -> bool {
    let synced = splice_config(path, "commit", "HEAD");
    synced.is_empty() || commit_here(&synced)
}

/// Refuses the first submodule upstream commit <target> adds, or moves to
/// another commit, since upstream commit <base>. One it leaves alone merges
/// cleanly: the monorepo's side keeps what it has there.
fn refuse_changed_submodule(path: &str, base: &str, target: &str) -> Res<()> {
    let changes = git(&["diff-tree", "-r", "--no-renames", base, target])
        .out()
        .unwrap_or_default();
    let inner = changes.lines().find_map(|line| {
        let (fields, file) = line.split_once('\t')?;
        (fields.split(' ').nth(1) == Some(GITLINK)).then_some(file)
    });
    if let Some(inner) = inner {
        return fail(Status::new(format!("{path}: upstream has a submodule, {inner}, which nobody could check out in the monorepo")).hint("turn it into a splice in the upstream first"));
    }
    Ok(())
}

/// The options merge and pull share, on the repository.
pub fn apply_merge_options(repo: &mut Repo) -> Res<()> {
    repo.joins_rewritten = true;
    repo.merge_bump = repo.args.has_flag("--bump");
    repo.merge_no_fork_point = repo.args.has_flag("--no-fork-point");
    repo.merge_rebase = repo.args.has_flag("--rebase");
    if repo.merge_bump && repo.merge_rebase {
        return die("--bump and --rebase don't go together");
    }
    Ok(())
}

pub const MERGE_OPTIONS: &str =
    "--upstream --branch --track --bump --rebase --no-fork-point -m --message-template --shortlog";

impl Repo<'_> {
    /// For --rebuilt-commit: merges <commit>, which continues the splice's
    /// rebuild, e.g. with a pull made in a worktree of it, into the folder.
    /// A three-way merge from where <commit> left the rebuild, as one
    /// ordinary commit. The synced commit stays: <commit> isn't upstream's.
    fn merge_rebuilt_commit(&mut self, path: &str, commit: &str) -> Res<()> {
        let Some(given) = commit_of(commit) else {
            return die(format!("--rebuilt-commit: unknown commit: {commit}"));
        };
        let Some(rebuilt) = self.rebuild_splice(path, "HEAD")? else {
            return die(Status::new(format!(
                "{path}: no rebuild to continue, e.g. before its first fetch"
            ))
            .hint("fetch first:")
            .command(cmd(["git", "splice", "fetch"]).operands([path])));
        };
        let Some(base) = git(&["merge-base", &rebuilt, &given]).out() else {
            return die(Status::new(format!(
                "{path}: {} shares no history with its rebuild",
                short(&given)
            ))
            .hint("--rebuilt-commit takes a commit made on top of the rebuild:")
            .command(cmd(["git", "splice", "rebuild"]).operands([path])));
        };
        if base == given {
            log_ok(
                Status::new(format!(
                    "{path}: {} is part of the rebuild already",
                    short(&given)
                ))
                .hint("nothing to merge"),
            );
            return Ok(());
        }
        if upstream_has_state_file(&given) {
            return die(format!(
                "{path}: {} has a {STATE_FILE} at its root, which would replace {path}/{STATE_FILE}",
                short(&given)
            ));
        }
        self.refuse_unreadable_state_files(
            path,
            Some(&base),
            &given,
            "merge",
            &format!("fix it in a commit on top of {}", short(&given)),
        )
        .map_err(|_| Fail::Hard)?;
        refuse_changed_submodule(path, &base, &given)?;
        self.refuse_upstream_commits(path, &rebuilt, &given)?;
        let count = git(&["rev-list", "--count", &format!("{base}..{given}")])
            .out()
            .unwrap_or_default();
        let default = if count == "1" {
            git(&["log", "-1", "--format=%B", &given])
                .out()
                .unwrap_or_default()
        } else {
            format!("splice: merge {} into {path}", short(&given))
        };
        let message = self.given_message_or(default);
        let blob = state_file_blob("HEAD", path).ok_or(Fail::Hard)?;
        let base_folder = self
            .own_records_in(path, &base, &given)
            .map_err(|_| Fail::Hard)?;
        match splice_in(
            path,
            Some(&base_folder),
            Some(&blob),
            &format!("{given}^{{tree}}"),
            &blob,
            &message,
        ) {
            Err(_) => return die(format!("{path}: merge failed")),
            Ok(false) => {
                log_ok(
                    Status::new(format!(
                        "{path}: {}'s changes are in the folder already",
                        short(&given)
                    ))
                    .hint("nothing to merge"),
                );
                return Ok(());
            }
            Ok(true) => {}
        }
        log_ok(format!("{path}: merged {}", short(&given)));
        Ok(())
    }
}

impl Repo<'_> {
    /// --rebuilt-commit merges <commit> as the monorepo's own work and keeps
    /// the synced commit. A commit of the splice's upstream in <commit> that
    /// the rebuild lacks, e.g. from a pull in a worktree of it, would come in
    /// as local work too, and the next push would publish its changes again,
    /// in a commit of its own. A pull records it as the synced commit instead.
    fn refuse_upstream_commits(&mut self, path: &str, rebuilt: &str, given: &str) -> Res<()> {
        self.require_upstream_list(path)?;
        let names = self.upstream_lists.get(path).cloned().unwrap_or_default();
        let mut prefixes = Vec::new();
        for name in names {
            let url = self.url_of(path, &name);
            let key = self.upstream_key(&url)?;
            if !key.is_empty() {
                prefixes.push(format!("refs/splices/{key}/"));
            }
        }
        if prefixes.is_empty() {
            return Ok(());
        }
        let local = git(&["rev-list", given, "--not", rebuilt])
            .out()
            .unwrap_or_default();
        for commit in local.lines() {
            let mut args = vec![
                "for-each-ref",
                "--count=1",
                "--format=%(refname)",
                "--contains",
                commit,
            ];
            args.extend(prefixes.iter().map(String::as_str));
            if git(&args).out().is_some_and(|found| !found.is_empty()) {
                return die(Status::new(format!("{path}: {} has {}, a commit of its upstream that the rebuild lacks, which would come in as a local change", short(given), short(commit))).hint("to take the upstream's commits in instead:").command(cmd(["git", "splice", "pull"]).operands([path])));
            }
        }
        Ok(())
    }
}

pub fn run(context: &mut ExecutionContext, argv: &[String]) -> Res<i32> {
    let args = parse_args(USAGE, &format!("{MERGE_OPTIONS} --rebuilt-commit"), argv)?;
    args.require_one_splice_for_message()?;
    args.require_branch_for_track()?;
    let rebuilt_commit = args.rebuilt_commit.clone();
    if !rebuilt_commit.is_empty() && !args.message_template.is_empty() {
        return die(
            Status::new("--rebuilt-commit keeps the message of the commit it merges")
                .hint("-m replaces it, --message-template doesn't go with it"),
        );
    }
    if !rebuilt_commit.is_empty() {
        let given = [
            ("--upstream", !args.upstream.is_empty()),
            ("--branch", !args.branch.is_empty()),
            ("--track", args.has_flag("--track")),
            ("--bump", args.has_flag("--bump")),
            ("--rebase", args.has_flag("--rebase")),
            ("--no-fork-point", args.has_flag("--no-fork-point")),
        ];
        if let Some((option, _)) = given.into_iter().find(|(_, given)| *given) {
            return die(Status::new(
                "--rebuilt-commit merges the given commit, not an upstream branch",
            )
            .hint(format!("{option} doesn't go with it")));
        }
    }
    let mut repo = Repo::new(context, args);
    apply_merge_options(&mut repo)?;
    repo.open()?;
    // Before select_splices: a rebase in progress has detached HEAD.
    require_no_splice_in_progress()?;
    if !rebuilt_commit.is_empty() {
        // No upstream to choose: the commit is given, and the check for
        // upstream commits in it reads every upstream the splice names.
        repo.select_paths(Kind::Explicit, "merge")?;
        if repo.args.all || repo.selected.len() != 1 {
            return die("--rebuilt-commit takes exactly one splice");
        }
        let path = repo.selected[0].clone();
        repo.merge_rebuilt_commit(&path, &rebuilt_commit)?;
        return Ok(0);
    }
    repo.require_message_template(Message {
        command: "merge",
        upstream: KNOWN,
        old: KNOWN,
        new: KNOWN,
        ..Message::default()
    })?;
    repo.select_splices(Kind::Explicit, "merge")?;
    let branch = repo.monorepo_branch.clone();
    let selected = repo.selected.clone();
    repo.merge_paths(&branch, "merge", &selected)?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{git, with_repository};

    struct IncomingChild {
        parent: String,
        old_child: String,
        new_child: String,
    }

    fn incoming_child(context: &mut ExecutionContext) -> IncomingChild {
        git(&["config", "user.name", "Test"]);
        git(&["config", "user.email", "test@example.com"]);
        git(&["commit", "--allow-empty", "-qm", "initial"]);
        git(&["init", "-q", "--initial-branch=main", "child"]);
        std::fs::write("child/file", "old\n").unwrap();
        git(&["-C", "child", "add", "."]);
        git(&["-C", "child", "commit", "-qm", "old child"]);
        let old_child = git(&["-C", "child", "rev-parse", "HEAD"]);
        std::fs::write("child/file", "new\n").unwrap();
        git(&["-C", "child", "commit", "-qam", "new child"]);
        let new_child = git(&["-C", "child", "rev-parse", "HEAD"]);
        git(&["init", "-q", "--initial-branch=main", "parent"]);
        std::fs::write("parent/file", "parent\n").unwrap();
        git(&["-C", "parent", "add", "."]);
        git(&["-C", "parent", "commit", "-qm", "parent"]);
        let root = std::env::current_dir().unwrap();
        let parent_url = root.join("parent").to_string_lossy().into_owned();
        crate::clone::run(context, &[parent_url, "vendor/a".into()]).unwrap();
        std::fs::create_dir_all("parent/b").unwrap();
        std::fs::write("parent/b/file", "old\n").unwrap();
        std::fs::write(
            "parent/b/.splice",
            format!(
                "[splice]\n id = child\n commit = {old_child}\n[upstream \"origin\"]\n url = {}\n",
                root.join("child").display()
            ),
        )
        .unwrap();
        std::fs::write("parent/file", "changed upstream\n").unwrap();
        git(&["-C", "parent", "add", "."]);
        git(&["-C", "parent", "commit", "-qm", "introduce child"]);
        let parent = git(&["-C", "parent", "rev-parse", "HEAD"]);
        crate::fetch::run(context, &["vendor/a".into()]).unwrap();
        IncomingChild {
            parent,
            old_child,
            new_child,
        }
    }

    #[test]
    fn failed_reload_reports_failed_child_and_blocked_descendant_at_fetch_checkpoint() {
        with_repository(|| {
            let mut context = ExecutionContext::new();
            let incoming = incoming_child(&mut context);
            let root = std::env::current_dir().unwrap();
            std::fs::create_dir_all("parent/b/c").unwrap();
            std::fs::write(
                "parent/b/c/.splice",
                format!(
                    "[splice]\n id = grandchild\n commit = {}\n[upstream \"origin\"]\n url = {}\n",
                    incoming.old_child,
                    root.join("child").display()
                ),
            )
            .unwrap();
            git(&["-C", "parent", "add", "."]);
            git(&["-C", "parent", "commit", "-qm", "introduce grandchild"]);
            std::fs::rename("child", "child.offline").unwrap();
            let mut execution =
                crate::pull::start(&mut context, &["--recursive".into(), "vendor/a".into()])
                    .unwrap();
            let outcome = execution
                .run_until(|event| {
                    matches!(event, ExecutionEvent::AfterFetch { fetched }
                    if fetched.iter().any(|f| f.path == "vendor/a/b" && f.failed))
                })
                .unwrap();
            assert!(
                matches!(outcome, crate::execution::ExecutionOutcome::Paused(_)),
                "{outcome:?}"
            );
            assert_eq!(
                execution.tasks().per_splice,
                [
                    ("vendor/a".into(), Task::Done),
                    ("vendor/a/b".into(), Task::Failed),
                    (
                        "vendor/a/b/c".into(),
                        Task::Blocked {
                            by: "vendor/a/b".into()
                        }
                    ),
                ]
            );
            assert_eq!(execution.run().unwrap(), 1);
            assert_eq!(
                execution.tasks().per_splice,
                [
                    ("vendor/a".into(), Task::Done),
                    ("vendor/a/b".into(), Task::Failed),
                    (
                        "vendor/a/b/c".into(),
                        Task::Blocked {
                            by: "vendor/a/b".into()
                        }
                    ),
                ]
            );
        });
    }

    #[test]
    fn parent_merge_is_observable_before_discovery_fetches_and_schedules_its_new_child() {
        with_repository(|| {
            let mut context = ExecutionContext::new();
            let incoming = incoming_child(&mut context);
            let args = parse_args(
                USAGE,
                "--recursive",
                &["--recursive".into(), "vendor/a".into()],
            )
            .unwrap();
            let mut repo = Repo::new(&mut context, args);
            apply_merge_options(&mut repo).unwrap();
            repo.open().unwrap();
            repo.select_splices(Kind::Explicit, "pull").unwrap();
            let mut progress = MergeProgress::new(&repo, "main", "pull", &["vendor/a".into()]);
            assert!(!std::path::Path::new("vendor/a/b/.splice").exists());
            progress.advance(&mut repo).unwrap();
            assert!(matches!(&progress.phase, MergePhase::Discover(path) if path == "vendor/a"));
            assert_eq!(splice_config("vendor/a", "commit", "HEAD"), incoming.parent);
            assert_eq!(
                splice_config("vendor/a/b", "commit", "HEAD"),
                incoming.old_child
            );
            assert_eq!(std::fs::read_to_string("vendor/a/b/file").unwrap(), "old\n");
            assert!(!repo.all_paths.contains(&"vendor/a/b".into()));
            assert_eq!(progress.paths, ["vendor/a"]);
            progress.advance(&mut repo).unwrap();
            assert_eq!(progress.paths, ["vendor/a", "vendor/a/b"]);
            assert!(repo.selected.contains(&"vendor/a/b".into()));
            assert!(!repo.splice_fetched("vendor/a/b"));
            progress.advance(&mut repo).unwrap();
            assert!(matches!(progress.phase, MergePhase::FetchReload { .. }));
            assert!(!repo.splice_fetched("vendor/a/b"));
            progress.advance(&mut repo).unwrap();
            assert!(matches!(progress.phase, MergePhase::FetchedReload { .. }));
            assert!(repo.splice_fetched("vendor/a/b"));
            assert_eq!(std::fs::read_to_string("vendor/a/b/file").unwrap(), "old\n");
            std::fs::rename("parent", "parent.offline").unwrap();
            std::fs::rename("child", "child.offline").unwrap();
            while !progress.done()
                && splice_config("vendor/a/b", "commit", "HEAD") != incoming.new_child
            {
                progress.advance(&mut repo).unwrap();
            }
            assert_eq!(
                splice_config("vendor/a/b", "commit", "HEAD"),
                incoming.new_child
            );
            assert_eq!(std::fs::read_to_string("vendor/a/b/file").unwrap(), "new\n");
            while !progress.done() {
                progress.advance(&mut repo).unwrap();
            }
            progress.finish(&mut repo).unwrap();
            let head = git(&["rev-parse", "HEAD"]);
            progress.advance(&mut repo).unwrap();
            assert_eq!(git(&["rev-parse", "HEAD"]), head);
        });
    }

    #[test]
    fn descendant_reload_retains_its_position_between_sibling_upstream_fetches() {
        with_repository(|| {
            let mut context = ExecutionContext::new();
            let incoming = incoming_child(&mut context);
            git(&["clone", "-q", "child", "second"]);
            let root = std::env::current_dir().unwrap();
            std::fs::create_dir_all("parent/c").unwrap();
            std::fs::write("parent/c/file", "new\n").unwrap();
            std::fs::write(
                "parent/c/.splice",
                format!(
                    "[splice]\n id = second\n commit = {}\n[upstream \"origin\"]\n url = {}\n",
                    incoming.new_child,
                    root.join("second").display()
                ),
            )
            .unwrap();
            git(&["-C", "parent", "add", "."]);
            git(&["-C", "parent", "commit", "-qm", "introduce sibling"]);
            crate::fetch::run(&mut context, &["vendor/a".into()]).unwrap();
            let args = parse_args(
                USAGE,
                "--recursive",
                &["--recursive".into(), "vendor/a".into()],
            )
            .unwrap();
            let mut repo = Repo::new(&mut context, args);
            apply_merge_options(&mut repo).unwrap();
            repo.open().unwrap();
            repo.select_splices(Kind::Explicit, "pull").unwrap();
            let mut progress = MergeProgress::new(&repo, "main", "pull", &["vendor/a".into()]);
            progress.advance(&mut repo).unwrap();
            let merged_parent = git(&["rev-parse", "HEAD"]);
            progress.advance(&mut repo).unwrap();
            assert!(
                matches!(&progress.phase, MergePhase::Reload { paths, next: 0 }
                if paths == &["vendor/a/b", "vendor/a/c"])
            );
            assert!(!repo.splice_fetched("vendor/a/b"));
            assert!(!repo.splice_fetched("vendor/a/c"));
            progress.advance(&mut repo).unwrap();
            assert!(matches!(progress.phase, MergePhase::FetchReload { .. }));
            assert!(!repo.splice_fetched("vendor/a/b"));
            progress.advance(&mut repo).unwrap();
            assert!(matches!(progress.phase, MergePhase::FetchedReload { .. }));
            assert!(repo.splice_fetched("vendor/a/b"));
            assert!(!repo.splice_fetched("vendor/a/c"));
            assert_eq!(git(&["rev-parse", "HEAD"]), merged_parent);
            assert_eq!(
                splice_config("vendor/a/b", "commit", "HEAD"),
                incoming.old_child
            );
            std::fs::rename("parent", "parent.offline").unwrap();
            std::fs::rename("child", "child.offline").unwrap();
            std::fs::rename("second", "second.offline").unwrap();
            progress.advance(&mut repo).unwrap();
            while !progress.done()
                && !matches!(progress.phase, MergePhase::FetchedReload { next: 1, .. })
            {
                progress.advance(&mut repo).unwrap();
            }
            assert!(progress.failures.is_empty());
            progress.advance(&mut repo).unwrap();
            assert_eq!(progress.failures, ["vendor/a/c"]);
            assert_eq!(git(&["rev-parse", "HEAD"]), merged_parent);
            while !progress.done() {
                progress.advance(&mut repo).unwrap();
            }
            assert!(progress.finish(&mut repo).is_err());
            assert_eq!(progress.failures, ["vendor/a/c"]);
            assert_eq!(
                splice_config("vendor/a/b", "commit", "HEAD"),
                incoming.new_child
            );
            assert_eq!(std::fs::read_to_string("vendor/a/b/file").unwrap(), "new\n");
        });
    }

    #[test]
    fn completed_nested_download_is_validated_before_the_child_can_merge() {
        with_repository(|| {
            let mut context = ExecutionContext::new();
            incoming_child(&mut context);
            let missing = "1111111111111111111111111111111111111111";
            git(&[
                "-C",
                "parent",
                "config",
                "--file",
                "b/.splice",
                "splice.commit",
                missing,
            ]);
            git(&["-C", "parent", "add", "b/.splice"]);
            git(&[
                "-C",
                "parent",
                "commit",
                "-qm",
                "record unavailable child history",
            ]);
            crate::fetch::run(&mut context, &["vendor/a".into()]).unwrap();
            let args = parse_args(
                USAGE,
                "--recursive",
                &["--recursive".into(), "vendor/a".into()],
            )
            .unwrap();
            let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let recorded = events.clone();
            context.set_observer(move |event| recorded.lock().unwrap().push(event.clone()));
            let mut repo = Repo::new(&mut context, args);
            apply_merge_options(&mut repo).unwrap();
            repo.open().unwrap();
            repo.select_splices(Kind::Explicit, "pull").unwrap();
            let parent_before = git(&["rev-parse", "HEAD"]);
            let mut progress = MergeProgress::new(&repo, "main", "pull", &["vendor/a".into()]);
            while !progress.done() && !matches!(progress.phase, MergePhase::FetchedReload { .. }) {
                progress.advance(&mut repo).unwrap();
            }
            assert!(matches!(progress.phase, MergePhase::FetchedReload { .. }));
            assert!(repo.splice_fetched("vendor/a/b"));
            assert!(!commit_here(missing));
            assert!(progress.failures.is_empty());
            let merged_parent = git(&["rev-parse", "HEAD"]);
            std::fs::rename("parent", "parent.offline").unwrap();
            std::fs::rename("child", "child.offline").unwrap();
            progress.advance(&mut repo).unwrap();
            assert_eq!(progress.failures, ["vendor/a/b"]);
            assert_eq!(git(&["rev-parse", "HEAD"]), merged_parent);
            while !progress.done() {
                progress.advance(&mut repo).unwrap();
            }
            assert!(progress.finish(&mut repo).is_err());
            assert_eq!(git(&["rev-parse", "HEAD"]), merged_parent);
            assert_eq!(splice_config("vendor/a/b", "commit", "HEAD"), missing);
            assert_eq!(std::fs::read_to_string("vendor/a/b/file").unwrap(), "old\n");
            let observed = events.lock().unwrap();
            assert_eq!(
                *observed,
                vec![
                    ExecutionEvent::AfterMerge {
                        path: "vendor/a".into(),
                        head_before: parent_before,
                        head_after: merged_parent,
                    },
                    ExecutionEvent::AfterFetch {
                        fetched: vec![crate::execution::FetchedUpstream {
                            path: "vendor/a/b".into(),
                            upstream: "origin".into(),
                            url: std::env::current_dir()
                                .unwrap()
                                .join("child")
                                .to_string_lossy()
                                .into_owned(),
                            failed: false,
                        }],
                    },
                ],
                "observed events:\n{observed:#?}"
            );
        });
    }

    #[test]
    fn merge_conflict_skips_remaining_splices_without_discovering_children() {
        with_repository(|| {
            let mut context = ExecutionContext::new();
            incoming_child(&mut context);
            let child_url = std::env::current_dir()
                .unwrap()
                .join("child")
                .to_string_lossy()
                .into_owned();
            crate::clone::run(&mut context, &[child_url, "vendor/z".into()]).unwrap();
            std::fs::write("vendor/a/file", "changed locally\n").unwrap();
            git(&["add", "vendor/a/file"]);
            git(&["commit", "-qm", "local change"]);
            let unchanged = splice_config("vendor/z", "commit", "HEAD");
            let args = parse_args(
                USAGE,
                "--recursive",
                &["--recursive".into(), "--all".into()],
            )
            .unwrap();
            let mut repo = Repo::new(&mut context, args);
            apply_merge_options(&mut repo).unwrap();
            repo.open().unwrap();
            repo.select_splices(Kind::Explicit, "pull").unwrap();
            let mut progress = MergeProgress::new(
                &repo,
                "main",
                "pull",
                &["vendor/a".into(), "vendor/z".into()],
            );
            progress.advance(&mut repo).unwrap();
            assert!(splice_in_progress());
            assert!(!matches!(progress.phase, MergePhase::Discover(_)));
            assert!(!repo.all_paths.contains(&"vendor/a/b".into()));
            while !progress.done() {
                progress.advance(&mut repo).unwrap();
            }
            assert_eq!(progress.failures, ["vendor/a"]);
            assert_eq!(progress.skipped, ["vendor/z"]);
            assert!(progress.finish(&mut repo).is_err());
            assert_eq!(splice_config("vendor/z", "commit", "HEAD"), unchanged);
            assert!(splice_in_progress());
        });
    }
}
