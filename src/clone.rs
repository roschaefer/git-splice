//! git splice clone.

use crate::args::parse_args;
use crate::context::ExecutionContext;
use crate::fetch::{download_lfs, fetch_by_id, fetch_upstream};
use crate::message::{self, Message, KNOWN};
use crate::repo::*;
use crate::state::*;
use crate::util::*;
use std::path::Path;
use std::process::Command;

pub const USAGE: &str = include_str!("usage/clone.txt");

/// The attributes that change what a checkout writes, or what git add stores.
const CHECKOUT_ATTRIBUTES: [&str; 6] = [
    "text",
    "eol",
    "filter",
    "ident",
    "working-tree-encoding",
    "crlf",
];

/// The folder name `git clone` would pick for <url>, following Git's
/// git_url_basename: trailing separators, a final /.git, the part before the
/// last separator or colon, and a .git suffix all go.
fn default_clone_path(url: &str) -> String {
    clone_path_for(url, cfg!(windows))
}

/// default_clone_path, with Windows' backslash as a separator or not.
fn clone_path_for(url: &str, windows: bool) -> String {
    let is_sep = |c: char| c == '/' || (windows && c == '\\');
    let name = url.trim_end_matches(|c: char| is_sep(c) || c.is_whitespace());
    let name = match name.strip_suffix(".git") {
        Some(rest) if rest.ends_with(is_sep) && rest.len() > 1 => rest.trim_end_matches(is_sep),
        _ => name,
    };
    let name = name
        .rsplit(|c: char| is_sep(c) || c == ':')
        .next()
        .unwrap_or(name);
    name.strip_suffix(".git").unwrap_or(name).to_string()
}

/// Commit <rev> has a submodule at <path>.
fn is_submodule(rev: &str, path: &str) -> bool {
    let entry = git(&["ls-tree", "-z", rev, "--", path])
        .bytes()
        .unwrap_or_default();
    let entry = text(&entry).replace('\0', "");
    matches!(entry.split_once('\t'), Some((fields, name)) if name == path && fields.split(' ').next() == Some(GITLINK))
}

/// The path of the first submodule in upstream commit <commit>, if any. A
/// splice can't carry one: the upstream's .gitmodules would sit in the folder,
/// where Git doesn't read it, so nobody could check it out.
fn upstream_submodule(commit: &str) -> Option<String> {
    let listing = git(&["ls-tree", "-r", commit]).out().unwrap_or_default();
    listing.lines().find_map(|line| {
        let (fields, file) = line.split_once('\t')?;
        (fields.split(' ').next() == Some(GITLINK)).then(|| file.to_string())
    })
}

/// Starts from the enclosing repository's feature branch, or the default
/// branch the new splice records or inherits.
fn upstream_branch_to_clone(
    feature: Option<&str>,
    recorded_default: Option<&str>,
    container_default: &str,
) -> String {
    feature
        .or(recorded_default)
        .unwrap_or(container_default)
        .to_string()
}

/// Downloads the Git LFS content of <commit> from <url>, before <path> gets
/// it checked out, and fails if that fails.
fn download_lfs_for(path: &str, url: &str, commit: &str) -> Res<()> {
    match download_lfs(url, commit) {
        Ok(Some(warning)) => log_warn(format!("{path}: {warning}")),
        Ok(None) => {}
        Err(output) => {
            eprint_text(&format!("{output}\n"));
            return die(format!("{path}: Git LFS download failed"));
        }
    }
    Ok(())
}

/// Prints the git output of a fetch and fails if it failed.
fn fetch_new(url: &str, prefix: &str, path: &str) -> Res<()> {
    let (ok, output) = fetch_upstream(url, prefix, &[]);
    if !output.is_empty() {
        eprint_text(&format!("{output}\n"));
    }
    if !ok {
        return die(format!("{path}: fetch failed"));
    }
    Ok(())
}

