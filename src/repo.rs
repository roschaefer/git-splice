//! Discovery of the splices, their upstreams, keys and targets.

use crate::args::Args;
use crate::context::ExecutionContext;
use crate::message::{Message, Template};
use crate::util::*;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

/// Name of the state file inside every splice folder.
pub const STATE_FILE: &str = ".splice";
/// Name of the one upstream clone and init write into a new .splice.
pub const DEFAULT_UPSTREAM: &str = "origin";
const KEY_LOCK_TRIES: u32 = 50;
/// How many splices a message that asks for paths names.
const SPLICES_NAMED: usize = 5;

/// What a splice syncs with on the current branch.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum TargetKind {
    #[default]
    Branch,
    Tag,
    Commit,
}

#[derive(Clone, Default, Debug)]
pub struct Target {
    pub kind: TargetKind,
    /// The branch's or tag's name, or the commit id.
    pub name: String,
    /// Its fetched ref, or the commit id.
    pub reference: String,
}

impl Target {
    /// How a status line or a commit message names it.
    pub fn label(&self) -> String {
        match self.kind {
            TargetKind::Branch => self.name.clone(),
            TargetKind::Tag => format!("tags/{}", self.name),
            TargetKind::Commit => short(&self.name).to_string(),
        }
    }

    /// How a sentence names it.
    pub fn description(&self) -> String {
        match self.kind {
            TargetKind::Tag => format!("the tag '{}'", self.name),
            TargetKind::Commit => format!("the commit {}", short(&self.name)),
            TargetKind::Branch => format!("the '{}' branch", self.name),
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            TargetKind::Branch => "branch",
            TargetKind::Tag => "tag",
            TargetKind::Commit => "commit",
        }
    }
}

/// A splice's sync state.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum State {
    #[default]
    NoLocalBranches,
    MissingBranch,
    MissingPin,
    MissingSynced,
    UpToDate,
    Push,
    Pull,
    Diverged,
    UnrelatedHistory,
}

/// What classify_splice found.
#[derive(Clone, Default, Debug)]
pub struct Classified {
    pub state: State,
    pub upstream_branch: String,
    pub upstream_label: String,
    pub target: Target,
    pub target_ref: String,
    /// The commit <target_ref> named when classifying began. The state is
    /// computed from it, not from the ref, which a concurrent fetch may move.
    pub target_commit: Option<String>,
    pub synced: String,
    pub rebuilt: String,
}

/// Results of compare_with_default_branch.
#[derive(Clone, Default, Debug)]
pub struct Compared {
    pub rebuilt: String,
    pub default_branch: String,
    pub default_ref: String,
    pub new_commits: String,
    pub behind_commits: String,
    pub no_changes: bool,
}

pub struct Repo<'context> {
    pub context: &'context mut ExecutionContext,
    pub args: Args,
    pub all_paths: Vec<String>,
    /// Splices whose committed .splice can't be read, with why, in
    /// discovery order.
    pub unreadable: Vec<(String, Unreadable)>,
    pub upstream_lists: HashMap<String, Vec<String>>,
    pub upstream_urls: HashMap<(String, String), String>,
    pub default_upstreams: HashMap<String, String>,
    pub upstream_names: HashMap<String, String>,
    pub urls: HashMap<String, String>,
    pub keys: HashMap<String, String>,
    pub selected: Vec<String>,
    pub monorepo_branch: String,
    tracked: HashMap<String, String>,
    tracked_for: Option<String>,
    key_of_url: HashMap<String, String>,
    url_of_key: HashMap<String, String>,
    keys_loaded: bool,
    monorepo_default: OnceCell<String>,
    empty_tree: OnceCell<String>,
    pub uncommitted: HashMap<String, Uncommitted>,
    /// Each readable splice's id in HEAD: splices with the same id are
    /// mirrors.
    pub splice_ids: HashMap<String, String>,
    /// Splices whose synced commit was made again here, with the newest
    /// commit in its history that the upstream branch has.
    pub remade: HashMap<String, String>,
    pub rebuild_without_synced: bool,
    /// While a rebuild walks a splice's history in the upstream above: the
    /// splice's path there and its path in HEAD, which the splices inside it
    /// are named by.
    pub from_above: Option<(String, String)>,
    pub joins_rewritten: bool,
    pub merge_bump: bool,
    pub merge_rebase: bool,
    pub merge_no_fork_point: bool,
    message_template: Option<Template>,
    /// The unknown state file keys warned about, as "<file>: <key>".
    warned_keys: HashSet<String>,
    /// The commit or tree whose state files the splices' upstreams are read
    /// from: HEAD, except while a conflicted pull reads the upstream's.
    pub state_rev: String,
}

/// What Repo knows of each splice's upstreams, as read from one revision.
#[derive(Default)]
pub struct UpstreamState {
    upstream_lists: HashMap<String, Vec<String>>,
    upstream_urls: HashMap<(String, String), String>,
    default_upstreams: HashMap<String, String>,
    upstream_names: HashMap<String, String>,
    urls: HashMap<String, String>,
    keys: HashMap<String, String>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Uncommitted {
    Changes,
    NoChanges,
    Failed,
}

/// Whether a command needs paths or --all, or looks at every splice otherwise.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Explicit,
    Overview,
}

/// Holds the lock on the upstream keys while it lives.
pub struct KeyLock {
    path: std::path::PathBuf,
}

impl Drop for KeyLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.path);
    }
}

/// Upstream commit <commit> has a state file at its root: bringing it in
/// would replace the splice's own.
pub fn upstream_has_state_file(commit: &str) -> bool {
    git(&["cat-file", "-e", &format!("{commit}:{STATE_FILE}")])
        .q()
        .ok()
}

/// What a state file names: its upstreams' names and URLs, in order, and the
/// default upstream, empty with several upstreams and none named.
struct StateFile {
    pub id: String,
    pub names: Vec<String>,
    pub urls: Vec<String>,
    pub default: String,
}

/// Why a state file can't be read: the fact, starting with the file's name,
/// and how to fix it in the monorepo, if there's a way.
pub type Unreadable = Status;

impl Status {
    /// The two ways to give the monorepo a default branch, for a refusal
    /// that needs one.
    pub fn how_to_set_monorepo_default_branch(self) -> Status {
        self.hint("set it, then re-run:")
            .command(cmd(["git", "config", "init.defaultBranch"]).fill_in("<branch>"))
            .hint("or:")
            .command(cmd(["git", "remote", "set-head", "origin", "--auto"]))
    }
}

/// Why a splice in the tree of <unreadable> isn't used.
pub fn in_tree_of(unreadable: &str) -> String {
    format!("in the splice tree of {unreadable}, whose {STATE_FILE} can't be read")
}

fn unreadable<T>(why: impl Into<Status>) -> Result<T, Unreadable> {
    Err(why.into())
}

/// Reads <file> from <tree>, using <rev> to name its source in diagnostics.
fn read_state_file(
    tree: &str,
    rev: &str,
    file: &str,
    warnings: &mut Vec<String>,
) -> Result<StateFile, Unreadable> {
    let blob = format!("{tree}:{file}");
    let Some((status, output)) = git(&["config", "--blob", &blob, "--list", "-z"])
        .q()
        .bytes_and_status()
    else {
        return unreadable(format!("{file} can't be read"));
    };
    if !status.success() {
        let error = git(&["config", "--blob", &blob, "--list"]).err_text();
        let error = error.lines().next().unwrap_or("");
        let error = error.strip_prefix("error: ").unwrap_or(error);
        let error = error.replace(&format!("in blob {blob}"), &format!("in blob {rev}:{file}"));
        return unreadable(
            Status::new(format!("{file} can't be read ({error})")).hint("fix it and commit it"),
        );
    }
    let mut urls: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut defaults: Vec<String> = Vec::new();
    let mut id = String::new();
    let mut default = String::new();
    let mut bad_commit = None;
    for record in nul_fields(&output) {
        // <key>, a newline, and the value -- or only <key>, for a key
        // without "= <value>", which git config --get reads as empty.
        let (key, value) = record.split_once('\n').unwrap_or((&record, ""));
        if !known_state_key(key) && key != "splice.default-branch" {
            warnings.push(format!("{file}: unknown key {key}"));
        }
        if let Some(name) = key
            .strip_prefix("upstream.")
            .and_then(|rest| rest.strip_suffix(".url"))
        {
            if !valid_upstream_name(name) {
                return unreadable(
                    Status::new(format!(
                        "{file}: '{name}' isn't supported as an upstream's name"
                    ))
                    .hint("use letters, digits, '.', '_' and '-'"),
                );
            }
            if seen.iter().any(|s| s == name) {
                return unreadable(
                    Status::new(format!("{file} names upstream '{name}' twice")).hint("keep one"),
                );
            }
            seen.push(name.to_string());
            // An empty URL names no upstream.
            if !value.is_empty() {
                urls.push(value.to_string());
                names.push(name.to_string());
            }
        } else if key == "splice.id" {
            id = value.to_string();
        } else if key == "splice.commit" && !value.is_empty() && !is_commit_id(value) {
            bad_commit = Some(value.to_string());
        } else if key == "splice.default-upstream" {
            default = value.to_string();
        } else if key == "splice.default-branch" {
            return unreadable(
                Status::new(format!(
                    "{file} has default-branch in [splice], from an earlier version"
                ))
                .hint("it belongs to an upstream now: upstream.<name>.default-branch"),
            );
        } else if key.starts_with("upstream.")
            && (key.ends_with(".default-branch") || key.ends_with(".default-pin"))
        {
            defaults.push(key[..key.rfind('.').unwrap_or(key.len())].to_string());
        }
    }
    // Fetch passes the synced commit to git fetch as a refspec: any other
    // value could write a ref of the monorepo's.
    if let Some(commit) = bad_commit {
        return unreadable(
            Status::new(format!(
                "{file}: commit '{}' isn't a full commit id in lowercase hex",
                commit.escape_debug()
            ))
            .hint("set the upstream commit it synced:")
            .command(
                cmd(["git", "config", "--file", file, "splice.commit"]).fill_in("<commit id>"),
            ),
        );
    }
    defaults.sort();
    if let Some(name) = defaults.windows(2).find(|pair| pair[0] == pair[1]) {
        let name = &name[0];
        return unreadable(
            Status::new(format!(
                "{file} has both default-branch and default-pin for {name}"
            ))
            .hint("follow the branch or pin, not both:")
            .command(cmd([
                "git",
                "config",
                "--file",
                file,
                "--unset",
                &format!("{name}.default-pin"),
            ])),
        );
    }
    if urls.is_empty() {
        return unreadable(
            Status::new(format!("{file} names no upstream"))
                .hint("add one:")
                .command(
                    cmd([
                        "git",
                        "config",
                        "--file",
                        file,
                        &format!("upstream.{DEFAULT_UPSTREAM}.url"),
                    ])
                    .fill_in("<url>"),
                ),
        );
    }
    if !default.is_empty() && !names.contains(&default) {
        return unreadable(
            Status::new(format!(
                "{file}: default-upstream '{default}' isn't one of its upstreams ({})",
                join_names(&names)
            ))
            .hint("fix it:")
            .command(
                cmd(["git", "config", "--file", file, "splice.default-upstream"]).fill_in("<name>"),
            ),
        );
    }
    if id.is_empty() {
        return unreadable(format!("{file} has no id"));
    }
    if names.len() <= 1 {
        default = names[0].clone();
    }
    Ok(StateFile {
        id,
        names,
        urls,
        default,
    })
}

