//! The push rebuild: turns a splice's history in the monorepo into the commits
//! its upstream gets. The rebuild is deterministic -- the same history always
//! rebuilds into the same commits -- so status can compare it with the upstream
//! branch without remembering anything about earlier pushes. See
//! docs/07-design/README.md.
//!
//! The words used here, and in the rebuild cache, which keeps their results:
//!
//! - **Rebuild**: the splice's history as its upstream gets it, on top of the
//!   upstream commit it last synced with, or before any sync a new root
//!   commit; what `git splice rebuild <path>` prints. It can be asked for
//!   at any monorepo commit, not only HEAD.
//! - **Walk**: how a rebuild is made. It goes through the monorepo's
//!   first-parent commits since the last sync, or since the mount before
//!   any sync, oldest first, and makes an upstream commit for each one whose
//!   published tree differs from the one before. A splice that moved gets
//!   one walk per path it had.
//! - **Step**: one monorepo commit of a walk. The rebuilt commit after a step
//!   is the walk's tip so far.
//! - **Folder tree**: the Git tree of the splice's folder in a monorepo
//!   commit, `git rev-parse <commit>:<path>`; see [`folder_tree`].
//! - **Content tree**: a folder tree without the splice's own state file;
//!   see [`Repo::content_tree`].
//! - **Published tree**: a content tree as its upstream gets it, with each
//!   splice inside recorded at its rebuild rather than at the synced commit
//!   the monorepo recorded.

use crate::rebuild_cache::{
    is_fixed, is_fixed_after, is_id, LastNestedRebuild, PublishedTreeKey, RebuildKey, StepKey,
};
use crate::repo::*;
use crate::state::{state_blob_in, tree_with};
use crate::trace::{self, trace};
use crate::util::*;
use std::io::{BufRead, BufReader};
use std::process::Stdio;

/// For every git command that reads or writes a rebuilt commit: the rebuild
/// must come out the same for everyone, and i18n.commitEncoding would re-encode
/// each message and add an encoding header.
const ENCODING: [&str; 4] = [
    "-c",
    "i18n.commitEncoding=UTF-8",
    "-c",
    "i18n.logOutputEncoding=UTF-8",
];

fn encoded_git(args: &[&str]) -> Git {
    let mut all: Vec<&str> = ENCODING.to_vec();
    all.extend_from_slice(args);
    git(&all)
}

/// Where a commit's metadata comes from for a copy of it.
/// Names, emails and dates are UTF-8, as environment variables are text on
/// Windows; the message may have any bytes.
struct Copied<'a> {
    author: &'a str,
    email: &'a str,
    date: &'a str,
    committer: &'a str,
    committer_email: &'a str,
    committer_date: &'a str,
    message: &'a [u8],
}