impl Repo<'_> {
    /// Fetches <url>, a new upstream of a splice to be created at <path>, and
    /// registers it as that splice's default upstream.
    fn register_new_upstream(&mut self, path: &str, url: &str) -> Res<()> {
        self.create_upstream_key(url)?;
        self.upstream_lists
            .insert(path.to_string(), vec![DEFAULT_UPSTREAM.to_string()]);
        self.upstream_urls.insert(
            (path.to_string(), DEFAULT_UPSTREAM.to_string()),
            url.to_string(),
        );
        self.default_upstreams
            .insert(path.to_string(), DEFAULT_UPSTREAM.to_string());
        self.use_upstream(path, DEFAULT_UPSTREAM)?;
        log_step(format!("{path}: fetching {url}"));
        fetch_new(url, &self.refs_prefix(path), path)
    }

    /// As register_new_upstream, and returns the upstream's default branch, if
    /// it names one.
    fn fetch_new_upstream(&mut self, path: &str, url: &str) -> Res<String> {
        // Before the fetch: refuses if the splice above leaves it open.
        self.container_default_branch(path)?;
        self.register_new_upstream(path, url)?;
        if !self.splice_fetched(path) {
            let refs = advertised_refs(url).unwrap_or_default();
            if !refs.is_empty() {
                return die(no_branches_but(url, &refs));
            }
            return die(Status::new(format!("{url} has no branches yet"))
                .hint(format!("to publish {path} there, use:"))
                .command(cmd(["git", "splice", "init"]).operands([path, url])));
        }
        let symref = git(&["ls-remote", "--symref", "--", url, "HEAD"])
            .q()
            .out_anyway();
        Ok(symref
            .lines()
            .find_map(|line| {
                line.strip_prefix("ref: refs/heads/")?
                    .strip_suffix("\tHEAD")
                    .map(str::to_string)
            })
            .unwrap_or_default())
    }

    /// Refuses upstream commit <commit> for a new splice at <path> if it has a
    /// state file at its root, or one that can't be read below.
    fn refuse_upstream_state_files(&self, path: &str, commit: &str) -> Res<()> {
        if upstream_has_state_file(commit) {
            return die(Status::new(format!("{path}: upstream has a {STATE_FILE} at its root, which would replace {path}/{STATE_FILE}")).hint("splice a folder of it instead"));
        }
        self.refuse_unreadable_state_files(path, None, commit, "clone", FIX_UPSTREAM)
            .map_err(|_| Fail::Hard)
    }

    /// What the splice at <path> of submodule <name>, committed at <commit>,
    /// follows to mean what the submodule meant. Its branch setting names the
    /// branch it follows: that one, unless the splice would follow it anyway;
    /// "." follows the branch named like the current one, which a splice does
    /// without a default-branch. Without a branch, the submodule stayed at its
    /// commit, and so does the splice. Inside a splice that pins a tag or a
    /// commit, there's no such branch: "." stays at its commit too.
    fn submodule_follows(
        &mut self,
        path: &str,
        gitmodules: &str,
        name: &str,
        commit: &str,
    ) -> Res<Follows> {
        let branch = git(&[
            "config",
            "--blob",
            &format!("HEAD:{gitmodules}"),
            &format!("submodule.{name}.branch"),
        ])
        .q()
        .out()
        .unwrap_or_default();
        let above = splice_above_in("HEAD", path);
        let mut pinned_above = false;
        if let Some(above) = &above {
            pinned_above = self.resolve_default_target(above, None)?.kind != TargetKind::Branch;
        }
        let follows = match branch.as_str() {
            "" => Follows::Commit {
                pinned_as: "the submodule was".to_string(),
            },
            "." if pinned_above => Follows::Commit {
                pinned_as: format!("{} is", above.unwrap_or_default()),
            },
            "." => Follows::Usual,
            _ if pinned_above || branch != self.container_default_branch(path)? => {
                Follows::Branch(branch)
            }
            _ => Follows::Usual,
        };
        if self.monorepo_default_branch().is_empty() {
            match &follows {
                Follows::Commit { .. } => {
                    return die(Status::new(format!("{path}: the submodule stays at {}, and a pin applies on the monorepo's default branch, which can't be determined", short(commit))).how_to_set_monorepo_default_branch());
                }
                Follows::Branch(branch) => {
                    return die(Status::new(format!("{path}: the submodule follows '{branch}', and a default-branch applies on the monorepo's default branch, which can't be determined")).how_to_set_monorepo_default_branch());
                }
                Follows::Usual => {}
            }
        }
        Ok(follows)
    }
}

/// What a splice cloned from a submodule follows upstream.
enum Follows {
    /// What a splice without a default-branch or default-pin follows: the
    /// branch named like the current one, or on the monorepo's default branch,
    /// that of what the splice lives in.
    Usual,
    /// This branch, recorded as its default-branch.
    Branch(String),
    /// The submodule's commit, recorded as its default-pin; <pinned_as> says
    /// who pinned it, for the message.
    Commit { pinned_as: String },
}

/// The name of the submodule at <path>, relative to the folder of .gitmodules
/// file <gitmodules> in HEAD.
fn submodule_name(gitmodules: &str, path: &str) -> Option<String> {
    let listing = git(&[
        "config",
        "-z",
        "--blob",
        &format!("HEAD:{gitmodules}"),
        "--get-regexp",
        r"^submodule\..*\.path$",
    ])
    .q()
    .bytes()?;
    nul_fields(&listing).iter().find_map(|entry| {
        let (key, value) = entry.split_once('\n')?;
        if normalize_path(value) != path {
            return None;
        }
        let key = key.strip_prefix("submodule.")?;
        key.strip_suffix(".path").map(str::to_string)
    })
}