struct ReadSplice {
    path: String,
    state: Result<StateFile, Unreadable>,
    warnings: Vec<String>,
}

struct SpliceTree {
    rev: String,
    tree: String,
    files: Vec<String>,
}

impl SpliceTree {
    fn read(self) -> impl Iterator<Item = ReadSplice> {
        self.files
            .into_iter()
            .map(move |file| read_splice(&self.tree, &self.rev, &file))
    }
}

fn read_splice(tree: &str, rev: &str, file: &str) -> ReadSplice {
    let mut warnings = Vec::new();
    let state = if file.contains(char::REPLACEMENT_CHARACTER) {
        unreadable(
            Status::new(format!("'{file}' isn't supported as a splice path"))
                .hint("rename the folder: its name isn't valid UTF-8"),
        )
    } else {
        read_state_file(tree, rev, file, &mut warnings)
    };
    ReadSplice {
        path: file
            .strip_suffix(&format!("/{STATE_FILE}"))
            .unwrap_or(file)
            .to_string(),
        state,
        warnings,
    }
}

/// The folder's tree in commit <rev>, if there's a folder there.
pub fn folder_tree(rev: &str, path: &str) -> Option<String> {
    let object = git(&["rev-parse", "--verify", "--quiet", &format!("{rev}:{path}")])
        .q()
        .out()?;
    (git(&["cat-file", "-t", &object]).out().as_deref() == Some("tree")).then_some(object)
}

/// Value <key> of splice <path>'s state file as committed in <rev>, or nothing.
pub fn splice_config(path: &str, key: &str, rev: &str) -> String {
    git(&[
        "config",
        "--blob",
        &format!("{rev}:{path}/{STATE_FILE}"),
        "--get",
        &format!("splice.{key}"),
    ])
    .q()
    .out()
    .unwrap_or_default()
}

/// Value <key> of upstream <name> in splice <path>'s committed state file.
pub fn upstream_config(path: &str, name: &str, key: &str) -> String {
    upstream_config_in("HEAD", path, name, key)
}

/// Value <key> of upstream <name> in splice <path>'s state file in <rev>.
pub fn upstream_config_in(rev: &str, path: &str, name: &str, key: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    git(&[
        "config",
        "--blob",
        &format!("{rev}:{path}/{STATE_FILE}"),
        "--get",
        &format!("upstream.{name}.{key}"),
    ])
    .q()
    .out()
    .unwrap_or_default()
}

/// The nearest splice above splice <path> in commit <rev>: the closest folder
/// above it with a state file.
pub fn splice_above_in(rev: &str, path: &str) -> Option<String> {
    let mut dir = path;
    while let Some((above, _)) = dir.rsplit_once('/') {
        dir = above;
        if git(&["cat-file", "-e", &format!("{rev}:{dir}/{STATE_FILE}")])
            .q()
            .ok()
        {
            return Some(dir.to_string());
        }
    }
    None
}

pub fn commit_here(commit: &str) -> bool {
    git(&["cat-file", "-e", &format!("{commit}^{{commit}}")])
        .q()
        .ok()
}

pub fn is_ancestor(ancestor: &str, descendant: &str) -> bool {
    git(&["merge-base", "--is-ancestor", ancestor, descendant]).ok()
}

/// Some entry in the reflog of <reference> here contains <commit>.
pub fn reflog_had(reference: &str, commit: &str) -> bool {
    let entries = git(&["rev-list", "--walk-reflogs", reference])
        .q()
        .out()
        .unwrap_or_default();
    if entries.is_empty() {
        return false;
    }
    // One walk instead of a merge-base per entry: <commit> is left over
    // only if no entry reaches it.
    let excluded: String = entries.lines().map(|entry| format!("^{entry}\n")).collect();
    git(&["rev-list", "-1", "--stdin", commit, "--"])
        .input(excluded)
        .q()
        .out()
        .is_some_and(|left| left.is_empty())
}

pub fn commit_of(rev: &str) -> Option<String> {
    git(&[
        "rev-parse",
        "--verify",
        "--quiet",
        &format!("{rev}^{{commit}}"),
    ])
    .out()
}

pub fn tree_of(rev: &str) -> Option<String> {
    git(&["rev-parse", &format!("{rev}^{{tree}}")]).out()
}

pub fn ref_exists(reference: &str) -> bool {
    git(&["show-ref", "--verify", "--quiet", reference]).ok()
}

/// Succeeds if <path> would be valid in a ref name. Splice paths were part of
/// their refs' names before refs were keyed by URL, and are still limited to
/// these until every command is tested with the others.
pub fn usable_splice_path(path: &str) -> bool {
    git(&["check-ref-format", &format!("refs/splices/{path}/branch")]).ok()
}

pub fn require_usable_splice_path(path: &str, fix: &str) -> Res<()> {
    if usable_splice_path(path) {
        return Ok(());
    }
    die(
        Status::new(format!("'{path}' isn't supported as a splice path yet"))
            .hint(format!("{fix} (e.g. no spaces)")),
    )
}

enum StateKey {
    Value(&'static str),
    Section(&'static str, &'static [StateKey]),
    Subsection(&'static str, &'static [StateKey]),
}

const STATE_SCHEMA: &[StateKey] = &[
    StateKey::Section(
        "splice",
        &[
            StateKey::Value("id"),
            StateKey::Value("commit"),
            StateKey::Value("default-upstream"),
        ],
    ),
    StateKey::Section(
        "upstream",
        &[StateKey::Subsection(
            "<name>",
            &[
                StateKey::Value("url"),
                StateKey::Value("default-branch"),
                StateKey::Value("default-pin"),
            ],
        )],
    ),
];

impl StateKey {
    fn accepts(&self, key: &str) -> bool {
        match self {
            Self::Value(name) => key == *name,
            Self::Section(name, children) => key.split_once('.').is_some_and(|(section, rest)| {
                section == *name && children.iter().any(|child| child.accepts(rest))
            }),
            Self::Subsection(_, children) => key.rsplit_once('.').is_some_and(|(name, rest)| {
                !name.is_empty() && children.iter().any(|child| child.accepts(rest))
            }),
        }
    }

