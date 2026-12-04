//! Which LFS server holds an upstream's Git LFS content. Git LFS picks it
//! from the monorepo it runs in: the monorepo's own lfs.url and lfs.pushurl
//! win over the server it derives from the upstream's URL, and it reads
//! .lfsconfig only at the top of the monorepo, never in a splice's folder.

use crate::util::*;

/// The settings that name an LFS server.
const SERVER_KEYS: [&str; 2] = ["lfs.url", "lfs.pushurl"];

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

/// The (key, value) settings of SERVER_KEYS in `git config -z` output.
fn server_settings(listing: &[u8]) -> Vec<(String, String)> {
    nul_fields(listing)
        .iter()
        .filter_map(|entry| {
            let (key, value) = entry.split_once('\n')?;
            let key = key.to_ascii_lowercase();
            SERVER_KEYS
                .contains(&key.as_str())
                .then(|| (key, value.to_string()))
        })
        .collect()
}

/// The settings of an .lfsconfig with content <config> that name an LFS
/// server. None when Git can't read it.
fn lfsconfig_servers(config: Vec<u8>) -> Option<Vec<(String, String)>> {
    git(&["config", "--file", "-", "-z", "--list"])
        .q()
        .input(config)
        .bytes()
        .map(|listing| server_settings(&listing))
}

/// The first setting of the monorepo's, in its Git config or its .lfsconfig,
/// that names an LFS server. Git LFS reads .lfsconfig from the working tree,
/// else from the index.
pub fn monorepo_lfs_server() -> Option<String> {
    let pattern = SERVER_KEYS
        .map(|key| format!("^{}$", key.replace('.', "\\.")))
        .join("|");
    let configured = git(&["config", "-z", "--get-regexp", &pattern])
        .q()
        .bytes()
        .map(|listing| server_settings(&listing))
        .unwrap_or_default();
    if let Some((key, _)) = configured.into_iter().next() {
        return Some(key);
    }
    let lfsconfig = std::fs::read(".lfsconfig")
        .ok()
        .or_else(|| git(&["cat-file", "blob", ":.lfsconfig"]).q().bytes())?;
    let (key, _) = lfsconfig_servers(lfsconfig)?.into_iter().next()?;
    Some(format!("{key} in .lfsconfig"))
}

/// The settings of the upstream's .lfsconfig in <commit> that name its LFS
/// server, to hand to Git LFS as they are. Err says what's wrong when Git
/// can't read it.
pub fn upstream_lfs_servers(commit: &str) -> Result<Vec<(String, String)>, String> {
    let Some(config) = git(&["cat-file", "blob", &format!("{commit}:.lfsconfig")])
        .q()
        .bytes()
    else {
        return Ok(Vec::new());
    };
    lfsconfig_servers(config)
        .ok_or_else(|| format!("Git can't read the .lfsconfig of {}", short(commit)))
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
    fn keeps_only_the_settings_that_name_an_lfs_server() {
        let listing = b"lfs.url\nhttps://lfs.example.com/up\0lfs.locksverify\nfalse\0LFS.PushUrl\nhttps://push.example.com/up\0";
        assert_eq!(
            server_settings(listing),
            vec![
                (
                    "lfs.url".to_string(),
                    "https://lfs.example.com/up".to_string()
                ),
                (
                    "lfs.pushurl".to_string(),
                    "https://push.example.com/up".to_string()
                ),
            ]
        );
    }
}