/// Submodule URL <url> as `git submodule` reads it: a relative one, starting
/// with ./ or ../, is relative to URL <base>, if given: the upstream of the
/// splice the submodule is in. Else it's relative to the URL of the monorepo's
/// default remote -- the current branch's remote, else origin -- or, without
/// one, to the monorepo itself. Git resolves it: `git submodule init` in a
/// throwaway repository whose origin has that URL records it resolved.
fn resolve_submodule_url(url: &str, base: &str) -> Res<String> {
    if !url.starts_with("./") && !url.starts_with("../") {
        return Ok(url.to_string());
    }
    let toplevel = || {
        git(&["rev-parse", "--show-toplevel"])
            .out()
            .unwrap_or_default()
    };
    let mut base = base.to_string();
    if base.is_empty() {
        let branch = git(&["symbolic-ref", "--quiet", "--short", "HEAD"])
            .out()
            .unwrap_or_default();
        let remote = git(&["config", &format!("branch.{branch}.remote")])
            .q()
            .out()
            .unwrap_or_else(|| "origin".to_string());
        base = git(&["config", &format!("remote.{remote}.url")])
            .q()
            .out()
            .unwrap_or_else(toplevel);
    }
    // A relative path is relative to the monorepo, not to the throwaway
    // repository.
    if !base.starts_with('/') && !base.contains(':') {
        base = format!("{}/{base}", toplevel());
    }
    let folder = Temp::new()?;
    let resolved = (|| {
        std::fs::create_dir(&folder.path).ok()?;
        let dir = folder.str();
        let in_dir = |args: &[&str]| {
            let mut all = vec!["-C", &dir];
            all.extend_from_slice(args);
            git(&all)
        };
        if !in_dir(&["init", "-q"]).ok() {
            return None;
        }
        // In the probe: it needn't have the monorepo's object format.
        let empty = in_dir(&["hash-object", "-t", "tree", "--stdin"])
            .input("")
            .out()?;
        let entry = format!("{GITLINK},{empty},s");
        (in_dir(&["config", "remote.origin.url", &base]).ok()
            && in_dir(&["config", "--file", ".gitmodules", "submodule.s.path", "s"]).ok()
            && in_dir(&["config", "--file", ".gitmodules", "submodule.s.url", url]).ok()
            && in_dir(&["update-index", "--add", "--cacheinfo", &entry]).ok()
            && in_dir(&["submodule", "--quiet", "init", "--", "s"]).ok())
        .then(|| in_dir(&["config", "submodule.s.url"]).out())?
    })();
    match resolved {
        Some(resolved) if !resolved.is_empty() => Ok(resolved),
        _ => die(format!(
            "can't resolve submodule URL '{url}' against '{base}'"
        )),
    }
}

/// Ends the command if a step of a conversion failed: git said why, and what's
/// left to do would only build on it.
fn must(code: i32) -> Res<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(Fail::Hard)
    }
}

fn exists_or_link(path: &str) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Ends the command unless converting the submodule at <path>, committed at
/// <commit>, can't lose anything. The conversion writes to the index, .gitmodules
/// file <gitmodules>, the folder and its .splice, and each must be unchanged
/// from HEAD or missing. Content is compared, not just what git status says:
/// index flags like assume-unchanged hide edits from it.
fn refuse_lossy_submodule_conversion(path: &str, commit: &str, gitmodules: &str) -> Res<()> {
    if !git(&["diff", "--cached", "--quiet"]).ok() {
        return die(Status::new(format!("{path}: there are staged changes"))
            .hint("commit or unstage them first, the conversion commits only its own"));
    }
    // HEAD has a .gitmodules: it names the submodule.
    if !exists_or_link(gitmodules)
        || git(&["hash-object", "--", gitmodules]).out()
            != git(&["rev-parse", &format!("HEAD:{gitmodules}")]).out()
    {
        return die(
            Status::new(format!("{path}: {gitmodules} has uncommitted changes"))
                .hint("commit or discard them first"),
        );
    }
    let mut parent = path;
    while let Some((above, _)) = parent.rsplit_once('/') {
        parent = above;
        if std::fs::symlink_metadata(parent).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return die(Status::new(format!("{path}: {parent} is a symbolic link"))
                .hint("the submodule's folder must be inside the repository"));
        }
    }
    let state_file = format!("{path}/{STATE_FILE}");
    let dot_git = format!("{path}/.git");
    let folder = Path::new(path);
    if std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return die(Status::new(format!(
            "{path}: a symbolic link takes the submodule's place"
        ))
        .hint("remove it first"));
    } else if Path::new(&dot_git).exists() {
        if git(&["-C", path, "rev-parse", "HEAD"]).q().out().as_deref() != Some(commit) {
            let at = short(commit);
            return die(Status::new(format!(
                "{path}: the submodule's checkout isn't at {at}, the commit in HEAD"
            ))
            .hint(format!(
                "commit the submodule's new commit, or check out {at} in it"
            )));
        }
        let status = git(&["-C", path, "status", "--porcelain", "--untracked-files=all"])
            .out()
            .unwrap_or_default();
        if !status.is_empty() {
            return die(
                Status::new(format!("{path}: the submodule's checkout has changes"))
                    .hint("commit and push them, or discard them, first"),
            );
        }
        // An ignored one: status doesn't show it.
        if exists_or_link(&state_file) {
            return die(
                Status::new(format!("{state_file} exists in the submodule's checkout"))
                    .hint("move it away first"),
            );
        }
    } else if folder.exists() && !folder.is_dir() {
        return die(Status::new(format!(
            "{path}: a file takes the place of the uninitialized submodule"
        ))
        .hint("move it away first"));
    } else if folder.is_dir()
        && std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some())
    {
        return die(Status::new(format!(
            "{path}: the folder of the uninitialized submodule isn't empty"
        ))
        .hint("move its files away first"));
    }
    Ok(())
}

