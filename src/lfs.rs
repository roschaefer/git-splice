//! Which LFS server holds an upstream's Git LFS content. Git LFS picks it
//! from the monorepo it runs in: the monorepo's own lfs.url and lfs.pushurl
//! win over the server it derives from the upstream's URL, and it reads
//! .lfsconfig only at the top of the monorepo, never in a splice's folder.

use crate::util::*;

/// Whether a .gitattributes in <commit> stores files in Git LFS.
pub fn uses_lfs(commit: &str) -> bool {
    git(&[
        "grep",
        "--quiet",
        "--fixed-strings",
        "filter=lfs",
        commit,
        "--",
        ":(glob)**/.gitattributes",
    ])
    .q()
    .ok()
}

/// Whether Git LFS's pre-push hook would upload the content of any file
/// on a push of <commit> to <url>, where the upstream has <fetched_ref>.
/// Git LFS answers itself: it uploads every LFS pointer in the pushed
/// commits, whatever the .gitattributes say. Without Git LFS no hook
/// uploads anything. None when Git LFS can't answer.
pub fn pushes_lfs_files(url: &str, commit: &str, fetched_ref: &str) -> Option<bool> {
    let upstream_has = git(&["rev-parse", "--verify", "--quiet", fetched_ref])
        .q()
        .out()
        .unwrap_or_else(|| "0".repeat(commit.len()));
    let planned = git(&[
        "-c",
        "lfs.locksverify=false",
        "lfs",
        "pre-push",
        "--dry-run",
        url,
    ])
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

/// The first setting that names an LFS server, lfs.url or lfs.pushurl,
/// in the Git config that `git config <source>` reads, includes followed
/// as Git LFS follows them.
fn server_key(source: &[&str]) -> Option<String> {
    let mut args = vec!["config", "--includes"];
    args.extend_from_slice(source);
    args.extend_from_slice(&["-z", "--name-only", "--get-regexp", r"^lfs\.(push)?url$"]);
    git(&args)
        .q()
        .bytes()
        .and_then(|keys| nul_fields(&keys).into_iter().next())
}

/// The first setting the monorepo's Git LFS reads that names an LFS
/// server: Git config of any scope, else the monorepo's .lfsconfig. Git
/// LFS reads .lfsconfig from the working tree, else from the index.
pub fn monorepo_lfs_server() -> Option<String> {
    let lfsconfig = if std::path::Path::new(".lfsconfig").exists() {
        ["--file", ".lfsconfig"]
    } else {
        ["--blob", ":.lfsconfig"]
    };
    server_key(&[]).or_else(|| server_key(&lfsconfig))
}

/// The lfs.url and lfs.pushurl that the upstream's .lfsconfig in <commit>
/// names, as "key=value", to hand to Git LFS as they are: Git LFS reads
/// .lfsconfig only at the top of the repository it runs in, so in the
/// monorepo never the upstream's. None when Git can't read it.
pub fn upstream_lfs_settings(commit: &str) -> Option<Vec<String>> {
    let blob = format!("{commit}:.lfsconfig");
    if !git(&["cat-file", "-e", &blob]).q().ok() {
        return Some(Vec::new());
    }
    let listing = git(&["config", "--blob", &blob, "-z", "--list"])
        .q()
        .bytes()?;
    Some(
        nul_fields(&listing)
            .into_iter()
            .filter_map(|setting| {
                let (key, value) = setting.split_once('\n')?;
                matches!(key, "lfs.url" | "lfs.pushurl").then(|| format!("{key}={value}"))
            })
            .collect(),
    )
}
