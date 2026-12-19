//! git splice key.

use crate::args::parse_command_args;
use crate::context::ExecutionContext;
use crate::repo::*;
use crate::util::*;

pub const USAGE: &str = include_str!("usage/key.txt");

/// Where the files backend keeps the reflog of <reference>.
fn log_file(reference: &str) -> Res<std::path::PathBuf> {
    match git(&["rev-parse", "--git-path", &format!("logs/{reference}")]).out() {
        Some(path) => Ok(path.trim().into()),
        None => die(format!("couldn't find the reflog of {reference}")),
    }
}

/// Moves the reflog files that exist; reftable keeps no such files.
fn move_log_files(
    logs: &[(std::path::PathBuf, std::path::PathBuf)],
    old: &str,
) -> Res<Vec<(std::path::PathBuf, std::path::PathBuf)>> {
    let mut moved = Vec::new();
    for (from, to) in logs {
        if !from.is_file() {
            continue;
        }
        let result = match to.parent() {
            Some(dir) => std::fs::create_dir_all(dir).and_then(|()| std::fs::rename(from, to)),
            None => std::fs::rename(from, to),
        };
        if let Err(error) = result {
            for (back_from, back_to) in moved.iter().rev() {
                let _ = std::fs::rename(back_to, back_from);
            }
            return die(format!(
                "couldn't move the reflogs of key '{old}': {}: {error}",
                from.display()
            ));
        }
        moved.push((from.clone(), to.clone()));
    }
    Ok(moved)
}

/// Renames upstream key <old> of splice <path> to <new>: its refs, in one
/// transaction, then its entry in the repository's config. Under the lock that
/// recording a key takes, so neither picks a key the other is taking.
fn rename_upstream_key(repo: &mut Repo, path: &str, old: &str, new: &str) -> Res<()> {
    if !valid_upstream_key(new) {
        return die(Status::new(format!("'{new}' isn't a valid key")).hint("use lower-case letters, digits, '.', '_' and '-', at most 64, starting and ending with a letter or digit"));
    }
    let _lock = repo.lock_upstream_keys()?;
    repo.reread_upstream_keys()?;
    // Another command may have renamed it since this one read the config.
    if repo.url_for_key(old).is_none() {
        return die(Status::new(format!("key '{old}' is gone"))
            .hint("run it again:")
            .command(
                cmd(["git", "splice", "key"])
                    .args(repo.upstream_words(path))
                    .operands([path, new]),
            ));
    }
    if repo.key_taken(new)? {
        return die(Status::new(format!("key '{new}' is taken"))
            .hint("to list the keys:")
            .command(cmd([
                "git",
                "config",
                "--local",
                "--get-regexp",
                r"^splice\.",
            ])));
    }
    let Some(refs) = git(&[
        "for-each-ref",
        "--format=%(refname) %(objectname)",
        &format!("refs/splices/{old}/"),
    ])
    .out() else {
        return die(format!("couldn't move the refs of key '{old}'"));
    };
    let mut moves = String::new();
    let mut logs = Vec::new();
    for line in refs.lines() {
        if let Some((reference, object)) = line.split_once(' ') {
            let rest = reference
                .strip_prefix(&format!("refs/splices/{old}/"))
                .unwrap_or(reference);
            let renamed = format!("refs/splices/{new}/{rest}");
            moves.push_str(&format!("create {renamed} {object}\n"));
            moves.push_str(&format!("delete {reference} {object}\n"));
            logs.push((log_file(reference)?, log_file(&renamed)?));
        }
    }
    // The files backend keeps a ref's reflog in a file the delete removes,
    // so move it first, as `git branch -m` does; the create then appends.
    let moved = move_log_files(&logs, old)?;
    if !git(&["update-ref", "-m", "git splice key: renamed", "--stdin"])
        .input(moves)
        .ok()
    {
        for (from, to) in moved.iter().rev() {
            let _ = std::fs::rename(to, from);
        }
        return die(format!("couldn't move the refs of key '{old}'"));
    }
    if !git(&[
        "config",
        "--local",
        "--rename-section",
        &format!("splice.{old}"),
        &format!("splice.{new}"),
    ])
    .ok()
    {
        return die(Status::new(format!("moved the refs to refs/splices/{new}/, but couldn't rename splice.{old} in the repository's config")).hint("rename it by hand:").command(cmd(["git", "config", "--local", "--rename-section", &format!("splice.{old}"), &format!("splice.{new}")])));
    }
    // In every upstream branch tracked on a monorepo branch.
    let tracked = git(&["config", "--local", "--get-regexp", r"^branch\..*\.splice$"])
        .q()
        .out()
        .unwrap_or_default();
    for line in tracked.lines() {
        let Some((name, value)) = line.split_once(' ') else {
            continue;
        };
        let Some(branch) = value.strip_prefix(&format!("{old}:")) else {
            continue;
        };
        let renamed = format!("{new}:{branch}");
        if !git(&[
            "config",
            "--local",
            "--fixed-value",
            "--replace-all",
            name,
            &renamed,
            value,
        ])
        .ok()
        {
            return die(
                Status::new(format!("couldn't rename key '{old}' in {name}"))
                    .hint("rename it by hand:")
                    .command(cmd([
                        "git",
                        "config",
                        "--local",
                        "--fixed-value",
                        "--replace-all",
                        name,
                        &renamed,
                        value,
                    ])),
            );
        }
    }
    Ok(())
}

pub fn run(context: &mut ExecutionContext, argv: &[String]) -> Res<i32> {
    let args = parse_command_args(USAGE, argv)?;
    args.require(USAGE, "key", 1, 2)?;
    let path = normalize_path(&args.paths[0]);
    let new = args.paths.get(1).cloned().unwrap_or_default();
    let upstream = args.upstream.clone();
    let mut repo = Repo::new(context, args);
    repo.open()?;
    repo.require_splice(&path)?;
    repo.use_upstreams(&upstream, std::slice::from_ref(&path))?;
    let key = repo.key_of(&path);
    if key.is_empty() {
        return die(Status::new(format!("{path}: its upstream has no key yet"))
            .hint("to record one:")
            .command(cmd(["git", "splice", "fetch"]).operands([&path])));
    }
    if new.is_empty() {
        say(&key);
    } else if new == key {
        log_ok(format!("{path}: key is '{key}' already"));
    } else {
        rename_upstream_key(&mut repo, &path, &key, &new)?;
        log_ok(format!("{path}: renamed key '{key}' to '{new}'"));
    }
    Ok(0)
}