/// The name of a tag of upstream <url> that names <commit>, if any.
fn tag_naming(url: &str, commit: &str) -> Option<String> {
    let tags = git(&["ls-remote", "--tags", "--", url]).q().out()?;
    tags.lines().find_map(|line| {
        let (id, name) = line.split_once('\t')?;
        if id != commit {
            return None;
        }
        let name = name.strip_prefix("refs/tags/").unwrap_or(name);
        Some(name.strip_suffix("^{}").unwrap_or(name).to_string())
    })
}

/// A .gitattributes pattern for everything below folder <path>: a leading #, !
/// or " would make a comment, a negative pattern or a quoted one.
fn attributes_pattern(path: &str) -> String {
    if path.starts_with(['#', '!', '"']) {
        format!("\\{path}/**")
    } else {
        format!("{path}/**")
    }
}

/// The checkout attributes tree <tree> gives files <names> (NUL-separated),
/// each with <prefix> in front, as one "<attribute> <value>" line each, without
/// the path: the same files in another folder compare equal. Reads only <tree>'s
/// .gitattributes, from the top, as checkout and git add do. Git warns about a
/// macro defined below the top each time it reads one; the caller says what
/// that means instead.
fn checkout_attributes(tree: &str, prefix: &str, names: &[u8]) -> Option<Vec<String>> {
    let mut input = Vec::new();
    for name in names.split(|&b| b == 0).filter(|name| !name.is_empty()) {
        input.extend_from_slice(prefix.as_bytes());
        input.extend_from_slice(name);
        input.push(0);
    }
    let mut args = vec!["check-attr", "-z", "--stdin"];
    let source = format!("--source={tree}");
    args.push(&source);
    args.extend_from_slice(&CHECKOUT_ATTRIBUTES);
    let output = git(&args).q().input(input).bytes()?;
    let fields = nul_fields(&output);
    Some(
        fields
            .chunks_exact(3)
            .map(|record| format!("{} {}", record[1], record[2]))
            .collect(),
    )
}

/// Ends the command where Git would apply other checkout attributes to the files
/// of a new splice at <path>, at upstream commit <commit>, in monorepo tree
/// <tree>, than in upstream, where only upstream's own .gitattributes count.
/// Names the line that unsets them for the folder in the deepest .gitattributes
/// above it, which wins over those further up; the splice's own, deeper still,
/// win over it. Adding it is the user's decision, and so is anything else,
/// where it wouldn't make them match.
fn refuse_monorepo_attributes(path: &str, commit: &str, tree: &str) -> Res<()> {
    let names = git(&["ls-tree", "-r", "-z", "--name-only", commit]).bytes();
    let attributes = names.and_then(|names| {
        let upstream = checkout_attributes(commit, "", &names)?;
        let monorepo = checkout_attributes(tree, &format!("{path}/"), &names)?;
        Some((names, upstream, monorepo))
    });
    let Some((names, upstream, monorepo)) = attributes else {
        return die(format!("{path}: git check-attr failed for its files"));
    };
    if upstream == monorepo {
        return Ok(());
    }
    let mut dir = path;
    let mut file = None;
    while !dir.is_empty() {
        dir = dir.rsplit_once('/').map_or("", |(above, _)| above);
        let candidate = if dir.is_empty() {
            ".gitattributes".to_string()
        } else {
            format!("{dir}/.gitattributes")
        };
        // Git doesn't read a .gitattributes that's a symbolic link.
        let listing = git(&["ls-tree", tree, "--", &candidate])
            .out()
            .unwrap_or_default();
        if listing.starts_with("100") {
            file = Some(candidate);
            break;
        }
    }
    let mut line = None;
    if let Some(file) = &file {
        let relative = if dir.is_empty() {
            path
        } else {
            path.strip_prefix(&format!("{dir}/")).unwrap_or(path)
        };
        let unset: Vec<String> = CHECKOUT_ATTRIBUTES
            .iter()
            .map(|a| format!(" !{a}"))
            .collect();
        let candidate = format!("{}{}", attributes_pattern(relative), unset.concat());
        let mut content = git(&["cat-file", "blob", &format!("{tree}:{file}")])
            .bytes()
            .unwrap_or_default();
        if !content.is_empty() && content.last() != Some(&b'\n') {
            content.push(b'\n');
        }
        content.extend_from_slice(candidate.as_bytes());
        content.push(b'\n');
        let fixes = git(&["hash-object", "-w", "--stdin"])
            .input(content)
            .out()
            .and_then(|blob| tree_with(tree, &[], &[(file.clone(), blob)]).ok())
            .and_then(|fixed| checkout_attributes(&fixed, &format!("{path}/"), &names))
            .is_some_and(|fixed| fixed == upstream);
        if fixes {
            line = Some(candidate);
        }
    }
    if let (Some(line), Some(file)) = (line, file) {
        return die(Status::new(format!("{path}: attributes in {file} or above it would change how Git checks out or stores some of its files, unlike in upstream")).hint(format!("add this line to {file}, commit it, and run clone again:")).line(line));
    }
    let content = git(&["cat-file", "blob", &format!("{commit}:.gitattributes")])
        .q()
        .out()
        .unwrap_or_default();
    if content
        .lines()
        .any(|line| line.trim_start().starts_with("[attr]"))
    {
        return die(format!(
            "{path}: upstream's .gitattributes defines macros, which Git reads only in a repository's top-level .gitattributes, not in {path}/"
        ));
    }
    die(format!(
        "{path}: Git would check out or store some of its files otherwise than in upstream, and unsetting attributes above it can't change that"
    ))
}

