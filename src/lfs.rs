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

/// Where `git config --show-origin` says a setting comes from, for a message.
fn origin_place(origin: &str) -> String {
    match origin.strip_prefix("file:") {
        Some(file) => format!("in {file}"),
        None if origin == "command line:" => "on the command line".to_string(),
        None => format!("in {origin}"),
    }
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

/// The first setting the monorepo's Git LFS reads that names an LFS server,
/// and where it comes from: Git config of any scope, else the monorepo's
/// .lfsconfig. Git LFS reads .lfsconfig from the working tree, else from
/// the index.
pub fn monorepo_lfs_server() -> Option<String> {
    let pattern = SERVER_KEYS
        .map(|key| format!("^{}$", key.replace('.', "\\.")))
        .join("|");
    let listing = git(&["config", "-z", "--show-origin", "--get-regexp", &pattern])
        .q()
        .bytes()
        .unwrap_or_default();
    let fields = nul_fields(&listing);
    let configured = fields.chunks_exact(2).find_map(|record| {
        let (key, _) = server_setting(&record[1])?;
        Some(format!("{key} {}", origin_place(&record[0])))
    });
    if configured.is_some() {
        return configured;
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
    fn names_where_a_setting_comes_from() {
        assert_eq!(origin_place("file:.git/config"), "in .git/config");
        assert_eq!(
            origin_place("file:/home/u/.gitconfig"),
            "in /home/u/.gitconfig"
        );
        assert_eq!(origin_place("command line:"), "on the command line");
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
