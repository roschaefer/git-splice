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

/// <url> as Git LFS takes it: Git LFS reads a local path as the name of a
/// remote, so a path becomes a file:// URL, relative to <current_dir>. A
/// path is what Git takes for one: no scheme, and no colon before the first
/// slash unless it's a drive letter, which Git knows only on <windows>.
pub fn lfs_url(url: &str, current_dir: &str, windows: bool) -> String {
    let drive = windows
        && url.len() >= 2
        && url.as_bytes()[0].is_ascii_alphabetic()
        && url.as_bytes()[1] == b':';
    let colon = url.find(':');
    let slash = url.find(['/', '\\']);
    let local = !url.contains("://")
        && (drive || colon.is_none() || slash.is_some_and(|slash| slash < colon.unwrap()));
    if !local {
        return url.to_string();
    }
    let absolute = url.starts_with('/') || drive || url.starts_with('\\');
    let path = if absolute {
        url.to_string()
    } else {
        format!("{}/{url}", current_dir.trim_end_matches(['/', '\\']))
    }
    .replace('\\', "/");
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_git_lfs_a_local_path_as_a_file_url() {
        for (url, windows, expected) in [
            ("../upstream", false, "file:///work/mono/../upstream"),
            ("upstream", false, "file:///work/mono/upstream"),
            ("/srv/upstream.git", false, "file:///srv/upstream.git"),
            ("./a:b", false, "file:///work/mono/./a:b"),
            ("C:\\repos\\upstream", true, "file:///C:/repos/upstream"),
            ("C:/repos/upstream", true, "file:///C:/repos/upstream"),
            ("g:team/up.git", true, "file:///g:team/up.git"),
            ("g:team/up.git", false, "g:team/up.git"),
            (
                "file:///srv/upstream.git",
                false,
                "file:///srv/upstream.git",
            ),
            (
                "https://example.com/up.git",
                true,
                "https://example.com/up.git",
            ),
            (
                "ssh://git@example.com/up.git",
                true,
                "ssh://git@example.com/up.git",
            ),
            ("git@example.com:up.git", true, "git@example.com:up.git"),
            ("example.com:path/up.git", false, "example.com:path/up.git"),
        ] {
            assert_eq!(
                lfs_url(url, "/work/mono/", windows),
                expected,
                "{url:?} on Windows: {windows}"
            );
        }
    }
}