/// The checks every clone starts with: <path> is a usable splice path inside
/// the repository (<fix> says how to make it one), the repository opens with
/// --message-template checked against <known>, no splice operation is in
/// progress in the repository, HEAD is on a branch, no .splice above <path>
/// is unreadable, and <path> isn't a splice already. Returns <path>
/// normalized.
fn start_clone(repo: &mut Repo, path: &str, fix: &str, known: Message) -> Res<String> {
    let path = normalize_path(path);
    if path.is_empty() || path == "." || path.starts_with('/') {
        return die(format!("'{path}' isn't a folder inside the repository"));
    }
    require_usable_splice_path(&path, fix)?;

    repo.open()?;
    repo.require_message_template(known)?;
    require_no_splice_in_progress()?;
    current_branch()?;
    repo.refuse_unreadable_tree(&path)?;
    if repo.is_splice_path(&path) {
        return die(format!("{path} is a splice already"));
    }
    Ok(path)
}

fn clone_url(repo: &mut Repo, merge: bool) -> Res<i32> {
    let url = repo.args.paths[0].clone();
    if url.is_empty() {
        eprint_text(USAGE);
        return Ok(1);
    }
    let path = match repo.args.paths.get(1).filter(|path| !path.is_empty()) {
        Some(path) => path.clone(),
        None => default_clone_path(&url),
    };
    let path = start_clone(
        repo,
        &path,
        "choose another folder name",
        Message {
            command: "clone",
            upstream: KNOWN,
            new: KNOWN,
            ..Message::default()
        },
    )?;
    let branch = current_branch()?;
    if is_submodule("HEAD", &path) {
        return die(Status::new(format!("{path} is a submodule"))
            .hint("to turn it into a splice:")
            .command(cmd(["git", "splice", "clone", "--from-submodule"]).operands([&path])));
    }
    if git(&["cat-file", "-e", &format!("HEAD:{path}")]).q().ok()
        && folder_tree("HEAD", &path).is_none()
    {
        return die(format!("{path} is a file, not a folder"));
    }

    let upstream_default = repo.fetch_new_upstream(&path, &url)?;
    // Map the monorepo's default branch to the upstream's, if it differs from
    // the default branch of what the splice lives in.
    let container_default = repo.container_default_branch(&path)?;
    let default_branch =
        repo.new_splice_default_branch(&path, &upstream_default, &container_default, &branch)?;
    let feature = repo.container_feature_branch(&path, &branch)?;
    let mut upstream_branch = upstream_branch_to_clone(
        feature.as_deref(),
        default_branch.as_deref(),
        &container_default,
    );
    if !ref_exists(&repo.splice_ref(&path, &upstream_branch)) {
        if upstream_default.is_empty() {
            return die(format!(
                "{path}: upstream has no '{upstream_branch}' branch and names no default branch"
            ));
        }
        log_step(
            Status::new(format!(
                "{path}: upstream has no '{upstream_branch}' branch"
            ))
            .hint(format!("using '{upstream_default}'")),
        );
        upstream_branch = upstream_default;
    }

    let target = commit_of(&repo.splice_ref(&path, &upstream_branch)).unwrap_or_default();
    repo.refuse_upstream_state_files(&path, &target)?;
    if let Some(inner) = upstream_submodule(&target) {
        return die(Status::new(format!("{path}: upstream has a submodule, {inner}, which nobody could check out in the monorepo")).hint("turn it into a splice in the upstream first"));
    }
    if let Some(local) = folder_tree("HEAD", &path) {
        if Some(&local) != tree_of(&target).as_ref() && !merge {
            return die(Status::new(format!(
                "{path} exists and differs from '{upstream_branch}' upstream"
            ))
            .hint(
                "'--merge' keeps both, and every file that differs becomes a conflict to resolve",
            ));
        }
    }

    download_lfs_for(&path, &url, &target)?;
    let blob = InitialState {
        path: &path,
        url: &url,
        commit: Some(&target),
        default_branch: default_branch.as_deref(),
        pin: None,
    }
    .blob()?;
    let folder = format!("{target}^{{tree}}");
    let tree = reroot_tree(&path, Some(&folder), Some(&blob), "HEAD").map_err(|_| Fail::Hard)?;
    refuse_monorepo_attributes(&path, &target, &tree)?;
    let message = repo.commit_message(
        message::DEFAULT,
        Message {
            command: "clone",
            path: &path,
            upstream: Some(&upstream_branch),
            new: Some(&target),
            ..Message::default()
        },
    )?;
    // The merge base is an empty folder: the two sides share nothing.
    if splice_in(&path, None, None, &folder, &blob, &message).is_err() {
        return die(format!("{path}: clone failed"));
    }
    log_ok(format!(
        "{path}: cloned {} from {upstream_branch}",
        short(&target)
    ));
    // The splices the upstream has inside it came along: fetched, so their
    // synced commits are here. A fetch that fails leaves the clone as it is.
    let nested = repo.discover_below(&path)?;
    if !nested.is_empty() {
        let entries = repo.every_upstream_entry(&nested)?;
        repo.fetch_all(&branch, &entries)?;
    }
    Ok(0)
}