impl<'a> Copied<'a> {
    /// From the fields of COPY_FORMAT, of commit <source>.
    fn from_fields(source: &str, fields: &[&'a [u8]]) -> Res<Copied<'a>> {
        let [author, email, date, committer, committer_email, committer_date, message] = fields
        else {
            return Err(Fail::Soft);
        };
        let text = |field: &'a [u8]| std::str::from_utf8(field).ok();
        let copied = || {
            Some(Copied {
                author: text(author)?,
                email: text(email)?,
                date: text(date)?,
                committer: text(committer)?,
                committer_email: text(committer_email)?,
                committer_date: text(committer_date)?,
                message,
            })
        };
        copied().ok_or_else(|| {
            log_err(format!(
                "commit {source} isn't supported: its author or committer isn't valid UTF-8"
            ));
            Fail::Soft
        })
    }
}

/// A new commit with <tree> and <parents> that copies author, committer and
/// message, the way `git subtree split` does. Never signed: a signature would
/// make the result differ from run to run.
fn write_copy(copied: &Copied, tree: &str, parents: &[String]) -> Res<String> {
    let mut args = vec!["commit-tree", "--no-gpg-sign", tree];
    for parent in parents {
        args.push("-p");
        args.push(parent);
    }
    let commit = encoded_git(&args)
        .env("GIT_AUTHOR_NAME", copied.author)
        .env("GIT_AUTHOR_EMAIL", copied.email)
        .env("GIT_AUTHOR_DATE", copied.date)
        .env("GIT_COMMITTER_NAME", copied.committer)
        .env("GIT_COMMITTER_EMAIL", copied.committer_email)
        .env("GIT_COMMITTER_DATE", copied.committer_date)
        .input(copied.message)
        .out();
    commit.ok_or(Fail::Soft)
}

const COPY_FORMAT: &str = "%an%x00%ae%x00%aD%x00%cn%x00%ce%x00%cD%x00%B";

fn copy_commit(source: &str, tree: &str, parents: &[String]) -> Res<String> {
    // --pretty=format: has no trailing newline, unlike --format= (tformat), so
    // the message comes out byte for byte as split copies it.
    let format = format!("--pretty=format:{COPY_FORMAT}");
    let output = encoded_git(&["log", "-1", "--no-show-signature", &format, source])
        .bytes()
        .ok_or(Fail::Soft)?;
    let fields: Vec<&[u8]> = output.splitn(7, |&byte| byte == 0).collect();
    write_copy(&Copied::from_fields(source, &fields)?, tree, parents)
}

/// Where a splice came from, read off a commit that moved it.
#[derive(Default)]
struct Moved {
    from: String,
    state_kept: bool,
}

/// A newer path of a splice, and the range of commits it applies to.
#[derive(Clone)]
pub struct Segment {
    pub path: String,
    pub range: String,
}

pub struct Lineage {
    pub last_sync: String,
    pub synced: String,
    pub path: String,
    pub before_path: String,
    pub upper: String,
    pub moves: Vec<Segment>,
}

pub struct MountLineage {
    pub mount: String,
    pub path: String,
    pub upper: String,
    pub moves: Vec<Segment>,
}

fn upper_of(range: &str) -> &str {
    range.split_once("..").map_or(range, |(_, upper)| upper)
}

fn lower_of(range: &str) -> &str {
    range.split_once("..").map_or(range, |(lower, _)| lower)
}

pub fn has_parent(rev: &str) -> bool {
    git(&["rev-parse", "--verify", "--quiet", &format!("{rev}^1")])
        .q()
        .ok()
}

/// The newest first-parent commit reachable from <rev> that changed the
/// splice's state file: the last sync, L. Every pull, clone and init writes
/// such a commit, and rebases and squash merges can't remove all of them.
fn splice_last_sync(path: &str, rev: &str) -> String {
    let spec = format!(":(top,literal){path}/{STATE_FILE}");
    git(&[
        "log",
        "--first-parent",
        "-1",
        "--no-show-signature",
        "--format=%H",
        rev,
        "--",
        &spec,
    ])
    .out()
    .unwrap_or_default()
}

/// A shallow clone's cut-off commit looks like the splice's last sync or mount
/// whether it is one or not, and the rebuild would fold the commits since the
/// real one into one.
fn refuse_shallow_start(name: &str, commit: &str) -> Res<()> {
    let shallow = git(&["rev-parse", "--git-path", "shallow"])
        .out()
        .unwrap_or_default();
    let cut_off =
        std::fs::read_to_string(shallow).is_ok_and(|file| file.lines().any(|line| line == commit));
    if cut_off {
        return fail(
            Status::new(format!(
                "{name}: this shallow clone may cut off where its rebuild starts, at {}",
                short(commit)
            ))
            .hint("fetch the whole history:")
            .command(cmd(["git", "fetch", "--unshallow"])),
        );
    }
    Ok(())
}

fn same_splice(path: &str, a: &str, b: &str, path_b: &str) -> bool {
    let id = splice_config(path, "id", a);
    !id.is_empty() && id == splice_config(path_b, "id", b)
}

fn tree_lines(rev_path: &str) -> Vec<String> {
    let mut lines: Vec<String> = git(&["ls-tree", "-r", rev_path])
        .out()
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect();
    lines.sort();
    lines
}

/// The folder that commit <rev> moved splice <path> from, if it did. The
/// splice's id says where it came from: the folder whose state file had that
/// id in <rev>'s first parent, and no longer has it in <rev>. If several
/// folders had the id, mirrors moved together, the one with the most files
/// unchanged at <path> wins, and on a tie the one with <path>'s folder name;
/// otherwise it's no move.
fn moved_from(rev: &str, path: &str) -> Moved {
    let mut moved = Moved::default();
    let id = splice_config(path, "id", rev);
    if id.is_empty() {
        return moved;
    }
    let parent = format!("{rev}^1");
    // Most often, as at a pull, the same splice was there before: no move.
    if splice_config(path, "id", &parent) == id || !has_parent(rev) {
        return moved;
    }
    let spec = format!(":(top,glob)**/{STATE_FILE}");
    let changed = git(&[
        "diff-tree",
        "-r",
        "-z",
        "--no-renames",
        "--name-only",
        "--diff-filter=DM",
        &parent,
        rev,
        "--",
        &spec,
    ])
    .bytes()
    .unwrap_or_default();
    let mut candidates: Vec<String> = Vec::new();
    for file in nul_fields(&changed) {
        let from = file
            .strip_suffix(&format!("/{STATE_FILE}"))
            .unwrap_or(&file)
            .to_string();
        if from != path
            && splice_config(&from, "id", &parent) == id
            && splice_config(&from, "id", rev) != id
        {
            candidates.push(from);
        }
    }
    if candidates.len() == 1 {
        moved.from = candidates.remove(0);
    } else if !candidates.is_empty() {
        let here = tree_lines(&format!("{rev}:{path}"));
        let mut best: Vec<String> = Vec::new();
        let mut best_score = -1i64;
        for from in candidates {
            // Files with the same name and content: lines both listings have.
            let score = tree_lines(&format!("{parent}:{from}"))
                .iter()
                .filter(|line| here.binary_search(line).is_ok())
                .count() as i64;
            if score > best_score {
                best = vec![from];
                best_score = score;
            } else if score == best_score {
                best.push(from);
            }
        }
        if best.len() == 1 {
            moved.from = best.remove(0);
        } else {
            let folder = path.rsplit('/').next().unwrap_or(path);
            let named: Vec<&String> = best
                .iter()
                .filter(|from| from.rsplit('/').next() == Some(folder))
                .collect();
            if named.len() == 1 {
                moved.from = named[0].clone();
            }
        }
    }
    if !moved.from.is_empty() {
        let was = git(&[
            "rev-parse",
            &format!("{parent}:{}/{STATE_FILE}", moved.from),
        ])
        .out();
        let is = git(&["rev-parse", &format!("{rev}:{path}/{STATE_FILE}")]).out();
        moved.state_kept = was == is;
    }
    moved
}

/// Follows splice <path> back from monorepo commit <upper> to its last sync.
/// Moves of the folder are followed; one that leaves the state file as it is
/// isn't a last sync.
pub fn splice_lineage(path: &str, upper: &str) -> Lineage {
    let mut path = path.to_string();
    let mut upper = upper.to_string();
    let mut moves = Vec::new();
    let mut last_sync = String::new();
    let mut before_path = String::new();
    loop {
        let commit = splice_last_sync(&path, &upper);
        if commit.is_empty() {
            break;
        }
        let moved = moved_from(&commit, &path);
        if !moved.state_kept {
            last_sync = commit;
            before_path = if moved.from.is_empty() {
                path.clone()
            } else {
                moved.from
            };
            break;
        }
        moves.push(Segment {
            path: path.clone(),
            range: format!("{commit}^1..{upper}"),
        });
        path = moved.from;
        upper = format!("{commit}^1");
    }
    let synced = if last_sync.is_empty() {
        String::new()
    } else {
        splice_config(&path, "commit", &last_sync)
    };
    Lineage {
        last_sync,
        synced,
        path,
        before_path,
        upper,
        moves,
    }
}

/// The monorepo commit that first recorded a synced commit, and where.
struct Record {
    commit: String,
    /// The splice's folder in the commit.
    path: String,
    /// Its folder in the commit's first parent: another one after a move.
    before_path: String,
}

/// The oldest commit in <upper>'s history whose state file of splice <path>
/// records <synced>. A move that carried the record along isn't it: the walk
/// goes on at the path the splice had before.
fn first_record(path: &str, upper: &str, synced: &str) -> Option<Record> {
    let mut path = path.to_string();
    let mut upper = upper.to_string();
    loop {
        let spec = format!(":(top,literal){path}/{STATE_FILE}");
        let recorded = git(&[
            "log",
            "--reverse",
            "--format=%H",
            &format!("-S{synced}"),
            &upper,
            "--",
            &spec,
        ])
        .out()
        .unwrap_or_default();
        let commit = recorded.lines().next()?.to_string();
        let moved = moved_from(&commit, &path);
        if moved.from.is_empty() {
            return Some(Record {
                before_path: path.clone(),
                path,
                commit,
            });
        }
        let parent = format!("{commit}^1");
        if splice_config(&moved.from, "commit", &parent) != synced {
            return Some(Record {
                commit,
                path,
                before_path: moved.from,
            });
        }
        path = moved.from;
        upper = parent;
    }
}

/// Continues the walk back to the splice's mount: the newest first-parent
/// commit whose first parent had no state file at the splice's path then, or
/// another splice's, and that's no move. Only the history from there on is
/// this splice's.
pub fn splice_lineage_to_mount(path: &str, upper: &str) -> MountLineage {
    let mut path = path.to_string();
    let mut upper = upper.to_string();
    let mut moves = Vec::new();
    let mut mount = String::new();
    if git(&["cat-file", "-e", &format!("{upper}:{path}/{STATE_FILE}")])
        .q()
        .ok()
    {
        loop {
            // Every commit the walk passes at one path has <upper>'s id: it
            // stops at the first whose parent has another.
            let id = splice_config(&path, "id", &upper);
            let spec = format!(":(top,literal){path}/{STATE_FILE}");
            // Read as it comes: the mount is usually among the newest of them,
            // and the rest of the history is long.
            let mut log = git(&[
                "log",
                "--first-parent",
                "--no-show-signature",
                "--format=%H",
                &upper,
                "--",
                &spec,
            ])
            .into_command();
            let mut child = log.stdin(Stdio::null()).stdout(Stdio::piped()).spawn().ok();
            let commits = child.as_mut().and_then(|child| child.stdout.take());
            let mut from = String::new();
            let mut at = String::new();
            for commit in commits
                .into_iter()
                .flat_map(|out| BufReader::new(out).lines())
            {
                let Ok(commit) = commit else { break };
                at.clone_from(&commit);
                if !id.is_empty()
                    && has_parent(&commit)
                    && splice_config(&path, "id", &format!("{commit}^1")) == id
                {
                    continue;
                }
                from = moved_from(&commit, &path).from;
                if from.is_empty() {
                    mount = commit;
                }
                break;
            }
            if let Some(child) = child.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
            if from.is_empty() {
                break;
            }
            moves.push(Segment {
                path: path.clone(),
                range: format!("{at}^1..{upper}"),
            });
            path = from;
            upper = format!("{at}^1");
        }
    }
    MountLineage {
        mount,
        path,
        upper,
        moves,
    }
}

/// What the rebuild at L, the last sync, builds on.
#[derive(Debug, PartialEq)]
enum BuildsOn {
    /// U(L): nothing unpushed came before L, or L took an upstream rewrite
    /// as it is.
    Synced,
    /// The rebuild before L, which already contains U(L), e.g. L only
    /// changed the state file.
    Earlier(String),
    /// The rebuild before L and U(L), joined: a pull merged a divergence.
    Both(String),
}

/// Where the rebuild before L, the last sync, stands to U(L).
enum Before {
    /// In U(L)'s history, or nothing came before L.
    InSynced,
    /// It contains U(L).
    ContainsSynced(String),
    /// Neither contains the other.
    Diverged(String),
}

/// The synced commit before L, which the upstream rewrote away: why the
/// rebuild at L refuses, where L mixed changes of its own into the pull.
#[derive(Debug, PartialEq)]
struct RewrittenAway(String);

/// What the rebuild at L builds on, or why it refuses: L mixed changes of
/// its own into a pull of a rewritten upstream branch. <rewritten_away> is
/// the synced commit before L, where the upstream rewrote it away; it's
/// asked only where the answer matters.
fn decide(
    before: Before,
    folder_is_synced: bool,
    joins_rewritten: bool,
    rewritten_away: impl FnOnce() -> Res<Option<String>>,
) -> Res<Result<BuildsOn, RewrittenAway>> {
    let earlier = match before {
        Before::InSynced => return Ok(Ok(BuildsOn::Synced)),
        Before::ContainsSynced(earlier) => return Ok(Ok(BuildsOn::Earlier(earlier))),
        Before::Diverged(earlier) => earlier,
    };
    // Merge and pull only compare with the rebuild: where L has changes of
    // its own, their pull is the way out, so they join all the same.
    if !folder_is_synced && joins_rewritten {
        return Ok(Ok(BuildsOn::Both(earlier)));
    }
    // A pull merged a divergence, and the rebuild joins both sides, unless
    // the upstream rewrote its branch.
    let Some(previous) = rewritten_away()? else {
        return Ok(Ok(BuildsOn::Both(earlier)));
    };
    // Joining both sides would publish the rewritten-away commits again.
    // Where L's folder is U(L), L took the rewrite as it is, as a pull after
    // a force-push does: the rebuild is U(L).
    if folder_is_synced {
        return Ok(Ok(BuildsOn::Synced));
    }
    Ok(Err(RewrittenAway(previous)))
}

/// The parents of the rebuild at L, the last sync, and the rebuild's start.
/// Where L's folder isn't U(L), L itself is copied, so the rebuild starts
/// where the one before L did.
fn parents_and_start(
    builds_on: BuildsOn,
    folder_is_synced: bool,
    synced: &str,
    last_sync: &str,
    before_start: Option<String>,
) -> (Vec<String>, Option<String>) {
    match builds_on {
        BuildsOn::Synced if !folder_is_synced => (
            vec![synced.to_string()],
            before_start.or_else(|| Some(last_sync.to_string())),
        ),
        BuildsOn::Synced => (vec![synced.to_string()], Some(last_sync.to_string())),
        BuildsOn::Earlier(earlier) => (vec![earlier], before_start),
        BuildsOn::Both(earlier) => (vec![earlier, synced.to_string()], before_start),
    }
}

/// One path a splice had, and the upper and lower end of the commits it had
/// that path in: newest first, as a lineage's moves, and the path at the last
/// sync last. That one has no lower end: its walk starts at the last sync,
/// not at a move.
struct Stretch {
    path: String,
    upper: String,
    lower: String,
}

fn stretches(lineage: &Lineage) -> Vec<Stretch> {
    let mut stretches: Vec<Stretch> = lineage
        .moves
        .iter()
        .map(|m| Stretch {
            path: m.path.clone(),
            upper: upper_of(&m.range).to_string(),
            lower: lower_of(&m.range).to_string(),
        })
        .collect();
    stretches.push(Stretch {
        path: lineage.path.clone(),
        upper: lineage.upper.clone(),
        lower: String::new(),
    });
    stretches
}

/// The splice above at <path>, whose upstream has the history of the splice
/// below up to its own last sync, found on the stretch <index> of the splice
/// below.
struct Above {
    path: String,
    last_sync: String,
    synced: String,
    index: usize,
}

/// A nested splice's history up to the last sync of a splice above it is in
/// that splice's upstream: a clone or pull of the splice above squashed it
/// into one commit here. So up to there, it's rebuilt from the upstream's
/// history, at the synced commit of the splice above, and that rebuild
/// stands in for the synced commit. Of the splices above, the one with the
/// newest last sync covers the most history; on a tie, the outermost. Only
/// where the upstream above has the same splice at the path: it may have
/// replaced it with another.
fn history_from_above(lineage: &Lineage) -> Option<Above> {
    if lineage.last_sync.is_empty() {
        return None;
    }
    let stretches = stretches(lineage);
    let mut best: Option<Above> = None;
    for (index, stretch) in stretches.iter().enumerate() {
        let mut dir = stretch.path.clone();
        while let Some(above) = splice_above_in(&stretch.upper, &dir) {
            dir = above.clone();
            let above_lineage = splice_lineage(&above, &stretch.upper);
            let (above_last, above_synced) = (above_lineage.last_sync, above_lineage.synced);
            if above_last.is_empty()
                || above_synced.is_empty()
                || !commit_here(&above_synced)
                || !is_ancestor(&lineage.last_sync, &above_last)
            {
                continue;
            }
            // On a newer path, only a last sync since the move to it.
            if !stretch.lower.is_empty() && is_ancestor(&above_last, &stretch.lower) {
                continue;
            }
            if best
                .as_ref()
                .is_some_and(|best| !is_ancestor(&best.last_sync, &above_last))
            {
                continue;
            }
            let inner = stretch
                .path
                .strip_prefix(&format!("{above}/"))
                .unwrap_or(&stretch.path);
            if splice_config(inner, "id", &above_synced)
                != splice_config(&stretch.path, "id", &stretch.upper)
            {
                continue;
            }
            // The upstream above lacks the splice's own synced commit, e.g.
            // when one commit moved both.
            let recorded = splice_config(inner, "commit", &above_synced);
            if index == stretches.len() - 1
                && recorded != lineage.synced
                && commit_here(&lineage.synced)
                && commit_here(&recorded)
                && !is_ancestor(&lineage.synced, &recorded)
            {
                continue;
            }
            best = Some(Above {
                path: above,
                last_sync: above_last,
                synced: above_synced,
                index,
            });
        }
        if best.is_some() {
            break;
        }
    }
    best
}

/// Without a synced commit, the walk starts at the mount: the range up to
/// the splice's newest commit on its oldest path, and the mount. None
/// without a mount.
fn from_mount(lineage: &mut Lineage, name: &str) -> Res<Option<(String, String)>> {
    let mount = splice_lineage_to_mount(&lineage.path, &lineage.upper);
    lineage.moves.extend(mount.moves);
    lineage.path = mount.path;
    lineage.upper = mount.upper;
    if mount.mount.is_empty() {
        return Ok(None);
    }
    refuse_shallow_start(name, &mount.mount)?;
    let range = if has_parent(&mount.mount) {
        format!("{}^1..{}", mount.mount, lineage.upper)
    } else {
        lineage.upper.clone()
    };
    Ok(Some((range, mount.mount)))
}

impl Repo<'_> {
    /// The published tree of splice <path>'s content tree <content_tree> at
    /// monorepo commit <at>: each splice inside it recorded at its own
    /// rebuild as of <at>, rather than at the synced commit the monorepo
    /// recorded, as its upstream gets it with the same push. Also whether
    /// there are splices inside it.
    fn published_tree_from(
        &mut self,
        path: &str,
        at: &str,
        content_tree: &str,
    ) -> Res<(String, bool)> {
        let without_synced = self.rebuild_without_synced;
        let what = || trace::subject("published tree", path, at, without_synced);
        if !is_fixed(at) {
            let published = self.make_published_tree(path, at, content_tree)?;
            trace(|| format!("{}: computed, not kept: {at} can move", what()));
            return Ok(published);
        }
        let key = PublishedTreeKey {
            path: path.to_string(),
            at: at.to_string(),
            content_tree: content_tree.to_string(),
            without_synced: self.rebuild_without_synced,
        };
        if let Some(published) = self.context.rebuild_cache().published_tree(&key) {
            trace(|| format!("{}: reused", what()));
            return Ok(published.clone());
        }
        let published = self.make_published_tree(path, at, content_tree)?;
        trace(|| format!("{}: computed", what()));
        self.context
            .rebuild_cache()
            .remember_published_tree(key, published.clone());
        Ok(published)
    }

    fn make_published_tree(
        &mut self,
        path: &str,
        at: &str,
        content_tree: &str,
    ) -> Res<(String, bool)> {
        let dirs = self.nested_splices(content_tree);
        // The splices right inside this one: the ones deeper are inside them,
        // and their rebuilds record those.
        let direct: Vec<&String> = dirs
            .iter()
            .filter(|dir| {
                !dirs
                    .iter()
                    .any(|other| dir.starts_with(&format!("{other}/")))
            })
            .collect();
        // Each child's folder as its rebuild has it, so the records inside it
        // are the ones the commit its .splice names has.
        let mut folders = Vec::new();
        let mut files = Vec::new();
        for dir in direct {
            let child = format!("{path}/{dir}");
            let recorded = splice_config(&child, "commit", at);
            let Some(rebuilt) = self.child_rebuild(&child, at)? else {
                continue;
            };
            // Commits that changed nothing in the end, e.g. a change and its
            // revert, leave the record: the child's push sends nothing then.
            // The child's push sends nothing when its folder is the recorded
            // commit's files, by the same comparison: the record stays then.
            if rebuilt == recorded
                || (commit_here(&recorded)
                    && self.folder_is(at, &child, tree_of(&recorded).as_ref())?)
            {
                continue;
            }
            let blob = state_blob_in(&child, at, &[("commit", &rebuilt)])?;
            folders.push((dir.clone(), Some(format!("{rebuilt}^{{tree}}"))));
            files.push((format!("{dir}/{STATE_FILE}"), blob));
        }
        Ok((tree_with(content_tree, &folders, &files)?, !dirs.is_empty()))
    }

    /// The rebuild of splice <child> at monorepo commit <rev>, for the record
    /// of the splice around it. The rebuild of that splice asks for it at
    /// each commit it walks, oldest first, so it goes on from the commit
    /// before when the child's last sync is the same, instead of walking the
    /// child's history from its last sync again.
    fn child_rebuild(&mut self, child: &str, rev: &str) -> Res<Option<String>> {
        // The rebuilds are kept by commit: a name such as HEAD can move.
        let rev = &commit_of(rev).ok_or(Fail::Soft)?;
        let last_sync = splice_last_sync(child, rev);
        let without_synced = self.rebuild_without_synced;
        let mut made = None;
        if let Some(last) = self
            .context
            .rebuild_cache()
            .last_nested_rebuild(child)
            .cloned()
        {
            if last.last_sync == last_sync
                && last.without_synced == without_synced
                && (last.at == *rev || goes_on_from(child, &last.at, rev))
            {
                made = Some(if last.at == *rev {
                    trace(|| {
                        format!(
                            "{}: reused",
                            trace::subject("rebuild", child, rev, without_synced)
                        )
                    });
                    Ok(last.rebuilt)
                } else {
                    trace(|| format!("step {child} at {}: reused", short(&last.at)));
                    let range = format!("{}..{rev}", last.at);
                    quietly(|| self.rebuild_walk(child, last.rebuilt, &range, false))
                });
            }
        }
        let made = match made.unwrap_or_else(|| quietly(|| self.rebuild_splice(child, rev))) {
            Ok(made) => made,
            Err(fail) => {
                // The rebuild around it records it: without it, that one would
                // come out other than what was pushed. Its message was quiet.
                let message = match fail {
                    // A splice inside this one may be what failed: its message
                    // is already this one's.
                    Fail::Said(message) => message,
                    Fail::Unfetched => Status::new(format!("{child}: can't be rebuilt here, and the rebuild of the splice around it records it")).hint("to fetch what it needs:").command(cmd(["git", "splice", "fetch"]).operands([child])),
                    _ => Status::new(format!(
                        "{child}: can't be rebuilt here, and the rebuild of the splice around it records it"
                    )),
                };
                log_err(message.clone());
                return Err(Fail::Said(message));
            }
        };
        self.context.rebuild_cache().remember_nested_rebuild(
            child.to_string(),
            LastNestedRebuild {
                last_sync,
                at: rev.to_string(),
                without_synced,
                rebuilt: made.clone(),
            },
        );
        Ok(made)
    }

    /// Folder tree of splice <path> in commit <rev> as its upstream gets it:
    /// without its state file, and each splice inside it recorded at its own
    /// rebuild. What an upstream commit's tree is compared with.
    pub fn published_tree(&mut self, rev: &str, path: &str) -> Res<Option<String>> {
        match self.content_tree(rev, path)? {
            Some(tree) => Ok(Some(self.published_tree_from(path, rev, &tree)?.0)),
            None => Ok(None),
        }
    }

    /// Upstream tree <tree> of splice <path>, read in the records of monorepo
    /// commit <rev>: each record of a splice inside it that is the one the
    /// rebuild writes at <rev> stands for <rev>'s own record there. The other
    /// direction of published_tree: what the folder would be.
    pub fn in_monorepo_terms(&mut self, rev: &str, path: &str, tree: &str) -> Res<String> {
        let mut published = None;
        let mut files = Vec::new();
        for dir in self.nested_splices(tree) {
            let theirs = splice_config(&dir, "commit", tree);
            let own = splice_config(&format!("{path}/{dir}"), "commit", rev);
            if theirs == own {
                continue;
            }
            let published = match &published {
                Some(found) => found,
                None => published.insert(self.published_tree(rev, path)?.unwrap_or_default()),
            };
            if published.is_empty() || theirs != splice_config(&dir, "commit", published) {
                continue;
            }
            let blob = state_blob_in(&dir, tree, &[("commit", &own)])?;
            files.push((format!("{dir}/{STATE_FILE}"), blob));
        }
        tree_with(tree, &[], &files)
    }

    /// Whether splice <path>'s folder in commit <rev> is upstream tree <tree>,
    /// read in <rev>'s records. Equal files are the quick answer: a record
    /// equal to <rev>'s own needs no reading.
    pub fn folder_is(&mut self, rev: &str, path: &str, tree: Option<&String>) -> Res<bool> {
        let Some(tree) = tree else {
            return Ok(false);
        };
        let folder = self.content_tree(rev, path)?;
        if folder.as_ref() == Some(tree) {
            return Ok(true);
        }
        Ok(folder == Some(self.in_monorepo_terms(rev, path, tree)?))
    }

    /// The tree of splice <path> in commit <rev>, without its state file, if
    /// the folder exists there.
    pub fn content_tree(&mut self, rev: &str, path: &str) -> Res<Option<String>> {
        match folder_tree(rev, path) {
            Some(tree) => Ok(Some(self.context.strip_state_tree(&tree)?)),
            None => Ok(None),
        }
    }

    /// The rebuild push sends for the splice at HEAD: the commit given with
    /// push --rebuilt-commit, if any, else its own.
    pub fn splice_rebuild(&mut self, path: &str) -> Res<Option<String>> {
        if let Some(given) = self.context.supplied_rebuilds.get(path) {
            return Ok(Some(given.clone()));
        }
        self.rebuild_splice(path, "HEAD")
    }

    /// Makes synced commit <synced> of splice <path> again, when its upstream
    /// lost it or doesn't have it yet: the rebuild of the commit before the
    /// one that first recorded it, as a push and then a pull --bump record
    /// it, or of that commit itself, as the rebuild of the splice around it
    /// records it. True if either gives the same commit.
    ///
    /// A clone or pull of a splice above squashed the history that recorded
    /// it into one commit here: then it's made again from the history of
    /// that splice's upstream, at the synced commit of the splice above.
    pub fn remake_synced(&mut self, path: &str, synced: &str) -> bool {
        if self.remake_synced_from(path, "HEAD", synced, path) {
            return true;
        }
        let lineage = splice_lineage(path, "HEAD");
        let mut segments = lineage.moves;
        segments.push(Segment {
            path: lineage.path,
            range: lineage.upper,
        });
        for segment in segments {
            let upper = upper_of(&segment.range);
            let mut dir = segment.path.clone();
            while let Some(above) = splice_above_in(upper, &dir) {
                dir = above.clone();
                let above_synced = splice_config(&above, "commit", upper);
                if above_synced.is_empty() || !commit_here(&above_synced) {
                    continue;
                }
                let inner = &segment.path[above.len() + 1..];
                if same_splice(inner, &above_synced, upper, &segment.path)
                    && splice_config(inner, "commit", &above_synced) == synced
                    && self.remake_synced_from(inner, &above_synced, synced, path)
                {
                    return true;
                }
            }
        }
        false
    }

    /// remake_synced for splice <path> at monorepo commit <upper>; <name> is
    /// its path in HEAD.
    fn remake_synced_from(&mut self, path: &str, upper: &str, synced: &str, name: &str) -> bool {
        let made = self.remake_synced_walk(path, upper, synced, name);
        if made {
            // The rebuilds kept so far may have found the commit missing.
            self.context.forget_rebuilds("made a synced commit again");
        }
        made
    }

    fn remake_synced_walk(&mut self, path: &str, upper: &str, synced: &str, name: &str) -> bool {
        let Some(record) = first_record(path, upper, synced) else {
            return false;
        };
        let before = format!("{}^1", record.commit);
        // The rebuild starts at the synced commit recorded before, which an
        // earlier push and bump may have lost the same way.
        let previous = splice_config(&record.before_path, "commit", &before);
        if !previous.is_empty()
            && !commit_here(&previous)
            && !self.remake_synced_from(&record.before_path, &before, &previous, name)
        {
            return false;
        }
        if matches!(self.rebuild_with_start(&record.before_path, &before, name), Ok((Some(made), _)) if made == synced)
        {
            return true;
        }
        // The rebuild of the splice around it records it in the commit that
        // changed its files: that commit, on the synced commit recorded before,
        // or as a root, after init.
        let start = (!previous.is_empty()).then_some(previous);
        let range = format!("{before}..{}", record.commit);
        matches!(self.rebuild_walk(&record.path, start, &range, false), Ok(Some(made)) if made == synced)
    }

    /// The upstream commit that represents the splice as of monorepo commit
    /// <rev>, or nothing if the splice has no content yet.
    pub fn rebuild_splice(&mut self, path: &str, rev: &str) -> Res<Option<String>> {
        Ok(self.rebuild_with_start(path, rev, path)?.0)
    }

    /// The commit the rebuild starts from, the splice's boundary B.
    pub fn splice_start(&mut self, path: &str, rev: &str) -> Res<Option<String>> {
        Ok(self.rebuild_with_start(path, rev, path)?.1)
    }

    /// A fetched branch of one of the splice's upstreams that has <synced> was
    /// rewritten past <commit>: the branch's reflog has it, as its fork point,
    /// but its history doesn't any more.
    fn rewritten_away(&mut self, path: &str, commit: &str, synced: &str) -> Res<bool> {
        self.require_upstream_list(path)?;
        for name in self.upstream_lists[path].clone() {
            let url = self.url_of(path, &name);
            let key = self.upstream_key(&url)?;
            if key.is_empty() {
                continue;
            }
            let refs = git(&[
                "for-each-ref",
                "--contains",
                synced,
                "--format=%(refname)",
                &format!("refs/splices/{key}/heads/"),
            ])
            .out()
            .unwrap_or_default();
            for reference in refs.lines() {
                let fork = git(&["merge-base", "--fork-point", reference, commit])
                    .q()
                    .out()
                    .unwrap_or_default();
                if fork == commit && !is_ancestor(commit, reference) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// The rebuild and its start.
    ///
    ///   1. L is the last sync (which follows the folder through moves) and
    ///      U(L) the synced commit recorded there. If L's folder equals U(L),
    ///      the rebuild starts at U(L), and L is the start.
    ///   2. If it differs -- a pull merged local changes in, or a squash merge
    ///      mixed local edits into the commit that changed the state file -- L
    ///      is rebuilt as a commit with L's folder, whose parents are what the
    ///      rebuild had before L and U(L). Local commits that were never pushed
    ///      keep their own identity.
    ///   3. Then one commit per first-parent commit after L whose folder
    ///      differs from the one before, under the path the folder had then. A
    ///      merge in the monorepo becomes one ordinary commit.
    ///
    /// Without a synced commit (after init, before any pull), the rebuild
    /// starts at the mount, as a root commit with the folder as it was then.
    /// Nothing from before the mount is published.
    ///
    /// <name> is the splice's path in HEAD, for its upstreams and messages,
    /// where step 2 rebuilds it at the path it had before a move.
    fn rebuild_with_start(
        &mut self,
        path: &str,
        rev: &str,
        name: &str,
    ) -> Res<(Option<String>, Option<String>)> {
        let without_synced = self.rebuild_without_synced;
        let what = || trace::subject("rebuild", path, rev, without_synced);
        // A name such as HEAD can move, as a pull commits.
        if !is_fixed(rev) {
            let rebuilt = self.make_rebuild_with_start(path, rev, name)?;
            trace(|| format!("{}: computed, not kept: {rev} can move", what()));
            return Ok(rebuilt);
        }
        let key = RebuildKey {
            path: path.to_string(),
            at: rev.to_string(),
            name: name.to_string(),
            without_synced: self.rebuild_without_synced,
        };
        if let Some(rebuilt) = self.context.rebuild_cache().rebuilt(&key) {
            trace(|| format!("{}: reused", what()));
            return Ok(rebuilt.clone());
        }
        let rebuilt = self.make_rebuild_with_start(path, rev, name)?;
        trace(|| format!("{}: computed", what()));
        self.context
            .rebuild_cache()
            .remember_rebuild(key, rebuilt.clone());
        Ok(rebuilt)
    }

    fn make_rebuild_with_start(
        &mut self,
        path: &str,
        rev: &str,
        name: &str,
    ) -> Res<(Option<String>, Option<String>)> {
        let mut lineage = splice_lineage(path, rev);
        if !lineage.last_sync.is_empty() {
            refuse_shallow_start(name, &lineage.last_sync)?;
        }
        let from_above = match history_from_above(&lineage) {
            Some(above) => self.take_history_from_above(&mut lineage, above, name)?,
            None => false,
        };
        if !lineage.synced.is_empty() && !commit_here(&lineage.synced) {
            // push --force: the upstream no longer has the synced commit, and
            // the monorepo's side replaces its history anyway.
            if !self.rebuild_without_synced {
                log_err(
                    Status::new(format!(
                        "{name}: synced commit {} isn't available locally",
                        short(&lineage.synced)
                    ))
                    .hint("to fetch it:")
                    .command(cmd(["git", "splice", "fetch"]).operands([name])),
                );
                return Err(Fail::Unfetched);
            }
            lineage.synced.clear();
        }

        let (prev, range, start) = if lineage.synced.is_empty() {
            let Some((range, mount)) = from_mount(&mut lineage, name)? else {
                return Ok((None, None));
            };
            (None, range, Some(mount))
        } else {
            let (prev, start) = self.rebuild_at_last_sync(&lineage, from_above, name)?;
            let range = format!("{}..{}", lineage.last_sync, lineage.upper);
            (prev, range, start)
        };

        let mut prev = self.rebuild_walk(&lineage.path, prev, &range, true)?;
        for segment in lineage.moves.iter().rev() {
            prev = self.rebuild_walk(&segment.path, prev, &segment.range, true)?;
        }
        Ok((prev, start))
    }

    /// Takes the history from <above> as the splice's start: its rebuild at
    /// the synced commit of the splice above stands in for the synced
    /// commit, and the walk starts on the path the splice had there. False if
    /// it can't be rebuilt there.
    fn take_history_from_above(
        &mut self,
        lineage: &mut Lineage,
        above: Above,
        name: &str,
    ) -> Res<bool> {
        let stretches = stretches(lineage);
        let stretch = &stretches[above.index];
        let inner = stretch
            .path
            .strip_prefix(&format!("{}/", above.path))
            .unwrap_or(&stretch.path)
            .to_string();
        let Some(rebuilt) = self.rebuild_with_start(&inner, &above.synced, name)?.0 else {
            return Ok(false);
        };
        // A newer last sync above: the splice had this path in its first
        // parent, or the one before, if the last sync is the move to it.
        if above.last_sync != lineage.last_sync {
            lineage.before_path = stretch.path.clone();
            if !stretch.lower.is_empty()
                && git(&["rev-parse", &format!("{}^1", above.last_sync)]).out()
                    == git(&["rev-parse", &stretch.lower]).out()
            {
                lineage.before_path = stretches[above.index + 1].path.clone();
            }
        }
        lineage.last_sync = above.last_sync;
        lineage.synced = rebuilt;
        // The walk starts on that path; only the moves after it are left.
        lineage.path = stretch.path.clone();
        lineage.upper = stretch.upper.clone();
        lineage.moves.truncate(above.index);
        Ok(true)
    }

    /// The rebuild at L, the last sync, and the rebuild's start: U(L) where
    /// L's folder is U(L), otherwise a copy of L on what came before.
    fn rebuild_at_last_sync(
        &mut self,
        lineage: &Lineage,
        from_above: bool,
        name: &str,
    ) -> Res<(Option<String>, Option<String>)> {
        let (last_sync, synced) = (&lineage.last_sync, &lineage.synced);
        let prev_tree = tree_of(synced).ok_or(Fail::Soft)?;
        let tree = if self.folder_is(last_sync, &lineage.path, Some(&prev_tree))? {
            Some(prev_tree.clone())
        } else {
            self.published_tree(last_sync, &lineage.path)?
        };
        // With the history from above, L's folder may equal it while the
        // monorepo's history before L has commits it lacks. They're joined
        // all the same. So is a move that changed the state file.
        let Some(tree) = tree
            .filter(|tree| *tree != prev_tree || from_above || lineage.before_path != lineage.path)
        else {
            return Ok((Some(synced.clone()), Some(last_sync.clone())));
        };
        let (before, before_start) = self.rebuild_before(lineage, name)?;
        let folder_is_synced = tree == prev_tree;
        let builds_on = self.builds_on(lineage, folder_is_synced, before, name)?;
        let (parents, start) =
            parents_and_start(builds_on, folder_is_synced, synced, last_sync, before_start);
        let prev = if parents.len() == 1 && Some(tree.as_str()) == tree_of(&parents[0]).as_deref() {
            parents[0].clone()
        } else {
            copy_commit(last_sync, &tree, &parents)?
        };
        Ok((Some(prev), start))
    }

    /// The rebuild before L, the last sync, and its start. Nothing where L is
    /// the mount: what came before isn't this splice's.
    fn rebuild_before(
        &mut self,
        lineage: &Lineage,
        name: &str,
    ) -> Res<(Option<String>, Option<String>)> {
        let first_parent = format!("{}^1", lineage.last_sync);
        if has_parent(&lineage.last_sync)
            && same_splice(
                &lineage.before_path,
                &first_parent,
                &lineage.last_sync,
                &lineage.path,
            )
        {
            return self.rebuild_with_start(&lineage.before_path, &first_parent, name);
        }
        Ok((None, None))
    }

    /// What the rebuild at L, the last sync, builds on, given <before>, the
    /// rebuild before L. Refuses where L mixed changes of its own into a pull
    /// of a rewritten upstream branch.
    fn builds_on(
        &mut self,
        lineage: &Lineage,
        folder_is_synced: bool,
        before: Option<String>,
        name: &str,
    ) -> Res<BuildsOn> {
        let synced = &lineage.synced;
        let before = match before {
            Some(earlier) if !is_ancestor(&earlier, synced) => {
                if is_ancestor(synced, &earlier) {
                    Before::ContainsSynced(earlier)
                } else {
                    Before::Diverged(earlier)
                }
            }
            _ => Before::InSynced,
        };
        let joins_rewritten = self.joins_rewritten;
        let rewritten_away = || {
            let first_parent = format!("{}^1", lineage.last_sync);
            let previous = splice_config(&lineage.before_path, "commit", &first_parent);
            let rewritten = !previous.is_empty()
                && commit_here(&previous)
                && !is_ancestor(&previous, synced)
                && self.rewritten_away(name, &previous, synced)?;
            Ok(rewritten.then_some(previous))
        };
        let RewrittenAway(previous) =
            match decide(before, folder_is_synced, joins_rewritten, rewritten_away)? {
                Ok(builds_on) => return Ok(builds_on),
                Err(refusal) => refusal,
            };
        fail(Status::new(format!("{name}: {} records {}, which the upstream rewrote from {}, and has changes of its own", short(&lineage.last_sync), short(synced), short(&previous))).hint("commit the folder's changes on top of the upstream branch yourself, push them there, then pull: the rebuild would publish the rewritten-away commits again"))
    }

    /// The rebuild of the splice along <range>, on top of upstream commit
    /// <start> (nothing: a new root): one commit per first-parent commit whose
    /// folder differs from the one before. A merge in the monorepo becomes one
    /// ordinary commit. With <remember>, a later walk goes on from where this
    /// one ended; one-off walks, such as a splice inside's per commit, aren't.
    fn rebuild_walk(
        &mut self,
        path: &str,
        start: Option<String>,
        range: &str,
        remember: bool,
    ) -> Res<Option<String>> {
        let mut prev = start;
        // Every field ends with a NUL; tformat adds a newline after each
        // commit, which then starts the next hash.
        let format = format!("--pretty=tformat:%H%x00{COPY_FORMAT}%x00");
        let spec = format!(":(top,literal){path}");
        let output = encoded_git(&[
            "log",
            "--reverse",
            "--first-parent",
            "--no-show-signature",
            &format,
            range,
            "--",
            &spec,
        ])
        .bytes()
        .ok_or(Fail::Soft)?;
        let fields: Vec<&[u8]> = output.split(|&byte| byte == 0).collect();
        let commits: Vec<&[&[u8]]> = fields.chunks_exact(8).collect();
        if commits.is_empty() {
            return Ok(prev);
        }
        let hash_of = |commit: &[&[u8]]| {
            let hash = commit[0].strip_prefix(b"\n").unwrap_or(commit[0]);
            String::from_utf8_lossy(hash).into_owned()
        };

        // The walk goes on from where an earlier one on these commits ended,
        // if its rebuilt commit is still here.
        let after = range.split_once("..").map_or("", |(after, _)| after);
        let onto = prev.clone().unwrap_or_default();
        let cached = remember && is_fixed_after(after) && (onto.is_empty() || is_id(&onto));
        let key = |commit: String| StepKey {
            path: path.to_string(),
            onto: onto.clone(),
            after: after.to_string(),
            at: commit,
        };
        let mut done = 0;
        let mut prev_tree = None;
        if cached {
            let cache = self.context.rebuild_cache();
            let newest = commits
                .iter()
                .enumerate()
                .rev()
                .find_map(|(n, commit)| Some((n, cache.get(&key(hash_of(commit)))?.clone())));
            if let Some((n, copy)) = newest {
                // gc may have pruned it: it's rebuilt then, quietly, and not
                // asked for from a partial clone's promisor remote.
                let tree = git(&[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{copy}^{{tree}}"),
                ])
                .q()
                .env("GIT_NO_LAZY_FETCH", "1")
                .out();
                let at = hash_of(commits[n]);
                if let Some(tree) = tree {
                    trace(|| format!("step {path} at {}: reused", short(&at)));
                    done = n + 1;
                    prev = Some(copy);
                    prev_tree = Some(tree);
                } else {
                    trace(|| {
                        format!(
                            "step {path} at {}: forgotten: its rebuilt commit is gone",
                            short(&at)
                        )
                    });
                }
            }
        }
        if done == 0 {
            prev_tree = match &prev {
                Some(commit) => Some(tree_of(commit).ok_or(Fail::Soft)?),
                None => None,
            };
        }

        let queries: String = commits[done..]
            .iter()
            .map(|commit| format!("{}:{path}\n", hash_of(commit)))
            .collect();
        let objects = git(&["cat-file", "--batch-check=%(objectname) %(objecttype)"])
            .input(queries)
            .out()
            .ok_or(Fail::Soft)?;
        // A splice inside this one gets recorded at its own rebuild, which
        // depends on more than this walk's commits, e.g. on the objects
        // fetched: such a walk isn't remembered.
        let mut nested = false;
        for (commit, object) in commits[done..].iter().zip(objects.lines()) {
            trace(|| format!("step {path} at {}: computed", short(&hash_of(commit))));
            let mut words = object.split(' ');
            let (Some(folder), Some("tree")) = (words.next(), words.next()) else {
                continue;
            };
            let tree = self.context.strip_state_tree(folder)?;
            let (tree, children) = self.published_tree_from(path, &hash_of(commit), &tree)?;
            nested |= children;
            if Some(&tree) == prev_tree.as_ref() {
                continue;
            }
            let parents: Vec<String> = prev.iter().cloned().collect();
            let copy = write_copy(
                &Copied::from_fields(&hash_of(commit), &commit[1..])?,
                &tree,
                &parents,
            )?;
            prev = Some(copy);
            prev_tree = Some(tree);
        }
        if let (true, false, Some(last), Some(copy)) =
            (cached, nested, commits[done..].last(), &prev)
        {
            self.context
                .rebuild_cache()
                .remember(key(hash_of(last)), copy.clone());
        }
        Ok(prev)
    }
}

/// Whether the child's rebuild at <rev> goes on from its rebuild at
/// <before>: on <rev>'s first-parent line, and no splice around <child>
/// synced in between. The commit right before is the common case, and
/// needs no walk of the history between.
fn goes_on_from(child: &str, before: &str, rev: &str) -> bool {
    let parent = git(&["rev-parse", "--verify", "--quiet", &format!("{rev}^1")]).out();
    if parent.as_deref() == Some(before) {
        return !synced_above_between(child, before, rev);
    }
    first_parent_reaches(rev, before) && !synced_above_between(child, before, rev)
}

/// Whether <ancestor> is on the first-parent line of <rev>: the walk from it
/// goes on along the same commits a walk from scratch would.
fn first_parent_reaches(rev: &str, ancestor: &str) -> bool {
    let range = format!("{ancestor}..{rev}");
    let oldest = git(&["rev-list", "--first-parent", "--reverse", &range])
        .out()
        .unwrap_or_default();
    let Some(oldest) = oldest.lines().next() else {
        return false;
    };
    git(&["rev-parse", "--verify", "--quiet", &format!("{oldest}^1")])
        .out()
        .is_some_and(|parent| parent == git(&["rev-parse", ancestor]).out().unwrap_or_default())
}

/// Whether a commit after <before> up to <rev> changed the .splice of a
/// splice around <child>: its history from above can start elsewhere then.
fn synced_above_between(child: &str, before: &str, rev: &str) -> bool {
    let parts: Vec<&str> = child.split('/').collect();
    let specs: Vec<String> = (1..parts.len())
        .map(|n| format!(":(top,literal){}/{STATE_FILE}", parts[..n].join("/")))
        .collect();
    if specs.is_empty() {
        return false;
    }
    let range = format!("{before}..{rev}");
    let mut args = vec!["rev-list", "--count", &range, "--"];
    args.extend(specs.iter().map(String::as_str));
    git(&args).out().is_none_or(|count| count != "0")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::ExecutionContext;
    use crate::rebuild_cache::diagram::assert_cache_diagram;
    use crate::test_support::{git, mount_nested_splices, mount_splice, with_repository};

    #[test]
    fn a_nested_rebuild_without_the_synced_commit_isnt_walked_on_from() {
        with_repository(|| {
            mount_nested_splices();
            let mount = git(&["rev-parse", "HEAD^"]);
            let change = git(&["rev-parse", "HEAD"]);
            let mut context = ExecutionContext::new();
            let mut repo = Repo::new(&mut context, Default::default());
            repo.open().unwrap();
            repo.rebuild_without_synced = true;
            repo.child_rebuild("vendor/a/b", &mount).unwrap();
            repo.rebuild_without_synced = false;
            repo.child_rebuild("vendor/a/b", &change).unwrap();
            assert_cache_diagram(
                repo.context,
                "b rebuilt as usual after a rebuild without its synced commit",
                r#"walks' last steps, in the file:
  vendor/a/b at "change b", walking the commits after - onto - -> B(change b)
  vendor/a/b at "mount", walking the commits after - onto - -> B(mount)
rebuilds, in memory:
  vendor/a/b at "change b" -> B(change b), from "mount"
  vendor/a/b at "mount" without synced -> B(mount), from "mount"
published trees, in memory:
  vendor/a/b at "change b": {file: two} -> {file: two}
  vendor/a/b at "mount" without synced: {file: one} -> {file: one}
last nested rebuilds, in memory:
  vendor/a/b at "change b", last synced at "mount" -> B(change b)"#,
            );
        });
    }

    #[test]
    fn a_published_tree_without_the_synced_commit_is_kept_apart() {
        with_repository(|| {
            let commit = mount_splice();
            let tree = git(&["rev-parse", "HEAD:vendor/a"]);
            let mut context = ExecutionContext::new();
            let mut repo = Repo::new(&mut context, Default::default());
            repo.open().unwrap();
            repo.published_tree_from("vendor/a", &commit, &tree)
                .unwrap();
            repo.rebuild_without_synced = true;
            repo.published_tree_from("vendor/a", &commit, &tree)
                .unwrap();
            assert_eq!(repo.context.rebuild_cache().published_trees_kept(), 2);
        });
    }

    fn not_asked() -> Res<Option<String>> {
        panic!("asked whether the upstream rewrote its branch")
    }

    fn decided(
        before: Before,
        folder_is_synced: bool,
        joins_rewritten: bool,
        rewritten: bool,
    ) -> Result<BuildsOn, RewrittenAway> {
        let rewritten_away = || Ok(rewritten.then(|| "previous".to_string()));
        decide(before, folder_is_synced, joins_rewritten, rewritten_away).unwrap()
    }

    #[test]
    fn decide_builds_on_the_synced_commit_where_nothing_unpushed_came_before_without_asking_about_a_rewrite(
    ) {
        let decision = decide(Before::InSynced, false, false, not_asked).unwrap();
        assert_eq!(decision, Ok(BuildsOn::Synced));
    }

    #[test]
    fn decide_builds_on_the_rebuild_before_where_it_contains_the_synced_commit_without_asking_about_a_rewrite(
    ) {
        let before = Before::ContainsSynced("earlier".into());
        let decision = decide(before, true, false, not_asked).unwrap();
        assert_eq!(decision, Ok(BuildsOn::Earlier("earlier".into())));
    }

    #[test]
    fn decide_joins_both_sides_of_a_divergence_the_upstream_did_not_rewrite_also_in_merge_and_pull()
    {
        for (folder_is_synced, joins_rewritten) in [(true, false), (false, false), (true, true)] {
            let decision = decided(
                Before::Diverged("earlier".into()),
                folder_is_synced,
                joins_rewritten,
                false,
            );
            assert_eq!(decision, Ok(BuildsOn::Both("earlier".into())));
        }
    }

    #[test]
    fn decide_takes_a_rewrite_as_it_is_where_the_folder_is_the_synced_commit_also_in_merge_and_pull(
    ) {
        for joins_rewritten in [false, true] {
            let decision = decided(
                Before::Diverged("earlier".into()),
                true,
                joins_rewritten,
                true,
            );
            assert_eq!(decision, Ok(BuildsOn::Synced));
        }
    }

    #[test]
    fn decide_refuses_changes_of_its_own_mixed_into_the_pull_of_a_rewrite_naming_the_commit_the_check_found_rewritten_away(
    ) {
        assert_eq!(
            decided(Before::Diverged("earlier".into()), false, false, true),
            Err(RewrittenAway("previous".into()))
        );
    }

    #[test]
    fn decide_in_merge_and_pull_joins_changes_of_their_own_without_asking_about_a_rewrite() {
        let before = Before::Diverged("earlier".into());
        let decision = decide(before, false, true, not_asked).unwrap();
        assert_eq!(decision, Ok(BuildsOn::Both("earlier".into())));
    }

    #[test]
    fn decide_passes_on_a_failure_to_tell_whether_the_upstream_rewrote_its_branch() {
        let before = Before::Diverged("earlier".into());
        assert!(decide(before, false, false, || Err(Fail::Soft)).is_err());
    }

    fn start(start: &str) -> Option<String> {
        Some(start.to_string())
    }

    #[test]
    fn parents_and_start_on_the_synced_commit_start_at_the_last_sync_where_the_folder_is_the_synced_commit(
    ) {
        let (parents, start_at) =
            parents_and_start(BuildsOn::Synced, true, "synced", "last", start("before"));
        assert_eq!(
            (parents, start_at),
            (vec!["synced".to_string()], start("last"))
        );
    }

    #[test]
    fn parents_and_start_on_the_synced_commit_start_where_the_rebuild_before_did_where_the_folder_differs(
    ) {
        let (parents, start_at) =
            parents_and_start(BuildsOn::Synced, false, "synced", "last", start("before"));
        assert_eq!(
            (parents, start_at),
            (vec!["synced".to_string()], start("before"))
        );
        let (_, start_at) = parents_and_start(BuildsOn::Synced, false, "synced", "last", None);
        assert_eq!(start_at, start("last"));
    }

    #[test]
    fn parents_and_start_on_the_rebuild_before_keep_its_start_even_without_one() {
        let earlier = || BuildsOn::Earlier("earlier".into());
        let (parents, start_at) =
            parents_and_start(earlier(), false, "synced", "last", start("before"));
        assert_eq!(
            (parents, start_at),
            (vec!["earlier".to_string()], start("before"))
        );
        assert_eq!(
            parents_and_start(earlier(), true, "synced", "last", None).1,
            None
        );
    }

    #[test]
    fn parents_and_start_of_a_join_have_the_rebuild_before_first_and_its_start() {
        let both = BuildsOn::Both("earlier".into());
        let (parents, start_at) = parents_and_start(both, false, "synced", "last", start("before"));
        assert_eq!(parents, vec!["earlier".to_string(), "synced".to_string()]);
        assert_eq!(start_at, start("before"));
    }

    #[test]
    fn stretches_list_each_path_newest_first_and_the_path_at_the_last_sync_without_a_lower_end() {
        // The splice was synced at old/a, moved to vendor/a in m1, and to
        // lib/a in m2.
        let lineage = Lineage {
            last_sync: "s".into(),
            synced: "u".into(),
            path: "old/a".into(),
            before_path: "old/a".into(),
            upper: "m1^1".into(),
            moves: vec![
                Segment {
                    path: "lib/a".into(),
                    range: "m2^1..HEAD".into(),
                },
                Segment {
                    path: "vendor/a".into(),
                    range: "m1^1..m2^1".into(),
                },
            ],
        };
        let ends: Vec<(String, String, String)> = stretches(&lineage)
            .into_iter()
            .map(|stretch| (stretch.path, stretch.upper, stretch.lower))
            .collect();
        let expected = [
            ("lib/a", "HEAD", "m2^1"),
            ("vendor/a", "m2^1", "m1^1"),
            ("old/a", "m1^1", ""),
        ]
        .map(|(path, upper, lower)| (path.to_string(), upper.to_string(), lower.to_string()));
        assert_eq!(ends, expected);
    }
}
