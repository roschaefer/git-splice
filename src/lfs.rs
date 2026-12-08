//! Which LFS server holds an upstream's Git LFS content. Git LFS picks it
//! from the monorepo it runs in: the monorepo's own lfs.url and lfs.pushurl
//! win over the server it derives from the upstream's URL, and it reads
//! .lfsconfig only at the top of the monorepo, never in a splice's folder.

use crate::util::*;

/// The settings that name an LFS server.
const SERVER_KEYS: [&str; 2] = ["lfs.url", "lfs.pushurl"];

/// Whether Git LFS's pre-push hook would upload the content of any file
/// on a push of <commit> to <url>, where the upstream has <fetched_ref>.
/// Git LFS answers itself: it uploads every LFS pointer in the pushed
/// commits, whatever the .gitattributes say. Without Git LFS no hook
/// uploads anything; where Git LFS can't answer, it might.
pub fn pushes_lfs_files(url: &str, commit: &str, fetched_ref: &str) -> bool {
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
        Some(planned) => planned.lines().any(|line| line.starts_with("push ")),
        None => git(&["lfs", "version"]).q().ok(),
    }
}

/// The (key, value) settings of SERVER_KEYS in `git config -z` output.
fn server_settings(listing: &[u8]) -> Vec<(String, String)> {
    nul_fields(listing)
        .iter()
        .filter_map(|entry| server_setting(entry))
        .collect()
}

/// The (key, value) of one "key\nvalue" entry, if its key is in SERVER_KEYS.
fn server_setting(entry: &str) -> Option<(String, String)> {
    let (key, value) = entry.split_once('\n')?;
    let key = key.to_ascii_lowercase();
    SERVER_KEYS
        .contains(&key.as_str())
        .then(|| (key, value.to_string()))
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

/// The first setting the monorepo's Git LFS reads that names an LFS
/// server: Git config of any scope, else the monorepo's .lfsconfig. Git
/// LFS reads .lfsconfig from the working tree, else from the index.
pub fn monorepo_lfs_server() -> Option<String> {
    let pattern = SERVER_KEYS
        .map(|key| format!("^{}$", key.replace('.', "\\.")))
        .join("|");
    let listing = git(&["config", "-z", "--get-regexp", &pattern])
        .q()
        .bytes()
        .unwrap_or_default();
    if let Some((key, _)) = server_settings(&listing).into_iter().next() {
        return Some(key);
    }
    let lfsconfig = std::fs::read(".lfsconfig")
        .ok()
        .or_else(|| git(&["cat-file", "blob", ":.lfsconfig"]).q().bytes())?;
    let (key, _) = lfsconfig_servers(lfsconfig)?.into_iter().next()?;
    Some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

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