/// Turns the submodule at <path> into a splice; with <recursive>, its own
/// submodules too, each in a commit of its own after the one above. A submodule
/// inside a splice -- a folder above with a .splice -- is listed in that
/// folder's .gitmodules, as in its upstream.
fn clone_from_submodule(repo: &mut Repo, path: &str, recursive: bool) -> Res<i32> {
    let path = start_clone(
        repo,
        path,
        "rename the submodule's folder",
        Message {
            command: "clone",
            new: KNOWN,
            ..Message::default()
        },
    )?;
    if !is_submodule("HEAD", &path) {
        return die(format!("{path}: no submodule committed here"));
    }
    let above = splice_above_in("HEAD", &path);
    let mut gitmodules = ".gitmodules".to_string();
    let mut base = String::new();
    if let Some(above) = &above {
        gitmodules = format!("{above}/.gitmodules");
        repo.require_default_upstream_of(above)?;
        base = repo.url_in_use(above);
    }
    let commit = git(&["rev-parse", &format!("HEAD:{path}")])
        .out()
        .unwrap_or_default();
    let relative = match &above {
        Some(above) => path.strip_prefix(&format!("{above}/")).unwrap_or(&path),
        None => &path,
    };
    let Some(name) = submodule_name(&gitmodules, relative) else {
        return die(format!(
            "{path}: {gitmodules} in HEAD has no submodule with this path"
        ));
    };
    let in_head = format!("HEAD:{gitmodules}");
    let setting = |key: &str| {
        git(&[
            "config",
            "--blob",
            &in_head,
            &format!("submodule.{name}.{key}"),
        ])
        .q()
        .out()
    };
    let Some(url) = setting("url") else {
        return die(format!(
            "{path}: {gitmodules} in HEAD has no url for submodule '{name}'"
        ));
    };
    let url = resolve_submodule_url(&url, &base)?;
    if setting("update").as_deref() == Some("none") {
        return die(Status::new(format!("{path}: update = none keeps the submodule out of every checkout, and a splice's files are always there")).hint(format!("remove the submodule, or unset submodule.{name}.update in {gitmodules} and commit to splice it anyway")));
    }

    refuse_lossy_submodule_conversion(&path, &commit, &gitmodules)?;
    let dot_git = format!("{path}/.git");
    let mut gitdir = None;
    if Path::new(&dot_git).exists() {
        gitdir = git(&["-C", &path, "rev-parse", "--absolute-git-dir"]).out();
    }
    // The conversion above moved the repositories of nested checkouts to
    // .git/modules/; one cloned into the folder since would be lost.
    if above.is_some() && Path::new(&dot_git).is_dir() {
        return die(Status::new(format!(
            "{dot_git} is a repository of its own, not one in .git/modules/"
        ))
        .hint("move it away first"));
    }

    repo.register_new_upstream(&path, &url)?;
    // A commit no branch has, e.g. one only a tag has, is still there for
    // everyone if upstream serves it by id, as fetch then fetches it.
    let on_branch = git(&[
        "for-each-ref",
        "--count=1",
        "--contains",
        &commit,
        "--format=%(refname)",
        &repo.refs_prefix(&path),
    ])
    .q()
    .out()
    .unwrap_or_default();
    if on_branch.is_empty() && !fetch_by_id(&url, &commit) {
        return die(Status::new(format!(
            "{path}: upstream doesn't serve the submodule's commit {}",
            short(&commit)
        ))
        .hint("push it to a branch or a tag there first"));
    }
    let follows = repo.submodule_follows(&path, &gitmodules, &name, &commit)?;
    repo.refuse_upstream_state_files(&path, &commit)?;
    if let Some(inner) = upstream_submodule(&commit) {
        if !recursive {
            return die(Status::new(format!("{path}: the submodule has a submodule of its own, {inner}")).hint("turn it into a splice in its upstream first, or add --recursive to convert it here too"));
        }
    }
    let folder = format!("{commit}^{{tree}}");
    let tree = reroot_tree(&path, Some(&folder), None, "HEAD").map_err(|_| Fail::Hard)?;
    refuse_monorepo_attributes(&path, &commit, &tree)?;

    // Keys are submodule.<name>.<setting>, and <name> may contain dots.
    let keys = git(&[
        "config",
        "--blob",
        &in_head,
        "--name-only",
        "--get-regexp",
        r"^submodule\.",
    ])
    .out()
    .unwrap_or_default();
    for key in keys.lines() {
        let Some(setting) = key.strip_prefix(&format!("submodule.{name}.")) else {
            continue;
        };
        if !setting.contains('.') && !["path", "url", "branch"].contains(&setting) {
            log_warn(
                Status::new(format!("{path}: dropping {key} from .gitmodules"))
                    .hint("a splice has no such setting"),
            );
        }
    }

    download_lfs_for(&path, &url, &commit)?;
    let blob = InitialState {
        path: &path,
        url: &url,
        commit: Some(&commit),
        default_branch: match &follows {
            Follows::Branch(branch) => Some(branch),
            _ => None,
        },
        pin: match &follows {
            Follows::Commit { .. } => Some(&commit),
            _ => None,
        },
    }
    .blob()?;
    let edited = Temp::new()?;
    let current = git(&["cat-file", "blob", &in_head])
        .bytes()
        .unwrap_or_default();
    if std::fs::write(&edited.path, current).is_err() {
        return Err(Fail::Hard);
    }
    let section = format!("submodule.{name}");
    must(
        git(&[
            "config",
            "--file",
            &edited.str(),
            "--remove-section",
            &section,
        ])
        .run(),
    )?;

    if gitdir.is_some() && above.is_none() {
        // An embedded repository moves to .git/modules/ first, and so do those
        // of its own submodules: removing a checkout's .git then loses nothing.
        must(git(&["submodule", "--quiet", "absorbgitdirs", "--", &path]).run())?;
        gitdir = git(&["-C", &path, "rev-parse", "--absolute-git-dir"]).out();
    }
    if gitdir.is_some() && std::fs::remove_file(&dot_git).is_err() {
        return die(format!("{dot_git}: can't remove it"));
    }
    // The monorepo's config names only its own submodules.
    if above.is_none() {
        git(&["config", "--remove-section", &section]).q().ok();
    }
    let spec = format!(":(top,literal){path}");
    must(git(&["rm", "-q", "--cached", "--", &spec]).run())?;
    must(git(&["read-tree", &format!("--prefix={path}/"), &commit]).run())?;
    // Writes only the files that are missing, as in a submodule that was never
    // checked out. A file the checks above missed, e.g. one hidden by
    // assume-unchanged, keeps its edit and shows as changed afterwards.
    let deleted = git(&["ls-files", "-z", "--deleted", "--", &spec])
        .bytes()
        .unwrap_or_default();
    must(
        git(&["checkout-index", "-z", "--stdin"])
            .input(deleted)
            .run(),
    )?;
    git(&["update-index", "-q", "--refresh"]).q().ok();
    let state_file = format!("{path}/{STATE_FILE}");
    must(
        git(&[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("{REGULAR_FILE},{blob},{state_file}"),
        ])
        .run(),
    )?;
    must(git(&["checkout-index", "-f", "--", &state_file]).run())?;
    let left = git(&["config", "--file", &edited.str(), "--list"])
        .out()
        .unwrap_or_default();
    if left.is_empty() {
        must(git(&["rm", "-q", "--", &gitmodules]).run())?;
    } else {
        if std::fs::copy(&edited.path, &gitmodules).is_err() {
            return die(format!("{gitmodules}: can't write it"));
        }
        must(git(&["add", "--", &gitmodules]).run())?;
    }
    let message = repo.commit_message(
        message::DEFAULT_FROM_SUBMODULE,
        Message {
            command: "clone",
            path: &path,
            new: Some(&commit),
            ..Message::default()
        },
    )?;
    if git(&["commit", "--quiet", "-m", &message]).run() != 0 {
        return die(
            Status::new(format!("{path}: 'git commit' failed")).hint("the conversion stays staged")
        );
    }
    log_ok(format!(
        "{path}: cloned {} from the submodule",
        short(&commit)
    ));
    if let Follows::Commit { pinned_as } = &follows {
        let tag = tag_naming(&url, &commit)
            .map(|tag| format!(", the tag '{tag}'"))
            .unwrap_or_default();
        log_step(
            Status::new(format!(
                "{path}: pinned at {}{tag}, as {pinned_as}",
                short(&commit)
            ))
            .hint(format!(
                "pull brings in nothing and push refuses on {} until it follows a branch:",
                repo.monorepo_default_branch()
            ))
            .command(cmd([
                "git",
                "config",
                "--file",
                &state_file,
                "--unset",
                &format!("upstream.{DEFAULT_UPSTREAM}.default-pin"),
            ])),
        );
    }
    if let Some(gitdir) = &gitdir {
        log_step(
            Status::new(format!(
                "{path}: the submodule's repository stays in {gitdir}"
            ))
            .hint("remove it once you don't need it"),
        );
    }
    if let Some(above) = &above {
        log_step(
            Status::new(format!(
                "{above}: upstream still has {} as a submodule",
                path.strip_prefix(&format!("{above}/")).unwrap_or(&path)
            ))
            .hint("to turn it into a splice there too:")
            .command(cmd(["git", "splice", "push"]).operands([above])),
        );
    }
    if !recursive {
        return Ok(0);
    }
    // Paths come from the commit, before any conversion below changes HEAD.
    let entries = git(&["ls-tree", "-r", "-z", "HEAD", "--", &spec])
        .bytes()
        .unwrap_or_default();
    let exe = std::env::current_exe().map_err(|_| Fail::Hard)?;
    let mut options = vec!["clone", "--from-submodule", "--recursive"];
    if !repo.args.message_template.is_empty() {
        options.extend(["--message-template", &repo.args.message_template]);
    }
    for entry in nul_fields(&entries) {
        let Some((fields, sub)) = entry.split_once('\t') else {
            continue;
        };
        if fields.split(' ').next() != Some(GITLINK) {
            continue;
        }
        // A process each: every conversion discovers the splices anew, and a
        // refusal ends only that one.
        let converted = Command::new(&exe)
            .args(&options)
            .args(["--", sub])
            .status()
            .is_ok_and(|status| status.success());
        if converted {
            continue;
        }
        // Converted, but one below it wasn't: that one said so.
        if !is_submodule("HEAD", sub) {
            return Ok(1);
        }
        let template = if repo.args.message_template.is_empty() {
            vec![]
        } else {
            vec!["--message-template", repo.args.message_template.as_str()]
        };
        return die(Status::new(format!("{sub}: not converted"))
            .hint(format!(
                "{path} and what was converted before stay; fix the above, then run:"
            ))
            .command(
                cmd(
                    ["git", "splice", "clone", "--from-submodule", "--recursive"]
                        .into_iter()
                        .chain(template),
                )
                .operands([sub]),
            ));
    }
    Ok(0)
}

