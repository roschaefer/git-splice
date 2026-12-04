//! Which LFS server holds an upstream's Git LFS content.

use crate::util::*;

/// <url> as Git LFS takes it: Git LFS reads a local path as the name of a
/// remote, so a path becomes a file:// URL, relative to <current_dir>. A
/// path is what Git takes for one: no scheme, and no colon before the first
/// slash unless it's a drive letter, which Git knows only on <windows>.
fn lfs_url(url: &str, current_dir: &str, windows: bool) -> String {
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

/// The LFS server Git LFS derives from <url>, a URL as lfs_url gives it:
/// <url>[.git]/info/lfs for HTTP, else <url> itself.
fn lfs_endpoint(url: &str) -> String {
    let lower = url.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return url.to_string();
    }
    let url = url.trim_end_matches('/');
    if url.ends_with(".git") {
        format!("{url}/info/lfs")
    } else {
        format!("{url}.git/info/lfs")
    }
}

/// The LFS server of upstream <url> at <commit>: the lfs.url of its
/// .lfsconfig, else the one Git LFS derives from <url>. Git LFS itself
/// would read lfs.url from the monorepo, whose own server that is, and
/// reads .lfsconfig only at the top of the repository it runs in.
pub fn upstream_lfs_endpoint(url: &str, commit: &str) -> String {
    git(&[
        "config",
        "--blob",
        &format!("{commit}:.lfsconfig"),
        "--get",
        "lfs.url",
    ])
    .q()
    .out()
    .filter(|endpoint| !endpoint.is_empty())
    .unwrap_or_else(|| {
        let current_dir = std::env::current_dir().unwrap_or_default();
        lfs_endpoint(&lfs_url(url, &current_dir.to_string_lossy(), cfg!(windows)))
    })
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

    #[test]
    fn derives_the_lfs_server_as_git_lfs_does() {
        for (url, expected) in [
            (
                "https://example.com/up.git",
                "https://example.com/up.git/info/lfs",
            ),
            (
                "https://example.com/up.git/",
                "https://example.com/up.git/info/lfs",
            ),
            (
                "https://example.com/up",
                "https://example.com/up.git/info/lfs",
            ),
            (
                "HTTP://example.com/up",
                "HTTP://example.com/up.git/info/lfs",
            ),
            (
                "ssh://git@example.com/up.git",
                "ssh://git@example.com/up.git",
            ),
            ("git@example.com:up.git", "git@example.com:up.git"),
            ("file:///srv/up.git", "file:///srv/up.git"),
        ] {
            assert_eq!(lfs_endpoint(url), expected, "{url:?}");
        }
    }
}