    fn list_keys(&self, prefix: &str, keys: &mut Vec<String>) {
        match self {
            Self::Value(name) => keys.push(format!("{prefix}{name}")),
            Self::Section(name, children) | Self::Subsection(name, children) => {
                let prefix = format!("{prefix}{name}.");
                for child in *children {
                    child.list_keys(&prefix, keys);
                }
            }
        }
    }
}

fn known_state_key(key: &str) -> bool {
    STATE_SCHEMA.iter().any(|entry| entry.accepts(key))
}

fn state_keys() -> String {
    let mut keys = Vec::new();
    for entry in STATE_SCHEMA {
        entry.list_keys("", &mut keys);
    }
    keys.join(", ")
}

fn valid_upstream_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

pub fn valid_upstream_key(key: &str) -> bool {
    let edge = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    !key.is_empty()
        && key.len() <= 64
        && key.chars().next().is_some_and(edge)
        && key.chars().last().is_some_and(edge)
        && key.chars().all(|c| edge(c) || "._-".contains(c))
        && git(&[
            "check-ref-format",
            &format!("refs/splices/{key}/heads/main"),
        ])
        .ok()
}

/// <name> as a valid key, or nothing if nothing usable is left: lower case,
/// with anything a key can't hold replaced by "-", and its end kept if it's
/// too long.
fn upstream_key_candidate(name: &str) -> String {
    let mut name: String = name
        .bytes()
        .map(|b| {
            let c = (b as char).to_ascii_lowercase();
            if c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    while name.contains("--") {
        name = name.replace("--", "-");
    }
    while name.contains("..") {
        name = name.replace("..", ".");
    }
    if name.len() > 60 {
        name = name[name.len() - 60..].to_string();
    }
    let name = name.trim_matches(|c| "._-".contains(c)).to_string();
    let name = match name.strip_suffix(".lock") {
        Some(stem) => format!("{stem}-lock"),
        None => name,
    };
    if valid_upstream_key(&name) {
        name
    } else {
        String::new()
    }
}

/// The keys upstream <url> could get, most readable first: its last path
/// component without .git, then with more of the path in front, up to the
/// host. Falls back to "upstream" if no part of the URL is usable.
fn upstream_key_candidates(url: &str) -> Vec<String> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let mut candidates: Vec<String> = Vec::new();
    let mut name = String::new();
    for part in rest.split(['/', ':']).rev() {
        let part = part.rsplit('@').next().unwrap_or(part);
        if part.is_empty() {
            continue;
        }
        name = if name.is_empty() {
            part.to_string()
        } else {
            format!("{part}-{name}")
        };
        let candidate = upstream_key_candidate(&name);
        if !candidate.is_empty() && !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }
    if candidates.is_empty() {
        candidates.push("upstream".to_string());
    }
    candidates
}

pub fn is_commit_id(name: &str) -> bool {
    (name.len() == 40 || name.len() == 64)
        && name
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// Prints splice paths one per line, in tree order: top-down, each after every
/// splice above it, or bottom-up, each before them. Trees, and subtrees under
/// the same splice, keep the order given, each at the place of its first path.
pub fn splices_in_order(bottom_up: bool, paths: &[String]) -> Vec<String> {
    let given: HashSet<&str> = paths.iter().map(String::as_str).collect();
    let mut parent_of: HashMap<String, String> = HashMap::new();
    let mut children: HashMap<String, Vec<String>> = HashMap::new();
    let mut roots: Vec<String> = Vec::new();
    for path in paths {
        let mut node = path.clone();
        while !parent_of.contains_key(&node) {
            let mut parent = String::new();
            let mut dir = node.as_str();
            while let Some((above, _)) = dir.rsplit_once('/') {
                dir = above;
                if given.contains(dir) {
                    parent = dir.to_string();
                    break;
                }
            }
            parent_of.insert(node.clone(), parent.clone());
            if parent.is_empty() {
                roots.push(node);
                break;
            }
            children.entry(parent.clone()).or_default().push(node);
            node = parent;
        }
    }
    fn walk(
        nodes: &[String],
        children: &HashMap<String, Vec<String>>,
        bottom_up: bool,
        out: &mut Vec<String>,
    ) {
        for node in nodes {
            if !bottom_up {
                out.push(node.clone());
            }
            if let Some(below) = children.get(node) {
                walk(below, children, bottom_up, out);
            }
            if bottom_up {
                out.push(node.clone());
            }
        }
    }
    let mut out = Vec::new();
    walk(&roots, &children, bottom_up, &mut out);
    out
}

pub fn first_above(below: &str, paths: &[String]) -> Option<String> {
    paths
        .iter()
        .find(|path| below.starts_with(&format!("{path}/")))
        .cloned()
}

pub fn first_below(above: &str, paths: &[String]) -> Option<String> {
    paths
        .iter()
        .find(|path| path.starts_with(&format!("{above}/")))
        .cloned()
}

/// A cherry-pick, merge or rebase waits to be concluded.
pub fn splice_in_progress() -> bool {
    git(&["rev-parse", "--quiet", "--verify", "CHERRY_PICK_HEAD"])
        .q()
        .ok()
        || git(&["rev-parse", "--quiet", "--verify", "MERGE_HEAD"])
            .q()
            .ok()
        || rebase_in_progress()
}

pub fn rebase_in_progress() -> bool {
    ["rebase-merge", "rebase-apply"].iter().any(|dir| {
        git(&["rev-parse", "--git-path", dir])
            .out()
            .is_some_and(|path| std::path::Path::new(&path).is_dir())
    })
}

/// What keeps --rebase from rewriting the commits since <base>.
pub enum RebaseBlocker {
    /// A merge commit, whose own changes a rebase would drop.
    Merge,
    /// A remote-tracking branch that has commits since <base>.
    Published(String),
}

/// For --rebase: what keeps the commits <base>..HEAD from being rewritten,
/// if anything.
pub fn rebase_blocker(base: &str) -> Option<RebaseBlocker> {
    let since = format!("{base}..HEAD");
    let merges = git(&["rev-list", "--min-parents=2", "--count", &since])
        .out()
        .unwrap_or_default();
    if merges != "0" {
        return Some(RebaseBlocker::Merge);
    }
    // Without merges, a remote-tracking branch that has any of the commits
    // has the oldest one.
    let commits = git(&["rev-list", &since]).out().unwrap_or_default();
    let oldest = commits.lines().last().unwrap_or("");
    let published = git(&[
        "for-each-ref",
        "--count=1",
        "--contains",
        oldest,
        "--format=%(refname:short)",
        "refs/remotes/",
    ])
    .out()
    .unwrap_or_default();
    (!published.is_empty()).then_some(RebaseBlocker::Published(published))
}

/// How a rebase of the commits since <base> onto <onto> ended.
pub enum Rebased {
    Done,
    /// It stopped at a conflict, and waits to be concluded.
    Conflict,
    /// It didn't start: Git said why.
    NotStarted,
}

/// Rebases the commits since <base> onto <onto>, those of <branch> if given,
/// else HEAD's.
pub fn rebase_onto(onto: &str, base: &str, branch: Option<&str>) -> Rebased {
    let mut args = vec![
        "-c",
        "advice.mergeConflict=false",
        "rebase",
        "-q",
        "--no-update-refs",
        "--no-autostash",
        "--onto",
        onto,
        base,
    ];
    args.extend(branch);
    if git(&args).run() == 0 {
        Rebased::Done
    } else if rebase_in_progress() {
        Rebased::Conflict
    } else {
        Rebased::NotStarted
    }
}

pub fn require_no_splice_in_progress() -> Res<()> {
    if splice_in_progress() {
        return die(
            Status::new("a cherry-pick, merge or rebase is in progress").hint("conclude it first")
        );
    }
    Ok(())
}

/// How to fix a .splice that an upstream commit brings in.
pub const FIX_UPSTREAM: &str = "fix it in the upstream";

/// A new splice would need the monorepo's default branch to map it to
/// upstream's, but it can't be determined.
#[derive(Debug, PartialEq)]
pub struct MonorepoDefaultUnknown;

/// The default-branch a new splice records for an upstream whose default
/// branch is <upstream_default> (empty: none): that one where it's named
/// differently from <container_default>, the default branch of what the
/// splice lives in, else none. Without <monorepo_default>, the splice couldn't
/// map it to upstream's: it would look for <current_branch> upstream from the
/// start, so that is refused unless the two are the same.
pub fn default_branch_to_record(
    upstream_default: &str,
    container_default: &str,
    monorepo_default: &str,
    current_branch: &str,
) -> Result<Option<String>, MonorepoDefaultUnknown> {
    if upstream_default.is_empty() {
        return Ok(None);
    }
    if monorepo_default.is_empty() && upstream_default != current_branch {
        return Err(MonorepoDefaultUnknown);
    }
    Ok(
        (!container_default.is_empty() && upstream_default != container_default)
            .then(|| upstream_default.to_string()),
    )
}

/// The current local branch; ends the command on detached HEAD, since every
/// splice syncs with the upstream branch named like the current one.
pub fn current_branch() -> Res<String> {
    match git(&["symbolic-ref", "--quiet", "--short", "HEAD"]).out() {
        Some(branch) => Ok(branch),
        None => die(Status::new("not on a branch (detached HEAD)")
            .hint("every git splice command needs a named branch")),
    }
}

impl<'context> Repo<'context> {
    pub fn new(context: &'context mut ExecutionContext, args: Args) -> Self {
        context.start_command();
        Self {
            context,
            args,
            all_paths: Default::default(),
            unreadable: Default::default(),
            upstream_lists: Default::default(),
            upstream_urls: Default::default(),
            default_upstreams: Default::default(),
            upstream_names: Default::default(),
            urls: Default::default(),
            keys: Default::default(),
            selected: Default::default(),
            monorepo_branch: Default::default(),
            tracked: Default::default(),
            tracked_for: Default::default(),
            key_of_url: Default::default(),
            url_of_key: Default::default(),
            keys_loaded: Default::default(),
            monorepo_default: Default::default(),
            empty_tree: Default::default(),
            uncommitted: Default::default(),
            splice_ids: Default::default(),
            remade: Default::default(),
            rebuild_without_synced: Default::default(),
            from_above: Default::default(),
            joins_rewritten: Default::default(),
            merge_bump: Default::default(),
            merge_rebase: Default::default(),
            merge_no_fork_point: Default::default(),
            message_template: Default::default(),
            warned_keys: Default::default(),
            state_rev: "HEAD".to_string(),
        }
    }

    /// Runs <step> with the splices' upstreams read from the state files in
    /// commit or tree <rev>, then restores what was known before.
    pub fn with_state_rev<T>(&mut self, rev: &str, step: impl FnOnce(&mut Self) -> T) -> T {
        let saved = self.swap_upstream_state(UpstreamState::default());
        let saved_rev = std::mem::replace(&mut self.state_rev, rev.to_string());
        let result = step(self);
        self.state_rev = saved_rev;
        self.swap_upstream_state(saved);
        result
    }

    fn swap_upstream_state(&mut self, state: UpstreamState) -> UpstreamState {
        UpstreamState {
            upstream_lists: std::mem::replace(&mut self.upstream_lists, state.upstream_lists),
            upstream_urls: std::mem::replace(&mut self.upstream_urls, state.upstream_urls),
            default_upstreams: std::mem::replace(
                &mut self.default_upstreams,
                state.default_upstreams,
            ),
            upstream_names: std::mem::replace(&mut self.upstream_names, state.upstream_names),
            urls: std::mem::replace(&mut self.urls, state.urls),
            keys: std::mem::replace(&mut self.keys, state.keys),
        }
    }

    /// Value <key> of upstream <name> in splice <path>'s state file, as read
    /// from the state revision.
    pub fn upstream_setting(&self, path: &str, name: &str, key: &str) -> String {
        upstream_config_in(&self.state_rev, path, name, key)
    }

    /// Where every command starts: at the repository root, with HEAD a commit,
    /// and the splices discovered.
    pub fn open(&mut self) -> Res<()> {
        let Some(toplevel) = git(&["rev-parse", "--show-toplevel"]).q().bytes() else {
            return die("not inside a git repository");
        };
        let toplevel = match path_from_output(toplevel) {
            Ok(toplevel) => toplevel,
            Err(lossy) => {
                return die(Status::new(format!(
                    "'{lossy}' isn't supported as the repository's path"
                ))
                .hint("rename the folder: its name isn't valid UTF-8"))
            }
        };
        if std::env::set_current_dir(&toplevel).is_err() {
            return die(format!("failed to cd to repo root: {}", toplevel.display()));
        }
        if !git(&["rev-parse", "--quiet", "--verify", "HEAD^{commit}"]).ok() {
            let branch = current_branch()?;
            return die(Status::new(format!("branch '{branch}' has no commits yet"))
                .hint("create one and re-run:")
                .command(cmd([
                    "git",
                    "commit",
                    "--allow-empty",
                    "-m",
                    "initial commit",
                ])));
        }
        self.discover_splices()
    }

    pub fn empty_tree(&self) -> String {
        self.empty_tree
            .get_or_init(|| {
                git(&["hash-object", "-t", "tree", "--stdin"])
                    .input("")
                    .out()
                    .unwrap_or_default()
            })
            .clone()
    }

    /// Every state file in commit <commit>, at any depth.
    pub fn state_files(&self, commit: &str) -> Vec<String> {
        self.state_files_since(&self.empty_tree(), commit)
            .unwrap_or_default()
    }

    /// The state files <commit> adds or changes since <base>, if Git can
    /// compare the two, e.g. not when the history lacks <base>.
    fn state_files_since(&self, base: &str, commit: &str) -> Option<Vec<String>> {
        let spec = format!(":(top,glob)**/{STATE_FILE}");
        let output = git(&[
            "diff-tree",
            "-r",
            "--name-only",
            "--diff-filter=d",
            "-z",
            base,
            commit,
            "--",
            &spec,
        ])
        .q()
        .bytes()?;
        Some(nul_fields(&output))
    }

    /// The folders of the splices inside tree <tree>, at any depth: the
    /// folders in it with a state file.
    pub fn nested_splices(&self, tree: &str) -> Vec<String> {
        let suffix = format!("/{STATE_FILE}");
        self.state_files(tree)
            .iter()
            .filter_map(|file| file.strip_suffix(&suffix).map(str::to_string))
            .collect()
    }

    fn read_splices(&self, rev: &str) -> Res<SpliceTree> {
        let Some(tree) = tree_of(rev) else {
            return die(format!("can't read the tree of {rev}"));
        };
        Ok(SpliceTree {
            rev: rev.to_string(),
            files: self.state_files(&tree),
            tree,
        })
    }

    /// Refuses <target> if a state file it adds or changes since <base>, or
    /// any without a <base>, can't be read: committing it would stop every
    /// later command in discovery. Stops the command if Git can't compare
    /// <target> with <base>: no file would be checked.
    pub fn refuse_unreadable_state_files(
        &self,
        path: &str,
        base: Option<&str>,
        target: &str,
        verb: &str,
        hint: &str,
    ) -> Res<()> {
        let Some(tree) = tree_of(target) else {
            return die(format!("can't read the tree of {target}"));
        };
        let files = match base {
            Some(base) => match self.state_files_since(base, &tree) {
                Some(files) => files,
                None => {
                    return die(Status::new(format!("{path}: can't list the {STATE_FILE} files {} changes since {}, e.g. as the history lacks it", short(target), short(base))).hint(format!("a {verb} could commit a {STATE_FILE} no command can read; fetch the missing history, e.g.:")).command(cmd(["git", "fetch", "--unshallow"])));
                }
            },
            None => self.state_files(&tree),
        };
        let splices = SpliceTree {
            rev: short(target).to_string(),
            tree,
            files,
        };
        for splice in splices.read() {
            if let Err(why) = splice.state {
                return fail(
                    Status::new(format!("{path}: in {}, {}", short(target), why.fact())).hint(
                        format!("a {verb} would commit a {STATE_FILE} no command can read; {hint}"),
                    ),
                );
            }
        }
        Ok(())
    }

    /// A folder with a committed .splice is a splice, also below another
    /// splice. Committed, not staged: every command reads a splice's state
    /// from HEAD.
    pub fn discover_splices(&mut self) -> Res<()> {
        self.all_paths.clear();
        let splices = self.read_splices("HEAD")?;
        for file in &splices.files {
            if file.contains(char::REPLACEMENT_CHARACTER) {
                return die(
                    Status::new(format!("'{file}' isn't supported as a splice path"))
                        .hint("rename the folder: its name isn't valid UTF-8"),
                );
            }
            if file == STATE_FILE {
                return die(Status::new(format!(
                    "a {STATE_FILE} at the repository root isn't supported"
                ))
                .hint("a splice must be a folder"));
            }
            let path = file.strip_suffix(&format!("/{STATE_FILE}")).unwrap_or(file);
            require_usable_splice_path(path, "rename the folder")?;
            self.all_paths.push(path.to_string());
        }
        self.unreadable.clear();
        self.splice_ids.clear();
        for splice in splices.read() {
            self.warn_unknown_keys(&splice.warnings);
            match splice.state {
                Ok(state) => {
                    self.splice_ids
                        .insert(splice.path.clone(), state.id.clone());
                    self.use_state_file(&splice.path, state)?
                }
                Err(why) => {
                    self.unreadable.push((splice.path, why));
                }
            }
        }
        Ok(())
    }

    pub fn is_splice_path(&self, path: &str) -> bool {
        self.all_paths.iter().any(|p| p == path)
    }

    pub fn require_splice(&self, path: &str) -> Res<()> {
        if !self.is_splice_path(path) {
            return die(format!("not a splice: {path}"));
        }
        self.refuse_unreadable_tree(path)
    }

    /// The splice whose .splice can't be read in the tree of <path>, and
    /// why: the outermost splice around <path> and every splice inside it.
    /// <path> itself if its own can't be read, else the first in discovery
    /// order. <path> may be a folder about to become a splice. Commands
    /// read the splices around and inside the ones they act on.
    pub fn unreadable_in_tree(&self, path: &str) -> Option<(&str, &Unreadable)> {
        let top = |path: &str| {
            self.all_paths
                .iter()
                .filter(|above| path.starts_with(&format!("{above}/")))
                .min_by_key(|above| above.len())
                .map_or(path.to_string(), String::clone)
        };
        let in_tree =
            |other: &str| top(other) == top(path) || other.starts_with(&format!("{path}/"));
        let found = self.unreadable.iter().find(|(other, _)| other == path);
        found
            .or_else(|| self.unreadable.iter().find(|(other, _)| in_tree(other)))
            .map(|(other, why)| (other.as_str(), why))
    }

    /// Ends the command if <path> is, or would be, in the tree of a .splice
    /// that can't be read, naming that file's problem first.
    pub fn refuse_unreadable_tree(&self, path: &str) -> Res<()> {
        match self.unreadable_in_tree(path) {
            None => Ok(()),
            Some((unreadable, why)) if unreadable == path => die(why.clone()),
            Some((unreadable, why)) => {
                log_err(why.clone());
                die(format!("{path}: {}", in_tree_of(unreadable)))
            }
        }
    }

    /// Resolves which splices a command acts on, into `selected`.
    pub fn select_paths(&mut self, kind: Kind, command: &str) -> Res<()> {
        self.selected.clear();
        if self.args.all && !self.args.paths.is_empty() {
            return die("give either paths or --all, not both");
        }
        if self.args.paths.is_empty() {
            if kind == Kind::Explicit && !self.args.all {
                let splices = match self.all_paths.len() {
                    0 => "none".to_string(),
                    n if n <= SPLICES_NAMED => self.all_paths.join(" "),
                    n => format!(
                        "{} and {} more",
                        self.all_paths[..SPLICES_NAMED].join(" "),
                        n - SPLICES_NAMED
                    ),
                };
                let mut message = Status::new("which splice?").hint(format!(
                    "name one or more paths, or pass --all (splices: {splices})"
                ));
                if self.all_paths.len() > SPLICES_NAMED {
                    message = message
                        .hint("to list them all:")
                        .command(cmd(["git", "splice", "status"]));
                }
                return die(message);
            }
            if self.all_paths.is_empty() {
                return die(Status::new("no splices found").hint(format!("nothing to {command}")));
            }
            for path in self.all_paths.clone() {
                let Some((unreadable, why)) = self.unreadable_in_tree(&path) else {
                    self.selected.push(path);
                    continue;
                };
                // status shows them as rows of their own; the unreadable
                // one says why as it comes up itself.
                if command != "status" {
                    if unreadable == path {
                        log_err(why.clone());
                    } else {
                        log_err(format!("{path}: {}", in_tree_of(unreadable)));
                    }
                }
                self.context.leave_out(&path);
            }
            return Ok(());
        }
        for path in self.args.paths.clone() {
            let path = normalize_path(&path);
            self.require_splice(&path)?;
            if !self.selected.contains(&path) {
                self.selected.push(path);
            }
        }
        // A pull or merge of a splice decides which splices are inside it,
        // so a name inside it means the tree from before, which may be gone.
        if matches!(command, "pull" | "merge") {
            for path in &self.selected {
                if let Some(above) = first_above(path, &self.selected) {
                    return die(Status::new(format!(
                        "{path} is inside {above}, whose {command} decides what's there"
                    ))
                    .hint(format!(
                        "{command} {above} with --recursive, or {path} in a command of its own"
                    )));
                }
            }
        }
        if self.args.has_flag("--recursive") {
            for path in self.all_paths.clone() {
                if !self.selected.contains(&path) && first_above(&path, &self.selected).is_some() {
                    self.selected.push(path);
                }
            }
        }
        Ok(())
    }

    /// The splices below <path> in HEAD that weren't splices when the command
    /// started, e.g. one a pull of <path> added: known from now on.
    pub fn discover_below(&mut self, path: &str) -> Res<Vec<String>> {
        let prefix = format!("{path}/");
        let mut found = Vec::new();
        for file in self.state_files("HEAD") {
            let Some(below) = file.strip_suffix(&format!("/{STATE_FILE}")) else {
                continue;
            };
            if below.starts_with(&prefix) && !self.all_paths.iter().any(|known| known == below) {
                require_usable_splice_path(below, "rename the folder")?;
                self.all_paths.push(below.to_string());
                found.push(below.to_string());
            }
        }
        Ok(found)
    }

    /// Selects the splices, makes each use the upstream --upstream names, or
    /// its default one, and sets the monorepo's branch. Ends the command
    /// before any splice is touched unless each has something to sync with.
    pub fn select_splices(&mut self, kind: Kind, command: &str) -> Res<()> {
        self.select_paths(kind, command)?;
        let upstream = self.args.upstream.clone();
        let selected = self.selected.clone();
        self.use_upstreams(&upstream, &selected)?;
        if self.monorepo_branch.is_empty() {
            self.monorepo_branch = current_branch()?;
        }
        let branch = self.monorepo_branch.clone();
        self.load_tracked_branches(&branch);
        for path in &selected {
            self.resolve_upstream_target(path, &branch)?;
        }
        Ok(())
    }

    /// Reads the upstreams of splice <path> from its committed state file, and
    /// uses its default one, or ends the command explaining what's wrong with
    /// the file.
    pub fn load_splice_upstream(&mut self, path: &str) -> Res<()> {
        self.load_read_splice(read_splice(
            &self.state_rev,
            &self.state_rev,
            &format!("{path}/{STATE_FILE}"),
        ))
    }

    fn load_read_splice(&mut self, splice: ReadSplice) -> Res<()> {
        self.warn_unknown_keys(&splice.warnings);
        match splice.state {
            Ok(state) => self.use_state_file(&splice.path, state),
            Err(why) => die(why),
        }
    }

    fn warn_unknown_keys(&mut self, warnings: &[String]) {
        for warning in warnings {
            if self.warned_keys.insert(warning.clone()) {
                log_warn(
                    Status::new(warning.as_str()).hint(format!("the keys are {}", state_keys())),
                );
            }
        }
    }

    /// Makes commands use the upstreams of splice <path> as read from its
    /// state file, and its default one.
    fn use_state_file(&mut self, path: &str, state: StateFile) -> Res<()> {
        let StateFile {
            names,
            urls,
            default,
            ..
        } = state;
        for (name, url) in names.iter().zip(&urls) {
            self.upstream_urls
                .insert((path.to_string(), name.clone()), url.clone());
        }
        self.upstream_lists.insert(path.to_string(), names);
        self.default_upstreams
            .insert(path.to_string(), default.clone());
        if default.is_empty() {
            self.upstream_names.insert(path.to_string(), String::new());
            self.urls.insert(path.to_string(), String::new());
            self.keys.insert(path.to_string(), String::new());
            Ok(())
        } else {
            self.use_upstream(path, &default)
        }
    }

    /// Makes commands use upstream <name> of splice <path>.
    pub fn use_upstream(&mut self, path: &str, name: &str) -> Res<()> {
        let url = self.url_of(path, name);
        self.upstream_names
            .insert(path.to_string(), name.to_string());
        self.urls.insert(path.to_string(), url.clone());
        let key = self.upstream_key(&url)?;
        self.keys.insert(path.to_string(), key);
        Ok(())
    }

    pub fn url_of(&self, path: &str, name: &str) -> String {
        self.upstream_urls
            .get(&(path.to_string(), name.to_string()))
            .cloned()
            .unwrap_or_default()
    }

    pub fn name_of(&self, path: &str) -> String {
        self.upstream_names.get(path).cloned().unwrap_or_default()
    }

    pub fn key_of(&self, path: &str) -> String {
        self.keys.get(path).cloned().unwrap_or_default()
    }

    pub fn url_in_use(&self, path: &str) -> String {
        self.urls.get(path).cloned().unwrap_or_default()
    }

    fn has_several_upstreams(&self, path: &str) -> bool {
        self.upstream_lists.get(path).is_some_and(|l| l.len() > 1)
    }

    pub fn several_upstreams(&self, path: &str) -> bool {
        self.has_several_upstreams(path)
    }

    /// Upstream branch <branch> of splice <path> as messages name it: <branch>,
    /// or <name>/<branch> of the upstream in use if the splice has several.
    pub fn upstream_branch_label(&self, path: &str, branch: &str) -> String {
        if self.has_several_upstreams(path) {
            format!("{}/{branch}", self.name_of(path))
        } else {
            branch.to_string()
        }
    }

    /// --branch names splice <path>'s upstream branch: the command selected
    /// it, not only a splice above it.
    pub fn branch_arg_applies(&self, path: &str) -> bool {
        !self.args.branch.is_empty() && self.selected.iter().any(|p| p == path)
    }

    /// Reads the upstream branches tracked on monorepo branch <branch>, by
    /// upstream key; the last entry for a key wins.
    pub fn load_tracked_branches(&mut self, branch: &str) {
        self.tracked.clear();
        self.tracked_for = Some(branch.to_string());
        let entries = git(&[
            "config",
            "--local",
            "--get-all",
            &format!("branch.{branch}.splice"),
        ])
        .q()
        .out()
        .unwrap_or_default();
        for entry in entries.lines() {
            if let Some((key, name)) = entry.split_once(':') {
                if !key.is_empty() && !name.is_empty() {
                    self.tracked.insert(key.to_string(), name.to_string());
                }
            }
        }
    }

    /// The upstream branch tracked for splice <path>'s upstream in use, while
    /// the monorepo is on <branch>; nothing if none is.
    pub fn tracked_branch(&mut self, path: &str, branch: &str) -> String {
        let key = self.key_of(path);
        if key.is_empty() {
            return String::new();
        }
        if self.tracked_for.as_deref() != Some(branch) {
            self.load_tracked_branches(branch);
        }
        self.tracked.get(&key).cloned().unwrap_or_default()
    }

    /// The upstream branch named for splice <path> beyond the rule of the same
    /// name: --branch's, else the tracked one.
    pub fn named_branch(&mut self, path: &str, branch: &str) -> Option<String> {
        if self.branch_arg_applies(path) {
            return Some(self.args.branch.clone());
        }
        let name = self.tracked_branch(path, branch);
        (!name.is_empty()).then_some(name)
    }

    /// Splice <path>'s upstream key, or a failure explaining that a fetch
    /// records one, for what <action> needs it.
    fn key_to_track(&self, path: &str, action: &str) -> Res<String> {
        let key = self.key_of(path);
        if key.is_empty() {
            return fail(
                Status::new(format!(
                    "{path}: its upstream has no key yet, which {action} needs"
                ))
                .hint("to record one:")
                .command(cmd(["git", "splice", "fetch"]).operands([path])),
            );
        }
        Ok(key)
    }

    /// Tracks upstream branch <name> for splice <path>'s upstream, by its key,
    /// while the monorepo is on <branch>.
    pub fn track_branch(&mut self, path: &str, branch: &str, name: &str) -> Res<()> {
        let key = self.key_to_track(path, &format!("tracking '{name}'"))?;
        let setting = format!("branch.{branch}.splice");
        let pattern = format!("^{}:", key.replace('.', "\\."));
        git(&["config", "--local", "--unset-all", &setting, &pattern])
            .q()
            .ok();
        if !git(&[
            "config",
            "--local",
            "--add",
            &setting,
            &format!("{key}:{name}"),
        ])
        .ok()
        {
            return fail(format!("{path}: couldn't track '{name}' in {setting}"));
        }
        self.tracked_for = None;
        log_ok(format!(
            "{path}: '{branch}' tracks '{}' from now on",
            self.upstream_branch_label(path, name)
        ));
        Ok(())
    }

    /// Stops tracking a branch for splice <path>'s upstream while the monorepo
    /// is on <branch>.
    pub fn untrack_branch(&mut self, path: &str, branch: &str) -> Res<()> {
        let name = self.tracked_branch(path, branch);
        if name.is_empty() {
            log_ok(format!(
                "{path}: '{branch}' tracks no branch of its upstream"
            ));
            return Ok(());
        }
        let key = self.key_to_track(path, "--no-track")?;
        let setting = format!("branch.{branch}.splice");
        let pattern = format!("^{}:", key.replace('.', "\\."));
        if !git(&["config", "--local", "--unset-all", &setting, &pattern]).ok() {
            return fail(format!("{path}: couldn't remove '{name}' from {setting}"));
        }
        self.tracked_for = None;
        log_ok(format!(
            "{path}: '{branch}' no longer tracks '{}'",
            self.upstream_branch_label(path, &name)
        ));
        Ok(())
    }

    /// "--upstream <name> " if splice <path> uses another upstream than its
    /// default, for the commands that messages suggest.
    pub fn upstream_option(&self, path: &str) -> String {
        let name = self.name_of(path);
        if self
            .default_upstreams
            .get(path)
            .cloned()
            .unwrap_or_default()
            == name
        {
            String::new()
        } else {
            format!("--upstream {name} ")
        }
    }

    /// The same as words, unquoted, for a command a hint suggests.
    pub fn upstream_words(&self, path: &str) -> Vec<String> {
        self.upstream_option(path)
            .split_whitespace()
            .map(str::to_string)
            .collect()
    }

    /// The options that select splice <path>'s upstream and branch in this
    /// command, for the commands that hints suggest, unquoted.
    pub fn selection_words(&self, path: &str) -> Vec<String> {
        let mut words = self.upstream_words(path);
        if self.branch_arg_applies(path) {
            words.extend(["--branch".to_string(), self.args.branch.clone()]);
        }
        words
    }

    /// The same, quoted for a shell, with a space after each.
    pub fn selection_options(&self, path: &str) -> String {
        self.selection_words(path)
            .iter()
            .map(|word| format!("{} ", shell_quote(word)))
            .collect()
    }

    fn require_default_upstream(&self, path: &str) -> Res<()> {
        if !self
            .default_upstreams
            .get(path)
            .cloned()
            .unwrap_or_default()
            .is_empty()
        {
            return Ok(());
        }
        let names = self.upstream_lists.get(path).cloned().unwrap_or_default();
        die(Status::new(format!(
            "{path} names upstreams {}, but no default",
            join_names(&names)
        ))
        .hint("pass --upstream <name>, or commit one:")
        .command(
            cmd([
                "git",
                "config",
                "--file",
                &format!("{path}/{STATE_FILE}"),
                "splice.default-upstream",
            ])
            .fill_in("<name>"),
        ))
    }

    pub fn require_default_upstream_of(&self, path: &str) -> Res<()> {
        self.require_default_upstream(path)
    }

    /// Makes each of splices <paths> use its upstream <name>, or its default
    /// one if <name> is empty. Ends the command before any splice is touched
    /// if one of them lacks it: falling back to another upstream would pull
    /// from, or push to, a repository nobody named.
    pub fn use_upstreams(&mut self, name: &str, paths: &[String]) -> Res<()> {
        let mut missing: Vec<String> = Vec::new();
        let mut having: Vec<String> = Vec::new();
        for path in paths {
            self.require_upstream_list(path)?;
            if name.is_empty() {
                self.require_default_upstream(path)?;
            } else if self.upstream_lists[path].iter().any(|n| n == name) {
                having.push(path.clone());
            } else {
                missing.push(path.clone());
            }
        }
        if !missing.is_empty() {
            if paths.len() == 1 {
                let names = &self.upstream_lists[&paths[0]];
                if names.len() == 1 {
                    return die(
                        Status::new(format!("{} has no upstream '{name}'", paths[0]))
                            .hint(format!("its upstream is '{}'", names[0])),
                    );
                }
                return die(
                    Status::new(format!("{} has no upstream '{name}'", paths[0]))
                        .hint(format!("its upstreams are {}", join_names(names))),
                );
            }
            if having.is_empty() {
                return die(format!(
                    "none of these splices has an upstream '{name}': {}",
                    missing.join(" ")
                ));
            }
            return die(
                Status::new(format!("no upstream '{name}' in {}", missing.join(" "))).hint(
                    format!("name only the splices that have one: {}", having.join(" ")),
                ),
            );
        }
        for path in paths {
            let chosen = if name.is_empty() {
                self.default_upstreams[path].clone()
            } else {
                name.to_string()
            };
            self.use_upstream(path, &chosen)?;
        }
        Ok(())
    }

    fn load_upstream_keys(&mut self) -> Res<()> {
        if self.keys_loaded {
            return Ok(());
        }
        let output = git(&[
            "config",
            "--local",
            "-z",
            "--get-regexp",
            r"^splice\..*\.url$",
        ])
        .q()
        .bytes()
        .unwrap_or_default();
        for record in nul_fields(&output) {
            let (key, url) = record.split_once('\n').unwrap_or((&record, ""));
            let key = key.strip_prefix("splice.").unwrap_or(key);
            let key = key.strip_suffix(".url").unwrap_or(key);
            if !valid_upstream_key(key) {
                return die(Status::new(format!(
                    "splice.{key}.url in the repository's config: '{key}' isn't a valid key"
                ))
                .hint("rename it:")
                .command(
                    cmd([
                        "git",
                        "config",
                        "--local",
                        "--rename-section",
                        &format!("splice.{key}"),
                    ])
                    .fill_in("splice.<new-key>"),
                ));
            }
            if url.is_empty() {
                return die(Status::new(format!(
                    "splice.{key}.url in the repository's config is empty"
                ))
                .hint("remove it:")
                .command(cmd([
                    "git",
                    "config",
                    "--local",
                    "--remove-section",
                    &format!("splice.{key}"),
                ])));
            }
            if self.url_of_key.contains_key(key) {
                return die(Status::new(format!(
                    "splice.{key}.url is set more than once in the repository's config"
                ))
                .hint("keep one:")
                .command(cmd(["git", "config", "--local", "--edit"])));
            }
            if let Some(other) = self.key_of_url.get(url) {
                return die(Status::new(format!(
                    "keys '{other}' and '{key}' both name {url} in the repository's config"
                ))
                .hint("remove one:")
                .command(cmd([
                    "git",
                    "config",
                    "--local",
                    "--remove-section",
                    &format!("splice.{key}"),
                ])));
            }
            self.url_of_key.insert(key.to_string(), url.to_string());
            self.key_of_url.insert(url.to_string(), key.to_string());
        }
        self.keys_loaded = true;
        Ok(())
    }

    fn reload_upstream_keys(&mut self) -> Res<()> {
        self.keys_loaded = false;
        self.key_of_url.clear();
        self.url_of_key.clear();
        self.load_upstream_keys()
    }

    /// The key of upstream <url>, or nothing if none is allocated.
    /// The URL is taken exactly as written.
    pub fn upstream_key(&mut self, url: &str) -> Res<String> {
        self.load_upstream_keys()?;
        if let Some(key) = self.key_of_url.get(url) {
            return Ok(key.clone());
        }
        // Not cached: another command may have recorded it since.
        self.reload_upstream_keys()?;
        Ok(self.key_of_url.get(url).cloned().unwrap_or_default())
    }

    pub fn url_for_key(&self, key: &str) -> Option<String> {
        self.url_of_key.get(key).cloned()
    }

    fn upstream_key_taken(&mut self, key: &str) -> Res<bool> {
        self.load_upstream_keys()?;
        if self.url_of_key.contains_key(key) {
            return Ok(true);
        }
        Ok(
            !git(&["for-each-ref", "--count=1", &format!("refs/splices/{key}")])
                .out()
                .unwrap_or_default()
                .is_empty(),
        )
    }

    /// Takes the lock on the upstream keys: a folder in the repository's common
    /// Git directory, which mkdir creates or fails on in one step.
    pub fn lock_upstream_keys(&self) -> Res<KeyLock> {
        let dir = git(&["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .bytes()
            .unwrap_or_default();
        let lock = match path_from_output(dir) {
            Ok(dir) => dir.join("splice-keys.lock"),
            Err(lossy) => {
                return die(Status::new(format!(
                    "'{lossy}' isn't supported as the repository's Git directory"
                ))
                .hint("rename the folder: its name isn't valid UTF-8"))
            }
        };
        for _ in 0..KEY_LOCK_TRIES {
            if std::fs::create_dir(&lock).is_ok() {
                return Ok(KeyLock { path: lock });
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        die(
            Status::new("another git splice is recording an upstream key")
                .hint("if none is running, remove this folder:")
                .line(shell_quote(&lock.display().to_string())),
        )
    }

    /// Upstream <url>'s key, recording one in the repository's config first if
    /// it has none: the first candidate that's free, or the last with "-2",
    /// "-3" and so on. Under the lock, so two commands recording keys at the
    /// same time can't pick the same one.
    pub fn create_upstream_key(&mut self, url: &str) -> Res<String> {
        let key = self.upstream_key(url)?;
        if !key.is_empty() {
            return Ok(key);
        }
        let _lock = self.lock_upstream_keys()?;
        self.reload_upstream_keys()?;
        if let Some(key) = self.key_of_url.get(url) {
            return Ok(key.clone());
        }
        let candidates = upstream_key_candidates(url);
        let mut key = String::new();
        for candidate in &candidates {
            if !self.upstream_key_taken(candidate)? {
                key = candidate.clone();
                break;
            }
        }
        if key.is_empty() {
            let last = &candidates[candidates.len() - 1];
            let mut n = 2;
            while self.upstream_key_taken(&format!("{last}-{n}"))? {
                n += 1;
            }
            key = format!("{last}-{n}");
        }
        if !valid_upstream_key(&key) {
            return die(Status::new(format!("couldn't make a valid key for {url}"))
                .hint("record one yourself:")
                .command(
                    cmd(["git", "config", "--local"])
                        .fill_in("splice.<key>.url")
                        .args([url]),
                ));
        }
        if !git(&["config", "--local", &format!("splice.{key}.url"), url]).ok() {
            return die(format!(
                "couldn't record the key of {url} in the repository's config"
            ));
        }
        self.url_of_key.insert(key.clone(), url.to_string());
        self.key_of_url.insert(url.to_string(), key.clone());
        Ok(key)
    }

    /// Rereads the keys under a lock taken for a rename.
    pub fn reread_upstream_keys(&mut self) -> Res<()> {
        self.reload_upstream_keys()
    }

    pub fn key_taken(&mut self, key: &str) -> Res<bool> {
        self.upstream_key_taken(key)
    }

    /// Gives splice <path>'s upstream a key, if it has none yet, and every
    /// splice with the same URL along with it.
    pub fn ensure_splice_key(&mut self, path: &str) -> Res<()> {
        self.require_splice_upstream(path)?;
        if !self.key_of(path).is_empty() {
            return Ok(());
        }
        let url = self.url_in_use(path);
        let key = self.create_upstream_key(&url)?;
        let same: Vec<String> = self
            .urls
            .iter()
            .filter(|(_, u)| **u == url)
            .map(|(p, _)| p.clone())
            .collect();
        for path in same {
            self.keys.insert(path, key.clone());
        }
        Ok(())
    }

    /// The ref prefix splice <path>'s fetched upstream branches share. An
    /// upstream without a key has no refs: its prefix isn't a valid ref name,
    /// so it matches none.
    pub fn refs_prefix(&self, path: &str) -> String {
        let key = self.key_of(path);
        format!(
            "refs/splices/{}/heads/",
            if key.is_empty() { "." } else { &key }
        )
    }

    pub fn splice_ref(&self, path: &str, branch: &str) -> String {
        format!("{}{branch}", self.refs_prefix(path))
    }

    /// Loads splice <path>'s upstreams, unless discovery or clone has.
    pub fn require_upstream_list(&mut self, path: &str) -> Res<()> {
        if !self.upstream_lists.contains_key(path) {
            self.load_splice_upstream(path)?;
        }
        Ok(())
    }

    /// Loads splice <path>'s upstreams if needed, ends the command unless one
    /// is in use, and looks up its key again if it had none yet.
    pub fn require_splice_upstream(&mut self, path: &str) -> Res<()> {
        self.require_upstream_list(path)?;
        if self.name_of(path).is_empty() {
            self.require_default_upstream(path)?;
        }
        if self.key_of(path).is_empty() {
            let url = self.url_in_use(path);
            let key = self.upstream_key(&url)?;
            self.keys.insert(path.to_string(), key);
        }
        Ok(())
    }

    /// Any upstream branch of the splice has been fetched.
    pub fn splice_fetched(&self, path: &str) -> bool {
        !self.key_of(path).is_empty()
            && !git(&["for-each-ref", "--count=1", &self.refs_prefix(path)])
                .out()
                .unwrap_or_default()
                .is_empty()
    }

    /// The default-branch a new splice at <path> records, as in
    /// default_branch_to_record; ends the command if it is refused.
    pub fn new_splice_default_branch(
        &self,
        path: &str,
        upstream_default: &str,
        container_default: &str,
        current_branch: &str,
    ) -> Res<Option<String>> {
        default_branch_to_record(
            upstream_default,
            container_default,
            &self.monorepo_default_branch(),
            current_branch,
        )
        .or_else(|MonorepoDefaultUnknown| {
            die(Status::new(format!("{path}: upstream's default branch is '{upstream_default}', and the monorepo's can't be determined")).how_to_set_monorepo_default_branch())
        })
    }

    /// The monorepo's default branch: the target of origin/HEAD, else
    /// init.defaultBranch if the monorepo has that branch, locally or as
    /// origin's, else nothing.
    pub fn monorepo_default_branch(&self) -> String {
        self.monorepo_default
            .get_or_init(|| {
                let name = git(&[
                    "symbolic-ref",
                    "--quiet",
                    "--short",
                    "refs/remotes/origin/HEAD",
                ])
                .q()
                .out()
                .unwrap_or_default();
                if !name.is_empty() {
                    return name.strip_prefix("origin/").unwrap_or(&name).to_string();
                }
                let name = git(&["config", "--get", "init.defaultBranch"])
                    .q()
                    .out()
                    .unwrap_or_default();
                if ref_exists(&format!("refs/heads/{name}"))
                    || ref_exists(&format!("refs/remotes/origin/{name}"))
                {
                    name
                } else {
                    String::new()
                }
            })
            .clone()
    }

    /// The default branch of upstream <upstream> of the splice, or of the one
    /// it uses: that upstream's recorded default-branch, else the one of what
    /// it lives in. A .splice records it only where it differs from that, so
    /// the file means the same in every repository it reaches.
    pub fn splice_default_branch(&mut self, path: &str, upstream: Option<&str>) -> Res<String> {
        let upstream = upstream.map_or_else(|| self.name_of(path), str::to_string);
        let name = self.upstream_setting(path, &upstream, "default-branch");
        if !name.is_empty() {
            return Ok(name);
        }
        self.container_default_branch(path)
    }

    fn followed_default_branch(
        &mut self,
        path: &str,
        above: &str,
        upstream: Option<&str>,
    ) -> Res<String> {
        let target = self.resolve_default_target(above, upstream)?;
        if target.kind != TargetKind::Branch {
            return die(Status::new(format!(
                "{path} follows the default branch of {above}, which pins {}",
                target.description()
            ))
            .hint(format!("record one for {path}:"))
            .command(
                cmd(["git", "config", "--file", &format!("{path}/{STATE_FILE}")])
                    .fill_in("upstream.<name>.default-branch")
                    .fill_in("<branch>"),
            ));
        }
        Ok(target.name)
    }

    /// The default branch of what folder <path> lives in: the default branch of
    /// the upstream the splice above it uses, or the monorepo's. Ends the
    /// command if that splice names several upstreams with different default
    /// branches, but none is chosen.
    pub fn container_default_branch(&mut self, path: &str) -> Res<String> {
        let Some(above) = splice_above_in(&self.state_rev, path) else {
            return Ok(self.monorepo_default_branch());
        };
        self.require_upstream_list(&above)?;
        if !self.name_of(&above).is_empty() {
            return self.followed_default_branch(path, &above, None);
        }
        let names = self.upstream_lists[&above].clone();
        let mut branches = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let mut branch = String::new();
        for name in &names {
            branch = self.followed_default_branch(path, &above, Some(name))?;
            branches.push(format!("{name}: {branch}"));
            if !seen.contains(&branch) {
                seen.push(branch.clone());
            }
        }
        if seen.len() > 1 {
            return die(Status::new(format!("{path} follows the default branch of {above}, whose upstreams have different default branches ({}), but no default", branches.join(", "))).hint("commit one:").command(cmd(["git", "config", "--file", &format!("{above}/{STATE_FILE}"), "splice.default-upstream"]).fill_in("<name>")));
        }
        Ok(branch)
    }

    /// The enclosing repository's feature branch, or None when its default
    /// target is selected. Tracking remains keyed by the root branch.
    pub fn container_feature_branch(&mut self, path: &str, branch: &str) -> Res<Option<String>> {
        let Some(above) = splice_above_in(&self.state_rev, path) else {
            return Ok((branch != self.monorepo_default_branch()).then(|| branch.to_string()));
        };
        self.require_upstream_list(&above)?;
        if self.name_of(&above).is_empty() {
            if self.container_feature_branch(&above, branch)?.is_none() {
                return Ok(None);
            }
            self.require_default_upstream(&above)?;
        }
        let target = self.resolve_upstream_target(&above, branch)?;
        if target.kind != TargetKind::Branch {
            return Ok(None);
        }
        let default = quietly(|| self.resolve_default_target(&above, None)).ok();
        if default.is_some_and(|default| {
            default.kind == TargetKind::Branch && default.name == target.name
        }) {
            Ok(None)
        } else {
            Ok(Some(target.name))
        }
    }

    pub fn branch_inherited_from(&mut self, path: &str, branch: &str) -> Option<String> {
        let above = splice_above_in(&self.state_rev, path)?;
        if self.named_branch(&above, branch).is_some()
            || self.branch_inherited_from(&above, branch).is_some()
        {
            Some(above)
        } else {
            None
        }
    }

    /// The upstream branch the splice syncs with, from its upstream <upstream>
    /// or the one it uses, while the monorepo is on <branch>.
    pub fn upstream_branch_for(
        &mut self,
        path: &str,
        branch: &str,
        upstream: Option<&str>,
    ) -> Res<String> {
        if upstream.is_none() || upstream == Some(self.name_of(path).as_str()) {
            if let Some(name) = self.named_branch(path, branch) {
                return Ok(name);
            }
        }
        if self.branch_arg_applies(path) {
            Ok(self.args.branch.clone())
        } else if let Some(feature) = self.container_feature_branch(path, branch)? {
            Ok(feature)
        } else {
            self.splice_default_branch(path, upstream)
        }
    }

    fn resolve_branch(&self, path: &str, name: &str) -> Target {
        Target {
            kind: TargetKind::Branch,
            name: name.to_string(),
            reference: self.splice_ref(path, name),
        }
    }

    fn resolve_pin(&self, path: &str, name: &str, pin: &str) -> Res<Target> {
        if is_commit_id(pin) {
            return Ok(Target {
                kind: TargetKind::Commit,
                name: pin.to_string(),
                reference: pin.to_string(),
            });
        }
        let key = self.key_of(path);
        let prefix = format!("refs/splices/{}/", if key.is_empty() { "." } else { &key });
        let reference = format!("{prefix}tags/{pin}");
        if !ref_exists(&reference) && ref_exists(&format!("{prefix}heads/{pin}")) {
            let state_file = format!("{path}/{STATE_FILE}");
            return die(Status::new(format!(
                "{path}: default-pin names '{pin}', a branch upstream, not a tag"
            ))
            .hint("to follow it:")
            .command(cmd([
                "git",
                "config",
                "--file",
                &state_file,
                &format!("upstream.{name}.default-branch"),
                pin,
            ]))
            .command(cmd([
                "git",
                "config",
                "--file",
                &state_file,
                "--unset",
                &format!("upstream.{name}.default-pin"),
            ])));
        }
        Ok(Target {
            kind: TargetKind::Tag,
            name: pin.to_string(),
            reference,
        })
    }

    /// What the monorepo's default branch syncs the splice with, from its
    /// upstream <upstream> or the one it uses: the tag or commit that
    /// upstream's default-pin names, else its default branch.
    pub fn resolve_default_target(&mut self, path: &str, upstream: Option<&str>) -> Res<Target> {
        let name = upstream.map_or_else(|| self.name_of(path), str::to_string);
        let pin = self.upstream_setting(path, &name, "default-pin");
        if !pin.is_empty() {
            return self.resolve_pin(path, &name, &pin);
        }
        let branch = self.splice_default_branch(path, Some(&name))?;
        Ok(self.resolve_branch(path, &branch))
    }

    /// What the splice syncs with while the monorepo is on <branch>.
    pub fn resolve_upstream_target(&mut self, path: &str, branch: &str) -> Res<Target> {
        if let Some(name) = self.named_branch(path, branch) {
            return Ok(self.resolve_branch(path, &name));
        }
        if let Some(feature) = self.container_feature_branch(path, branch)? {
            Ok(self.resolve_branch(path, &feature))
        } else {
            self.resolve_default_target(path, None)
        }
    }

    /// How splice <path> differs from its mirrors in HEAD, the other
    /// splices with its id, excluding each folder's own state file.
    /// Empty if their files are alike or it has no mirrors.
    pub fn mirror_difference(&mut self, path: &str) -> Res<String> {
        let Some(id) = self.splice_ids.get(path).cloned() else {
            return Ok(String::new());
        };
        let mirrors: Vec<String> = self
            .all_paths
            .iter()
            .filter(|other| *other != path && self.splice_ids.get(*other) == Some(&id))
            .cloned()
            .collect();
        if mirrors.is_empty() {
            return Ok(String::new());
        }
        let files = self.content_tree("HEAD", path)?;
        let mut differing = Vec::new();
        for mirror in mirrors {
            if self.content_tree("HEAD", &mirror)? != files {
                differing.push(mirror);
            }
        }
        if differing.is_empty() {
            return Ok(String::new());
        }
        let noun = if differing.len() == 1 {
            "mirror"
        } else {
            "mirrors"
        };
        Ok(format!("files differ from {noun} {}", differing.join(", ")))
    }

    /// Whether the splice's folder has uncommitted changes.
    pub fn has_uncommitted_changes(&mut self, path: &str) -> Uncommitted {
        if !self.uncommitted.contains_key(path) {
            self.load_uncommitted_changes(&[path.to_string()]);
        }
        self.uncommitted[path]
    }

    /// Asks git status once for all of the splices. A change in a splice below
    /// another counts for both. No renames: one from a splice to outside it
    /// still lists the file it removed from the splice.
    pub fn load_uncommitted_changes(&mut self, paths: &[String]) {
        let specs: Vec<String> = paths.iter().map(|p| format!(":(top,literal){p}")).collect();
        let mut args = vec![
            "status",
            "--porcelain",
            "-z",
            "--no-renames",
            "--untracked-files=normal",
            "--",
        ];
        args.extend(specs.iter().map(String::as_str));
        let Some(output) = git(&args).q().bytes() else {
            for path in paths {
                self.uncommitted.insert(path.clone(), Uncommitted::Failed);
            }
            return;
        };
        for path in paths {
            self.uncommitted
                .insert(path.clone(), Uncommitted::NoChanges);
        }
        for entry in nul_fields(&output) {
            // "XY <file>", where an untracked folder ends with "/".
            let file = entry.get(3..).unwrap_or("");
            for path in paths {
                if file == path
                    || file.starts_with(&format!("{path}/"))
                    || (file.ends_with('/') && format!("{path}/").starts_with(file))
                {
                    self.uncommitted.insert(path.clone(), Uncommitted::Changes);
                }
            }
        }
    }

    /// The message -m gave, else <default>, for a commit no template is for.
    pub fn given_message_or(&self, default: String) -> String {
        if self.args.message.is_empty() {
            default
        } else {
            self.args.message.clone()
        }
    }

    /// Loads the template --message-template gives, and ends the command
    /// before it writes anything if the template is broken or needs a value
    /// <known> doesn't have (see message::KNOWN).
    pub fn require_message_template(&mut self, known: Message) -> Res<()> {
        let Some(template) = Template::given(&self.args.message_template, self.args.shortlog)?
        else {
            return Ok(());
        };
        template.require(&known)?;
        self.message_template = Some(template);
        Ok(())
    }

    /// The message of the commit a command writes: the one -m gave, else
    /// --message-template's, else the <default> template's, filled in with
    /// <message>.
    pub fn commit_message(&self, default: &str, message: Message) -> Res<String> {
        if !self.args.message.is_empty() {
            return Ok(self.args.message.clone());
        }
        match &self.message_template {
            Some(template) => template.render(&message),
            None => Template::default(default)?.render(&message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_splice_records_no_default_branch_for_an_upstream_without_one() {
        assert_eq!(default_branch_to_record("", "main", "", "topic"), Ok(None));
    }

    #[test]
    fn new_splice_records_no_default_branch_named_like_the_containers() {
        assert_eq!(
            default_branch_to_record("main", "main", "main", "topic"),
            Ok(None)
        );
    }

    #[test]
    fn new_splice_records_upstreams_default_branch_named_otherwise_than_the_containers() {
        assert_eq!(
            default_branch_to_record("trunk", "main", "main", "topic"),
            Ok(Some("trunk".to_string()))
        );
    }

    #[test]
    fn new_splice_records_no_default_branch_where_the_container_has_none() {
        assert_eq!(
            default_branch_to_record("trunk", "", "main", "topic"),
            Ok(None)
        );
    }

    #[test]
    fn new_splice_without_the_monorepos_default_branch_is_refused_off_upstreams_default_branch() {
        assert_eq!(
            default_branch_to_record("trunk", "main", "", "topic"),
            Err(MonorepoDefaultUnknown)
        );
    }

    #[test]
    fn new_splice_without_the_monorepos_default_branch_maps_on_upstreams_default_branch() {
        assert_eq!(
            default_branch_to_record("trunk", "main", "", "trunk"),
            Ok(Some("trunk".to_string()))
        );
    }

    /// main's reflog: "base", "dropped", "on top", then a reset back to
    /// "base" and "other". Branch "elsewhere" adds "elsewhere" on "base".
    /// Returns ("dropped", "other", "elsewhere").
    fn reflog_with_a_dropped_commit() -> (String, String, String) {
        use crate::test_support::git;
        git(&["commit", "-q", "--allow-empty", "-m", "base"]);
        git(&["commit", "-q", "--allow-empty", "-m", "dropped"]);
        let dropped = git(&["rev-parse", "HEAD"]);
        git(&["commit", "-q", "--allow-empty", "-m", "on top"]);
        git(&["reset", "-q", "--hard", "HEAD~2"]);
        git(&["commit", "-q", "--allow-empty", "-m", "other"]);
        let other = git(&["rev-parse", "HEAD"]);
        git(&["checkout", "-q", "-b", "elsewhere", "HEAD~1"]);
        git(&["commit", "-q", "--allow-empty", "-m", "elsewhere"]);
        let elsewhere = git(&["rev-parse", "HEAD"]);
        (dropped, other, elsewhere)
    }

    #[test]
    fn reflog_had_finds_the_commit_the_reference_points_at_now() {
        crate::test_support::with_repository(|| {
            let (_, other, _) = reflog_with_a_dropped_commit();
            assert!(reflog_had("refs/heads/main", &other));
        });
    }

    #[test]
    fn reflog_had_finds_a_commit_only_an_earlier_entry_contains() {
        crate::test_support::with_repository(|| {
            let (dropped, _, _) = reflog_with_a_dropped_commit();
            assert!(reflog_had("refs/heads/main", &dropped));
        });
    }

    #[test]
    fn reflog_had_misses_a_commit_only_another_branch_contains() {
        crate::test_support::with_repository(|| {
            let (_, _, elsewhere) = reflog_with_a_dropped_commit();
            assert!(!reflog_had("refs/heads/main", &elsewhere));
        });
    }

    #[test]
    fn reflog_had_is_false_for_a_reference_without_a_reflog() {
        crate::test_support::with_repository(|| {
            let (_, other, _) = reflog_with_a_dropped_commit();
            assert!(!reflog_had("refs/heads/missing", &other));
        });
    }

    #[test]
    fn reflog_had_is_false_for_a_commit_missing_from_the_repository() {
        crate::test_support::with_repository(|| {
            reflog_with_a_dropped_commit();
            assert!(!reflog_had(
                "refs/heads/main",
                "0000000000000000000000000000000000000001"
            ));
        });
    }

    #[test]
    fn reflog_had_runs_two_git_processes_however_long_the_reflog() {
        use crate::test_support::git;
        crate::test_support::with_repository(|| {
            git(&["commit", "-q", "--allow-empty", "-m", "dropped"]);
            let dropped = git(&["rev-parse", "HEAD"]);
            git(&["checkout", "-q", "--orphan", "rewritten"]);
            git(&["branch", "-q", "-D", "main"]);
            git(&["checkout", "-q", "-b", "main"]);
            for n in 0..50 {
                git(&[
                    "commit",
                    "-q",
                    "--allow-empty",
                    "-m",
                    &format!("commit {n}"),
                ]);
            }
            assert_eq!(
                git(&["rev-list", "--walk-reflogs", "main"]).lines().count(),
                50
            );
            let trace = std::env::current_dir().unwrap().join("trace");
            // Each test runs in a process of its own, so this reaches
            // no other test.
            std::env::set_var("GIT_TRACE", &trace);
            let had = reflog_had("refs/heads/main", &dropped);
            std::env::remove_var("GIT_TRACE");
            assert!(!had);
            let processes = std::fs::read_to_string(&trace)
                .unwrap()
                .lines()
                .filter(|line| line.contains("trace: built-in: git"))
                .count();
            assert_eq!(processes, 2);
        });
    }

    #[test]
    fn syntax_error_names_requested_revision_even_after_head_moves() {
        use crate::test_support::{git, with_repository};
        with_repository(|| {
            std::fs::create_dir_all("vendor/a").unwrap();
            std::fs::write("vendor/a/.splice", "[broken\n").unwrap();
            git(&["add", "."]);
            git(&["commit", "-qm", "broken state file"]);
            let mut context = ExecutionContext::new();
            let repo = Repo::new(&mut context, Default::default());
            let splices = repo.read_splices("HEAD").unwrap();
            git(&["rm", "-q", "vendor/a/.splice"]);
            git(&["commit", "-qm", "remove state file"]);
            let splice = splices.read().next().unwrap();
            assert_eq!(
                splice.state.err().unwrap().fact(),
                "vendor/a/.splice can't be read (bad config line 1 in blob HEAD:vendor/a/.splice)"
            );
        });
    }

    #[test]
    fn refuse_unreadable_state_files_stops_when_the_history_lacks_the_commit_to_compare_with() {
        use crate::test_support::{git, with_repository};
        with_repository(|| {
            std::fs::create_dir_all("extra").unwrap();
            std::fs::write("extra/.splice", "not a config line\n").unwrap();
            git(&["add", "."]);
            git(&["commit", "-qm", "unreadable state file"]);
            let mut context = ExecutionContext::new();
            let repo = Repo::new(&mut context, Default::default());
            let missing = "0123456789abcdef0123456789abcdef01234567";
            let result = repo.refuse_unreadable_state_files(
                "vendor/a",
                Some(missing),
                "HEAD",
                "pull",
                "fix it",
            );
            assert!(matches!(result, Err(Fail::Hard)));
        });
    }

    #[cfg(unix)]
    #[test]
    fn read_splices_refuses_lossy_paths_instead_of_reading_another_paths_blob() {
        use crate::test_support::{git, with_repository};
        use std::os::unix::ffi::OsStringExt;
        with_repository(|| {
            let valid = "[splice]\n id = test\n[upstream \"origin\"]\n url = ../upstream.git\n";
            let invalid = std::ffi::OsString::from_vec(b"vendor/\xff".to_vec());
            for path in [
                std::path::Path::new(&invalid),
                std::path::Path::new("vendor/�"),
            ] {
                std::fs::create_dir_all(path).unwrap();
                std::fs::write(path.join(STATE_FILE), valid).unwrap();
            }
            git(&["add", "."]);
            git(&["commit", "-qm", "colliding decoded paths"]);
            let mut context = ExecutionContext::new();
            let repo = Repo::new(&mut context, Default::default());
            let splices: Vec<_> = repo.read_splices("HEAD").unwrap().read().collect();
            assert_eq!(splices.len(), 2);
            for splice in splices {
                assert_eq!(splice.path, "vendor/�");
                assert_eq!(
                    splice.state.err().unwrap().fact(),
                    "'vendor/�/.splice' isn't supported as a splice path"
                );
            }
        });
    }

    #[test]
    fn read_splices_reads_the_given_tree_and_keeps_errors_and_warnings_for_the_caller() {
        use crate::test_support::{git, with_repository};
        with_repository(|| {
            let valid = "[splice]\n id = test\n[upstream \"origin\"]\n url = ../upstream.git\n";
            for path in ["vendor/a", "vendor/a/b", "vendor/c"] {
                std::fs::create_dir_all(path).unwrap();
                std::fs::write(format!("{path}/{STATE_FILE}"), valid).unwrap();
            }
            git(&["add", "."]);
            git(&["commit", "-qm", "valid splices"]);
            std::fs::write("vendor/a/.splice", "[splice]\n id = broken\n").unwrap();
            std::fs::write("vendor/a/b/.splice", format!("{valid} colour = blue\n")).unwrap();
            git(&["add", "."]);
            let tree = git(&["write-tree"]);
            let mut context = ExecutionContext::new();
            let repo = Repo::new(&mut context, Default::default());
            let head_splices = repo.read_splices("HEAD").unwrap();
            git(&["commit", "-qm", "broken upstream state"]);
            assert!(head_splices.read().all(|splice| splice.state.is_ok()));
            let splices: Vec<_> = repo.read_splices(&tree).unwrap().read().collect();
            assert_eq!(
                splices
                    .iter()
                    .map(|splice| splice.path.as_str())
                    .collect::<Vec<_>>(),
                ["vendor/a", "vendor/a/b", "vendor/c"]
            );
            assert_eq!(
                splices[0].state.as_ref().err().unwrap().fact(),
                "vendor/a/.splice names no upstream"
            );
            assert!(splices[1].state.is_ok());
            assert_eq!(
                splices[1].warnings,
                ["vendor/a/b/.splice: unknown key upstream.origin.colour"]
            );
            assert_eq!(splices[2].state.as_ref().ok().unwrap().names, ["origin"]);
            assert!(repo.all_paths.is_empty());
            assert!(repo.upstream_urls.is_empty());
            assert!(repo.warned_keys.is_empty());
            assert!(repo.read_splices("missing").is_err());
        });
    }

    #[test]
    fn listed_state_keys_are_accepted_by_the_schema() {
        assert_eq!(
            state_keys(),
            "splice.id, splice.commit, splice.default-upstream, upstream.<name>.url, upstream.<name>.default-branch, upstream.<name>.default-pin"
        );
        for key in state_keys().split(", ") {
            assert!(known_state_key(&key.replace("<name>", "my.fork")));
        }
    }

    #[test]
    fn known_state_key_takes_the_upstream_keys_for_any_name_dots_included() {
        assert!(known_state_key("upstream.origin.url"));
        assert!(known_state_key("upstream.my.fork.default-pin"));
        assert!(known_state_key("upstream.Fork.default-branch"));
    }

    #[test]
    fn known_state_key_refuses_a_misspelled_key_or_one_without_an_upstream_name() {
        assert!(!known_state_key("upstream.origin.defualt-branch"));
        assert!(!known_state_key("upstream.url"));
        assert!(!known_state_key("upstream..url"));
        assert!(!known_state_key("splice.url"));
        assert!(!known_state_key("origin.url"));
    }
}