pub fn run(context: &mut ExecutionContext, argv: &[String]) -> Res<i32> {
    let args = parse_args(
        USAGE,
        "--merge --from-submodule --recursive -m --message-template",
        argv,
    )?;
    let recursive = args.has_flag("--recursive");
    let merge = args.has_flag("--merge");
    if args.has_flag("--from-submodule") {
        args.require(USAGE, "clone", 1, 1)?;
        if merge {
            return die("--from-submodule takes no --merge: the folder gets the submodule's files");
        }
        if recursive && !args.message.is_empty() {
            return die("-m names one commit, and --recursive makes one per submodule");
        }
        let path = args.paths[0].clone();
        return clone_from_submodule(&mut Repo::new(context, args), &path, recursive);
    }
    if recursive {
        return die(
            "--recursive needs --from-submodule: it converts the submodule's own submodules too",
        );
    }
    args.require(USAGE, "clone", 1, 2)?;
    clone_url(&mut Repo::new(context, args), merge)
}

#[cfg(test)]
mod tests {
    use super::{clone_path_for, upstream_branch_to_clone};

    #[test]
    fn clone_starts_from_the_enclosing_feature_branch() {
        assert_eq!(
            upstream_branch_to_clone(Some("topic"), Some("trunk"), "main"),
            "topic"
        );
    }

