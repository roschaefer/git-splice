//! The push rebuild: turns a splice's history in the monorepo into the commits
//! its upstream gets. The rebuild is deterministic -- the same history always
//! rebuilds into the same commits -- so status can compare it with the upstream
//! branch without remembering anything about earlier pushes. See
//! docs/07-design/README.md.

use crate::rebuild_cache::{is_fixed_lower, is_id, Key};
use crate::repo::*;
use crate::state::{state_blob_in, tree_with};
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
        return fail(format!(
            "{name}: this shallow clone may cut off where its rebuild starts, at {} -- run 'git fetch --unshallow'",
            short(commit)
        ));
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

impl Repo<'_> {
    /// Folder tree <tree> of splice <path> at monorepo commit <rev>, with each
    /// splice inside it recorded at its own rebuild as of <rev>, rather than
    /// at the synced commit the monorepo recorded: what its upstream gets
    /// with the same push. Also whether there are splices inside it.
    fn record_children(&mut self, path: &str, rev: &str, tree: &str) -> Res<(String, bool)> {
        let dirs = self.nested_splices(tree);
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
            let recorded = splice_config(&child, "commit", rev);
            let Some(rebuilt) = self.child_rebuild(&child, rev)? else {
                continue;
            };
            // Commits that changed nothing in the end, e.g. a change and its
            // revert, leave the record: the child's push sends nothing then.
            // The child's push sends nothing when its folder is the recorded
            // commit's files, by the same comparison: the record stays then.
            if rebuilt == recorded
                || (commit_here(&recorded)
                    && self.folder_is(rev, &child, tree_of(&recorded).as_ref())?)
            {
                continue;
            }
            let blob = state_blob_in(&child, rev, &[("commit", &rebuilt)])?;
            folders.push((dir.clone(), Some(format!("{rebuilt}^{{tree}}"))));
            files.push((format!("{dir}/{STATE_FILE}"), blob));
        }
        Ok((tree_with(tree, &folders, &files)?, !dirs.is_empty()))
    }

    /// The rebuild of splice <child> at monorepo commit <rev>, for the record
    /// of the splice around it. The rebuild of that splice asks for it at
    /// each commit it walks, oldest first, so it goes on from the commit
    /// before when the child's last sync is the same, instead of walking the
    /// child's history from its last sync again.
    fn child_rebuild(&mut self, child: &str, rev: &str) -> Res<Option<String>> {
        // Set again by a failure inside this rebuild, not left from another.
        self.unrebuilt_child = None;
        // The rebuilds are kept by commit: a name such as HEAD can move.
        let rev = &commit_of(rev).ok_or(Fail::Soft)?;
        let last_sync = splice_last_sync(child, rev);
        let mut made = None;
        if let Some((sync, before, previous)) = self.child_rebuilds.get(child).cloned() {
            if sync == last_sync && (before == *rev || goes_on_from(child, &before, rev)) {
                made = Some(if before == *rev {
                    Ok(previous)
                } else {
                    let range = format!("{before}..{rev}");
                    quietly(|| self.rebuild_walk(child, previous, &range, false))
                });
            }
        }
        let made = match made.unwrap_or_else(|| quietly(|| self.rebuild_splice(child, rev))) {
            Ok(made) => made,
            Err(_) => {
                // The rebuild around it records it: without it, that one would
                // come out other than what was pushed. A splice inside this one
                // may be what failed, and its message is quiet here.
                let failed = match self.unrebuilt_child.take() {
                    Some(inner) if inner.starts_with(&format!("{child}/")) => inner,
                    _ => child.to_string(),
                };
                log_err(format!(
                    "{failed}: can't be rebuilt here, and the rebuild of the splice around it records it -- 'git splice fetch {}' fetches what it needs",
                    shell_quote(&failed)
                ));
                self.unrebuilt_child = Some(failed);
                return Err(Fail::Soft);
            }
        };
        self.child_rebuilds.insert(
            child.to_string(),
            (last_sync, rev.to_string(), made.clone()),
        );
        Ok(made)
    }

    /// Folder tree of splice <path> in commit <rev> as its upstream gets it:
    /// without its state file, and each splice inside it recorded at its own
    /// rebuild. What an upstream commit's tree is compared with.
    pub fn published_tree(&mut self, rev: &str, path: &str) -> Res<Option<String>> {
        match self.content_tree(rev, path)? {
            Some(tree) => Ok(Some(self.record_children(path, rev, &tree)?.0)),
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
        let Some(record) = first_record(path, upper, synced) else {
            return false;
        };
        let before = format!("{}^", record.commit);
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
        let start = (!previous.is_empty()).then_some(previous.clone());
        let range = format!("{before}..{}", record.commit);
        if matches!(self.rebuild_walk(&record.path, start, &range, false), Ok(Some(made)) if made == synced)
        {
            return true;
        }
        if previous.is_empty() {
            return false;
        }
        let lineage = splice_lineage_to_mount(&record.before_path, &before);
        if lineage.mount.is_empty() {
            return false;
        }
        let range = if has_parent(&lineage.mount) {
            format!("{}^1..{}", lineage.mount, lineage.upper)
        } else {
            lineage.upper
        };
        let mut segments = lineage.moves;
        segments.push(Segment {
            path: lineage.path,
            range,
        });
        let Some(tree) = tree_of(&previous) else {
            return false;
        };
        for (index, segment) in segments.iter().enumerate() {
            let spec = format!(":(top,literal){}/{STATE_FILE}", segment.path);
            let candidates = git(&[
                "log",
                "--first-parent",
                "--format=%H",
                &format!("-S{previous}"),
                &segment.range,
                "--",
                &spec,
            ])
            .out()
            .unwrap_or_default();
            for candidate in candidates.lines() {
                if !same_splice(&segment.path, candidate, &before, &record.before_path)
                    || splice_config(&segment.path, "commit", candidate) != previous
                    || !matches!(
                        self.folder_is(candidate, &segment.path, Some(&tree)),
                        Ok(true)
                    )
                {
                    continue;
                }
                let mut made = Some(previous.clone());
                let mut valid = true;
                for part in (0..=index).rev() {
                    let segment = &segments[part];
                    let range = if part == index {
                        format!("{candidate}..{}", upper_of(&segment.range))
                    } else {
                        segment.range.clone()
                    };
                    match self.rebuild_walk(&segment.path, made.clone(), &range, false) {
                        Ok(next) => made = next,
                        Err(_) => {
                            valid = false;
                            break;
                        }
                    }
                }
                if valid {
                    let range = format!("{before}..{}", record.commit);
                    if matches!(self.rebuild_walk(&record.path, made, &range, false), Ok(Some(made)) if made == synced)
                    {
                        return true;
                    }
                }
            }
        }
        false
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
        let lineage = splice_lineage(path, rev);
        let mut last_sync = lineage.last_sync;
        let mut synced = lineage.synced;
        let mut at = lineage.path;
        let mut before_path = lineage.before_path;
        let mut upper = lineage.upper;
        let mut moves = lineage.moves;
        if !last_sync.is_empty() {
            refuse_shallow_start(name, &last_sync)?;
        }

        // A nested splice's history up to the last sync of a splice above it
        // is in that splice's upstream: a clone or pull of the splice above
        // squashed it into one commit here. So up to there, it's rebuilt from
        // the upstream's history, at the synced commit of the splice above,
        // and that rebuild stands in for the synced commit. Of the splices
        // above, the one with the newest last sync covers the most history; on
        // a tie, the outermost. Only where the upstream above has the same
        // splice at the path: it may have replaced it with another.
        let mut seg_paths: Vec<String> = moves.iter().map(|m| m.path.clone()).collect();
        seg_paths.push(at.clone());
        let mut seg_uppers: Vec<String> = moves
            .iter()
            .map(|m| upper_of(&m.range).to_string())
            .collect();
        seg_uppers.push(upper.clone());
        let mut seg_lowers: Vec<String> = moves
            .iter()
            .map(|m| lower_of(&m.range).to_string())
            .collect();
        seg_lowers.push(String::new());
        let mut best: Option<(String, String, String, usize)> = None;
        if !last_sync.is_empty() {
            for k in 0..seg_paths.len() {
                let mut dir = seg_paths[k].clone();
                while let Some(above) = splice_above_in(&seg_uppers[k], &dir) {
                    dir = above.clone();
                    let above_lineage = splice_lineage(&above, &seg_uppers[k]);
                    let (above_last, above_synced) =
                        (above_lineage.last_sync, above_lineage.synced);
                    if above_last.is_empty()
                        || above_synced.is_empty()
                        || !commit_here(&above_synced)
                        || !is_ancestor(&last_sync, &above_last)
                    {
                        continue;
                    }
                    // On a newer path, only a last sync since the move to it.
                    if !seg_lowers[k].is_empty() && is_ancestor(&above_last, &seg_lowers[k]) {
                        continue;
                    }
                    if let Some((_, best_last, _, _)) = &best {
                        if !is_ancestor(best_last, &above_last) {
                            continue;
                        }
                    }
                    let inner = seg_paths[k]
                        .strip_prefix(&format!("{above}/"))
                        .unwrap_or(&seg_paths[k]);
                    if splice_config(inner, "id", &above_synced)
                        != splice_config(&seg_paths[k], "id", &seg_uppers[k])
                    {
                        continue;
                    }
                    // The upstream above lacks the splice's own synced commit,
                    // e.g. when one commit moved both.
                    let recorded = splice_config(inner, "commit", &above_synced);
                    if k == seg_paths.len() - 1
                        && recorded != synced
                        && commit_here(&synced)
                        && commit_here(&recorded)
                        && !is_ancestor(&synced, &recorded)
                    {
                        continue;
                    }
                    best = Some((above, above_last, above_synced, k));
                }
                if best.is_some() {
                    break;
                }
            }
        }
        let mut from_above = false;
        if let Some((best_above, best_last, best_synced, k)) = best {
            let inner = seg_paths[k]
                .strip_prefix(&format!("{best_above}/"))
                .unwrap_or(&seg_paths[k])
                .to_string();
            if let Some(rebuilt) = self.rebuild_splice(&inner, &best_synced)? {
                from_above = true;
                // A newer last sync above: the splice had this path in its
                // first parent, or the one before, if the last sync is the move
                // to it.
                if best_last != last_sync {
                    before_path = seg_paths[k].clone();
                    if !seg_lowers[k].is_empty()
                        && git(&["rev-parse", &format!("{best_last}^1")]).out()
                            == git(&["rev-parse", &seg_lowers[k]]).out()
                    {
                        before_path = seg_paths[k + 1].clone();
                    }
                }
                last_sync = best_last;
                synced = rebuilt;
                // The walk starts on that path; only the moves after it are left.
                at = seg_paths[k].clone();
                upper = seg_uppers[k].clone();
                moves.truncate(k);
            }
        }

        if !synced.is_empty() && !commit_here(&synced) {
            // push --force: the upstream no longer has the synced commit, and
            // the monorepo's side replaces its history anyway.
            if !self.rebuild_without_synced {
                return fail(format!(
                    "{name}: synced commit {} isn't available locally -- run 'git splice fetch {name}'",
                    short(&synced)
                ));
            }
            synced.clear();
        }

        let mut prev: Option<String> = None;
        let start: Option<String>;
        let range: String;
        if !synced.is_empty() {
            let mut rebuild_start = Some(last_sync.clone());
            prev = Some(synced.clone());
            let prev_tree = tree_of(&synced).ok_or(Fail::Soft)?;
            let tree = if self.folder_is(&last_sync, &at, Some(&prev_tree))? {
                Some(prev_tree.clone())
            } else {
                self.published_tree(&last_sync, &at)?
            };
            // With the history from above, L's folder may equal it while the
            // monorepo's history before L has commits it lacks. They're joined
            // all the same. So is a move that changed the state file.
            if let Some(tree) =
                tree.filter(|tree| *tree != prev_tree || from_above || before_path != at)
            {
                let mut before = None;
                let mut before_start = None;
                let first_parent = format!("{last_sync}^1");
                // Unless L is the mount: what came before isn't this splice's.
                if has_parent(&last_sync)
                    && same_splice(&before_path, &first_parent, &last_sync, &at)
                {
                    let result = self.rebuild_with_start(&before_path, &first_parent, name)?;
                    before = result.0;
                    before_start = result.1;
                }
                let parents: Vec<String>;
                match &before {
                    Some(earlier) if !is_ancestor(earlier, &synced) => {
                        if is_ancestor(&synced, earlier) {
                            // What came before already contains U(L), e.g. L
                            // only changed the state file: continue from there.
                            parents = vec![earlier.clone()];
                            rebuild_start = before_start;
                        } else {
                            // The synced commit before L isn't in U(L)'s
                            // history. If a fetched branch dropped it, the
                            // upstream rewrote its branch, and L mixed changes
                            // of its own into the pull. Joining both sides
                            // would publish the rewritten-away commits again;
                            // merge and pull only compare with the rebuild, and
                            // their pull is the way out.
                            let previous = splice_config(&before_path, "commit", &first_parent);
                            if !self.joins_rewritten
                                && !previous.is_empty()
                                && commit_here(&previous)
                                && !is_ancestor(&previous, &synced)
                                && self.rewritten_away(name, &previous, &synced)?
                            {
                                return fail(format!(
                                    "{name}: {} records {}, which the upstream rewrote from {}, and has changes of its own -- commit the folder's changes on top of the upstream branch yourself, push them there, then pull: the rebuild would publish the rewritten-away commits again",
                                    short(&last_sync),
                                    short(&synced),
                                    short(&previous)
                                ));
                            }
                            // A pull merged a divergence: join both sides.
                            parents = vec![earlier.clone(), synced.clone()];
                            rebuild_start = before_start;
                        }
                    }
                    _ => {
                        // Nothing unpushed before L: L's changes go on top of
                        // U(L). Where L's folder isn't U(L), L itself is
                        // copied, so the rebuild starts where the one before
                        // L did.
                        parents = vec![synced.clone()];
                        if tree != prev_tree && before_start.is_some() {
                            rebuild_start = before_start;
                        }
                    }
                }
                prev = if parents.len() == 1
                    && Some(tree.as_str()) == tree_of(&parents[0]).as_deref()
                {
                    Some(parents[0].clone())
                } else {
                    Some(copy_commit(&last_sync, &tree, &parents)?)
                };
            }
            range = format!("{last_sync}..{upper}");
            start = rebuild_start;
        } else {
            let mount = splice_lineage_to_mount(&at, &upper);
            moves.extend(mount.moves);
            at = mount.path;
            upper = mount.upper;
            if mount.mount.is_empty() {
                return Ok((None, None));
            }
            refuse_shallow_start(name, &mount.mount)?;
            range = if has_parent(&mount.mount) {
                format!("{}^1..{upper}", mount.mount)
            } else {
                upper.clone()
            };
            start = Some(mount.mount);
        }

        let mut prev = self.rebuild_walk(&at, prev, &range, true)?;
        for segment in moves.iter().rev() {
            prev = self.rebuild_walk(&segment.path, prev, &segment.range, true)?;
        }
        Ok((prev, start))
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
        let lower = range.split_once("..").map_or("", |(lower, _)| lower);
        let key_start = prev.clone().unwrap_or_default();
        let cached =
            remember && is_fixed_lower(lower) && (key_start.is_empty() || is_id(&key_start));
        let key = |commit: String| Key {
            path: path.to_string(),
            start: key_start.clone(),
            lower: lower.to_string(),
            commit,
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
                if let Some(tree) = tree {
                    done = n + 1;
                    prev = Some(copy);
                    prev_tree = Some(tree);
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
            let mut words = object.split(' ');
            let (Some(folder), Some("tree")) = (words.next(), words.next()) else {
                continue;
            };
            let tree = self.context.strip_state_tree(folder)?;
            let (tree, children) = self.record_children(path, &hash_of(commit), &tree)?;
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
