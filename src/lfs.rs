//! Which LFS server holds an upstream's Git LFS content. Git LFS picks it
//! from the monorepo it runs in: the monorepo's own lfs.url and lfs.pushurl
//! win over the server it derives from the upstream's URL, and it reads
//! .lfsconfig only at the top of the monorepo, never in a splice's folder.

use crate::util::*;

/// Whether Git LFS's pre-push hook would upload the content of any file
/// on a push of <commit> to <url>, where the upstream has <fetched_ref>.
/// Git LFS answers itself: it uploads every LFS pointer in the pushed
/// commits, whatever the .gitattributes say. Without Git LFS no hook
/// uploads anything. None when Git LFS can't answer.
///
/// The dry run contacts no LFS server: Git LFS verifies locks on the
/// server it would push to even where no file needs uploading, and an
/// lfs.<server>.locksverify of true wins over lfs.locksverify, so the lock
/// check is turned off for each of <servers>.
pub fn pushes_lfs_files(
    url: &str,
    commit: &str,
    fetched_ref: &str,
    servers: &[&str],
) -> Option<bool> {
    let upstream_has = git(&["rev-parse", "--verify", "--quiet", fetched_ref])
        .q()
        .out()
        .unwrap_or_else(|| "0".repeat(commit.len()));
    let no_lock_checks: Vec<String> = servers
        .iter()
        .map(|server| format!("lfs.{server}.locksverify=false"))
        .collect();
    let mut args = vec!["-c", "lfs.locksverify=false"];
    for no_lock_check in &no_lock_checks {
        args.extend(["-c", no_lock_check]);
    }
    args.extend(["lfs", "pre-push", "--dry-run", url]);
    let planned = git(&args)
        .q()
        .input(format!(
            "{commit} {commit} refs/heads/pushed {upstream_has}\n"
        ))
        .out();
    match planned {
        Some(planned) => Some(planned.lines().any(|line| line.starts_with("push "))),
        None if !git(&["lfs", "version"]).q().ok() => Some(false),
        None => None,
    }
}

/// The settings that name an LFS server, lfs.url and lfs.pushurl, as key
/// and URL, in the Git config that `git config <source>` reads, includes
/// followed as Git LFS follows them.
fn server_settings(source: &[&str]) -> Vec<(String, String)> {
    let mut args = vec!["config", "--includes"];
    args.extend_from_slice(source);
    args.extend_from_slice(&["-z", "--get-regexp", r"^lfs\.(push)?url$"]);
    let listing = git(&args).q().bytes().unwrap_or_default();
    nul_fields(&listing)
        .into_iter()
        .filter_map(|setting| {
            let (key, value) = setting.split_once('\n')?;
            Some((key.to_string(), value.to_string()))
        })
        .collect()
}

/// The settings the monorepo's Git LFS reads that name an LFS server, as
/// key and URL: Git config of any scope first, then the monorepo's
/// .lfsconfig. Git LFS reads .lfsconfig from the working tree, else from
/// the index.
pub fn monorepo_lfs_servers() -> Vec<(String, String)> {
    let lfsconfig = if std::path::Path::new(".lfsconfig").exists() {
        ["--file", ".lfsconfig"]
    } else {
        ["--blob", ":.lfsconfig"]
    };
    let mut settings = server_settings(&[]);
    settings.extend(server_settings(&lfsconfig));
    settings
}