    #[test]
    fn clone_without_an_enclosing_feature_starts_from_the_default_branch_it_records() {
        assert_eq!(
            upstream_branch_to_clone(None, Some("trunk"), "develop"),
            "trunk"
        );
    }

    #[test]
    fn clone_without_an_enclosing_feature_or_recorded_default_starts_from_the_containers() {
        assert_eq!(upstream_branch_to_clone(None, None, "develop"), "develop");
    }

    #[test]
    fn clone_without_the_monorepos_default_branch_starts_from_the_branch_named_alike() {
        assert_eq!(
            upstream_branch_to_clone(Some("main"), Some("trunk"), "develop"),
            "main"
        );
    }

    #[test]
    fn default_clone_path_names_the_folder_as_git_clone_does() {
        for (url, folder) in [
            ("https://example.com/org/lib.git", "lib"),
            ("https://example.com/org/lib", "lib"),
            ("git@example.com:org/lib.git", "lib"),
            ("example.com:lib.git", "lib"),
            ("../lib/", "lib"),
            ("../lib///", "lib"),
            ("../lib/.git", "lib"),
            ("../lib/.git/", "lib"),
            ("../lib/.git//", "lib"),
            ("../lib.git/.git", "lib"),
        ] {
            assert_eq!(clone_path_for(url, false), folder, "for {url}");
            assert_eq!(clone_path_for(url, true), folder, "for {url} on Windows");
        }
    }

    #[test]
    fn default_clone_path_splits_at_backslashes_on_windows_only() {
        assert_eq!(clone_path_for(r"C:\src\lib\.git", true), "lib");
        assert_eq!(clone_path_for(r"C:\src\lib.git\", true), "lib");
        assert_eq!(clone_path_for(r"lib\.git", false), r"lib\");
    }
}
