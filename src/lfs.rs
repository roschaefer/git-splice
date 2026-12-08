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
/// The dry run contacts no LFS server: Git LFS would verify locks on
/// <server>, and an lfs.<server>.locksverify of true wins over
/// lfs.locksverify.
pub fn pushes_lfs_files(url: &str, commit: &str, fetched_ref: &str, server: &str) -> Option<bool> {
    let upstream_has = git(&["rev-parse", "--verify", "--quiet", fetched_ref])
        .q()
        .out()
        .unwrap_or_else(|| "0".repeat(commit.len()));
    let no_lock_check = format!("lfs.{server}.locksverify=false");
    let planned = git(&[
        "-c",
        "lfs.locksverify=false",
        "-c",
        &no_lock_check,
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

/// The setting Git LFS uploads to the LFS server of.
pub struct ServerSetting {
    /// lfs.url or lfs.pushurl, and where it is set, for a message:
    /// "lfs.url in .git/config".
    pub name: String,
    /// The server's URL.
    pub url: String,
}

/// A setting that names an LFS server: key, value, and where it is set.
struct Setting {
    key: String,
    value: String,
    place: String,
}

/// The settings that name an LFS server, lfs.url and lfs.pushurl, in the
/// Git config that `git config <source>` reads, includes followed as Git
/// LFS follows them, in the order Git reads them.
fn server_settings(source: &[&str]) -> Vec<Setting> {
    let mut args = vec!["config", "--includes"];
    args.extend_from_slice(source);
    args.extend_from_slice(&["-z", "--show-origin", "--get-regexp", r"^lfs\.(push)?url$"]);
    let listing = git(&args).q().bytes().unwrap_or_default();
    nul_fields(&listing)
        .chunks_exact(2)
        .filter_map(|record| {
            let (key, value) = record[1].split_once('\n')?;
            Some(Setting {
                key: key.to_string(),
                value: value.to_string(),
                place: origin_place(&record[0]),
            })
        })
        .collect()
}

/// Where `git config --show-origin` says a setting is set, for a message.
fn origin_place(origin: &str) -> String {
    if origin == "command line:" {
        return "on the command line".to_string();
    }
    let place = origin
        .strip_prefix("file:")
        .or_else(|| origin.strip_prefix("blob::"))
        .or_else(|| origin.strip_prefix("blob:"))
        .unwrap_or(origin);
    format!("in {place}")
}

/// The setting the monorepo's Git LFS uploads to the server of. Git LFS
/// reads lfs.pushurl before lfs.url, and of each the last value in Git
/// config, of any scope, before one in the monorepo's .lfsconfig. It
/// reads .lfsconfig from the working tree, else from the index, else from
/// HEAD.
pub fn monorepo_lfs_server() -> Option<ServerSetting> {
    let lfsconfig: [&str; 2] = if std::path::Path::new(".lfsconfig").exists() {
        ["--file", ".lfsconfig"]
    } else if git(&["cat-file", "-e", ":.lfsconfig"]).q().ok() {
        ["--blob", ":.lfsconfig"]
    } else {
        ["--blob", "HEAD:.lfsconfig"]
    };
    let config = server_settings(&[]);
    let lfsconfig = server_settings(&lfsconfig);
    let last = |settings: &[Setting], key: &str| {
        settings
            .iter()
            .rev()
            .find(|setting| setting.key == key)
            .map(|setting| ServerSetting {
                name: format!("{} {}", setting.key, setting.place),
                url: setting.value.clone(),
            })
    };
    ["lfs.pushurl", "lfs.url"]
        .iter()
        .find_map(|key| last(&config, key).or_else(|| last(&lfsconfig, key)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_where_a_setting_is_set() {
        assert_eq!(origin_place("file:.git/config"), "in .git/config");
        assert_eq!(
            origin_place("file:/home/u/.gitconfig"),
            "in /home/u/.gitconfig"
        );
        assert_eq!(origin_place("command line:"), "on the command line");
        assert_eq!(origin_place("blob::.lfsconfig"), "in .lfsconfig");
        assert_eq!(origin_place("blob:HEAD:.lfsconfig"), "in HEAD:.lfsconfig");
    }
}
