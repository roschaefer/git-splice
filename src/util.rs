//! Logging, failures and running git.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

use crate::fixed::{commits_altered, is_fixed};

/// How a step failed, after it printed why.
#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// Fails this splice's step: the command goes on with the next splice.
    Soft,
    /// Soft, with the message it printed, for a caller that ran the step
    /// quietly and gives the message itself.
    Said(String),
    /// Soft, as a synced commit isn't available locally: a fetch gets it.
    Unfetched,
    /// Ends the command.
    Hard,
    /// A git command the step ran exited with this status.
    Code(i32),
}

pub type Res<T> = Result<T, Fail>;

/// Ends the command with a message.
pub fn die<T>(message: impl AsRef<str>) -> Res<T> {
    log_err(message);
    Err(Fail::Hard)
}

/// Fails this splice's step with a message.
pub fn fail<T>(message: impl AsRef<str>) -> Res<T> {
    log_err(&message);
    Err(Fail::Said(message.as_ref().to_string()))
}

/// Keeps a failure from ending the command: the caller decides what it means.
pub fn contained<T>(result: Res<T>) -> Res<T> {
    result.map_err(|fail| match fail {
        Fail::Hard => Fail::Soft,
        other => other,
    })
}

/// Stderr of everything is off while set: the command's own messages and git's.
static QUIET: AtomicBool = AtomicBool::new(false);

/// Runs `step` without any message on stderr.
pub fn quietly<T>(step: impl FnOnce() -> T) -> T {
    // Quiet steps nest, e.g. the rebuild of a splice inside another's.
    let before = QUIET.swap(true, Ordering::Relaxed);
    let result = step();
    QUIET.store(before, Ordering::Relaxed);
    result
}

fn eprint_line(line: &str) {
    if !QUIET.load(Ordering::Relaxed) {
        let _ = writeln!(std::io::stderr(), "{line}");
    }
}

/// Prints to stdout. A reader that's gone, e.g. a pager that was quit, isn't an
/// error here: the git commands that write to it next end on it.
pub fn say(line: impl AsRef<str>) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{}", line.as_ref());
    let _ = out.flush();
}

pub fn log_ok(message: impl AsRef<str>) {
    say(format!("ok   {}", message.as_ref()));
}

pub fn log_step(message: impl AsRef<str>) {
    say(format!("===  {}", message.as_ref()));
}

pub fn log_warn(message: impl AsRef<str>) {
    eprint_line(&format!("??   {}", message.as_ref()));
}

pub fn log_err(message: impl AsRef<str>) {
    eprint_line(&format!("!!   {}", message.as_ref()));
}

/// Prints text to stderr as it is.
pub fn eprint_text(text: &str) {
    if !QUIET.load(Ordering::Relaxed) {
        let _ = write!(std::io::stderr(), "{text}");
    }
}

/// The status a shell would report: 128 + the signal that ended a command.
pub fn status_code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status.code().unwrap_or(1)
}

/// A git command to run.
pub struct Git {
    command: Command,
    input: Option<Vec<u8>>,
    quiet: bool,
    cached: bool,
}

pub fn git(args: &[&str]) -> Git {
    let mut command = Command::new("git");
    command.args(args);
    Git {
        command,
        input: None,
        quiet: QUIET.load(Ordering::Relaxed),
        cached: false,
    }
}

/// A command's arguments, in the directory it ran in.
type CacheKey = (PathBuf, Vec<OsString>);

/// A command's status and stdout.
type Answer = (ExitStatus, Vec<u8>);

/// The answer of each successful cached command.
static CACHE: LazyLock<Mutex<HashMap<CacheKey, Answer>>> = LazyLock::new(Default::default);

impl Git {
    pub fn env(mut self, key: &str, value: impl AsRef<std::ffi::OsStr>) -> Self {
        self.command.env(key, value);
        self
    }

    /// Answers from an earlier run with the same arguments in the same
    /// directory, if that succeeded. Only for a command whose answer can't
    /// change while git-splice runs: one about objects named by their ids,
    /// not about refs, the index or the worktree. A failure isn't kept: an
    /// object missing now can be written later. Nothing is kept where Git
    /// reads commits other than as they were made; see [`crate::fixed`].
    pub fn cached(mut self) -> Self {
        self.cached = true;
        self
    }

    /// [`Git::cached`] if each of <revs> is fixed: an object id, or its first
    /// parent (<id>^1), not a name such as HEAD that can point elsewhere later.
    pub fn cached_if_ids(self, revs: &[&str]) -> Self {
        if revs.iter().all(|rev| is_fixed(rev)) {
            self.cached()
        } else {
            self
        }
    }

    fn cache_key(&self) -> Option<CacheKey> {
        let plain = self.cached && self.input.is_none() && self.command.get_envs().next().is_none();
        (plain && !commits_altered()).then(|| {
            (
                std::env::current_dir().unwrap_or_default(),
                self.command.get_args().map(OsString::from).collect(),
            )
        })
    }

    pub fn input(mut self, input: impl Into<Vec<u8>>) -> Self {
        self.input = Some(input.into());
        self
    }

    /// Sends stderr nowhere.
    pub fn q(mut self) -> Self {
        self.quiet = true;
        self
    }

    fn stderr(&self) -> Stdio {
        if self.quiet {
            Stdio::null()
        } else {
            Stdio::inherit()
        }
    }

    fn capture(self) -> Option<(ExitStatus, Vec<u8>)> {
        let Some(key) = self.cache_key() else {
            return self.spawn_and_capture();
        };
        if let Some(answer) = CACHE.lock().unwrap().get(&key) {
            return Some(answer.clone());
        }
        let answer = self.spawn_and_capture()?;
        if answer.0.success() {
            CACHE.lock().unwrap().insert(key, answer.clone());
        }
        Some(answer)
    }

    fn spawn_and_capture(mut self) -> Option<(ExitStatus, Vec<u8>)> {
        let stderr = self.stderr();
        self.command.stdout(Stdio::piped()).stderr(stderr);
        self.command.stdin(if self.input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        let mut child = self.command.spawn().ok()?;
        let writer = self.input.take().and_then(|input| {
            let mut stdin = child.stdin.take()?;
            Some(std::thread::spawn(move || {
                let _ = stdin.write_all(&input);
            }))
        });
        let output = child.wait_with_output().ok()?;
        if let Some(writer) = writer {
            let _ = writer.join();
        }
        Some((output.status, output.stdout))
    }

    /// Its stdout as it is, if it succeeds.
    pub fn bytes(self) -> Option<Vec<u8>> {
        let (status, stdout) = self.capture()?;
        status.success().then_some(stdout)
    }

    /// Its stdout without trailing newlines, if it succeeds.
    pub fn out(self) -> Option<String> {
        self.bytes().map(|stdout| text(&stdout))
    }

    /// Its stdout without trailing newlines, whether it succeeds or not.
    pub fn out_anyway(self) -> String {
        self.capture()
            .map(|(_, stdout)| text(&stdout))
            .unwrap_or_default()
    }

    /// Its stdout as it is and its status, whether it succeeds or not.
    pub fn bytes_and_status(self) -> Option<(ExitStatus, Vec<u8>)> {
        self.capture()
    }

    /// Whether it succeeds, its stdout gone.
    pub fn ok(mut self) -> bool {
        if self.cached {
            return self.bytes().is_some();
        }
        let stderr = self.stderr();
        self.command.stdout(Stdio::null()).stderr(stderr);
        self.capture_status().is_some_and(|status| status.success())
    }

    fn capture_status(mut self) -> Option<ExitStatus> {
        self.command.stdin(if self.input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        let mut child = self.command.spawn().ok()?;
        if let Some(input) = self.input.take() {
            let mut stdin = child.stdin.take()?;
            let _ = stdin.write_all(&input);
        }
        child.wait().ok()
    }

    /// Its status, with stdout and stderr where ours go.
    pub fn run(mut self) -> i32 {
        let stderr = self.stderr();
        self.command.stderr(stderr);
        self.capture_status().map_or(1, status_code)
    }

    /// Its stderr without trailing newlines.
    pub fn err_text(mut self) -> String {
        self.command.stdin(Stdio::null()).stdout(Stdio::null());
        self.command
            .output()
            .map(|output| text(&output.stderr))
            .unwrap_or_default()
    }

    /// The command itself, to spawn with pipes.
    pub fn into_command(self) -> Command {
        self.command
    }
}

/// A path git printed, if it's valid UTF-8, as every path is on Windows.
pub fn path_from_output(mut bytes: Vec<u8>) -> Result<PathBuf, String> {
    while bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    String::from_utf8(bytes)
        .map(PathBuf::from)
        .map_err(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

/// `$(...)`: text without trailing newlines.
pub fn text(bytes: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(bytes).into_owned();
    while text.ends_with('\n') {
        text.pop();
    }
    text
}

/// Fields of output separated by NUL, without the empty one after the last.
pub fn nul_fields(bytes: &[u8]) -> Vec<String> {
    let mut fields: Vec<String> = bytes
        .split(|&byte| byte == 0)
        .map(|field| String::from_utf8_lossy(field).into_owned())
        .collect();
    if fields.last().is_some_and(String::is_empty) {
        fields.pop();
    }
    fields
}

/// A path for a temporary file or folder, removed when it's dropped. Nothing
/// is there yet: it is inside a folder only this process created, so no other
/// user can have put a file or a symbolic link there first.
pub struct Temp {
    _folder: tempfile::TempDir,
    pub path: PathBuf,
}

impl Temp {
    pub fn new() -> Res<Temp> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("git-splice-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        match builder.tempdir() {
            Ok(folder) => Ok(Temp {
                path: folder.path().join("tmp"),
                _folder: folder,
            }),
            Err(e) => die(format!("can't create a temporary folder: {e}")),
        }
    }

    pub fn str(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }
}

/// The first 7 characters: a short commit id.
pub fn short(id: &str) -> &str {
    id.char_indices().nth(7).map_or(id, |(end, _)| &id[..end])
}

/// A count of commits as a message says it: "1 commit", "2 commits".
pub fn commits(n: &str) -> String {
    let plural = if n == "1" { "" } else { "s" };
    format!("{n} commit{plural}")
}

/// One shell word for a ready-to-run command we print: as it is if it only
/// has characters no shell treats specially, else single-quoted.
pub fn shell_quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_./:@%+=,-".contains(c));
    if plain {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// Names for a message: 'a', 'a' and 'b', or 'a', 'b' and 'c'.
pub fn join_names(names: &[String]) -> String {
    let mut out = String::new();
    for (i, name) in names.iter().enumerate() {
        if i == 0 {
            out.push_str(&format!("'{name}'"));
        } else if i + 1 == names.len() {
            out.push_str(&format!(" and '{name}'"));
        } else {
            out.push_str(&format!(", '{name}'"));
        }
    }
    out
}

/// The refs <url> advertises besides HEAD, e.g. refs/heads/main and
/// refs/tags/v1, without the peeled ^{} lines; None if it can't be reached.
pub fn advertised_refs(url: &str) -> Option<Vec<String>> {
    let listing = git(&["ls-remote", "--", url]).out()?;
    Some(
        listing
            .lines()
            .filter_map(|line| line.split_once('\t').map(|(_, name)| name))
            .filter(|name| *name != "HEAD" && !name.ends_with("^{}"))
            .map(str::to_string)
            .collect(),
    )
}

/// "<url> has no branches, but <the first of refs>", and how many more.
pub fn no_branches_but(url: &str, refs: &[String]) -> String {
    let first = refs.first().map(String::as_str).unwrap_or_default();
    match refs.len() {
        0 | 1 => format!("{url} has no branches, but {first}"),
        2 => format!("{url} has no branches, but {first} and 1 more ref"),
        n => format!("{url} has no branches, but {first} and {} more refs", n - 1),
    }
}

/// The path without a leading "./" and trailing slashes, as splice paths are
/// compared and stored.
pub fn normalize_path(path: &str) -> String {
    let path = path.strip_prefix("./").unwrap_or(path);
    path.trim_end_matches('/').to_string()
}

/// Stdout and stderr of a git command in the order it wrote them, without
/// trailing newlines, and whether it succeeded.
pub fn git_merged_output(args: &[&str]) -> (bool, String) {
    let run = || -> std::io::Result<(bool, Vec<u8>)> {
        // One pipe for both, as `2>&1` would give. The Command, and with it
        // its write ends, is gone after spawn, so the read ends with git.
        let (mut reader, writer) = std::io::pipe()?;
        let mut child = Command::new("git")
            .args(args)
            .stdin(Stdio::null())
            .stdout(writer.try_clone()?)
            .stderr(writer)
            .spawn()?;
        let mut output = Vec::new();
        reader.read_to_end(&mut output)?;
        Ok((child.wait()?.success(), output))
    };
    match run() {
        Ok((ok, output)) => (ok, text(&output)),
        Err(error) => (false, error.to_string()),
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn commits_counts_one_commit_and_any_other_number_of_commits() {
        assert_eq!(super::commits("0"), "0 commits");
        assert_eq!(super::commits("1"), "1 commit");
        assert_eq!(super::commits("2"), "2 commits");
    }

    #[test]
    fn quietly_nests_and_stays_quiet_until_the_outer_step_ends() {
        let inner_ended = quietly(|| {
            quietly(|| ());
            QUIET.load(Ordering::Relaxed)
        });
        assert!(inner_ended);
        assert!(!QUIET.load(Ordering::Relaxed));
    }

    use super::*;

    #[cfg(unix)]
    #[test]
    fn temp_writes_only_in_a_folder_of_its_own_that_no_other_user_can_open() {
        use std::os::unix::fs::PermissionsExt;
        let temp = Temp::new().unwrap();
        assert!(!temp.path.exists());
        let folder = temp.path.parent().unwrap().to_path_buf();
        let mode = std::fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        std::fs::write(&temp.path, "content").unwrap();
        drop(temp);
        assert!(!folder.exists());
    }

    #[test]
    fn shell_quote_leaves_words_without_special_characters_as_they_are() {
        assert_eq!(shell_quote("vendor/lib-a"), "vendor/lib-a");
        assert_eq!(
            shell_quote("git@host:org/repo.git"),
            "git@host:org/repo.git"
        );
    }

    #[test]
    fn shell_quote_single_quotes_spaces_and_shell_characters() {
        assert_eq!(shell_quote("my lib"), "'my lib'");
        assert_eq!(shell_quote("a;rm -rf"), "'a;rm -rf'");
        assert_eq!(shell_quote("$HOME"), "'$HOME'");
    }

    #[test]
    fn no_branches_but_names_the_first_ref_and_counts_the_others() {
        let refs = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(
            no_branches_but("u", &refs(&["refs/tags/v1"])),
            "u has no branches, but refs/tags/v1"
        );
        assert_eq!(
            no_branches_but("u", &refs(&["refs/tags/v1", "refs/tags/v2"])),
            "u has no branches, but refs/tags/v1 and 1 more ref"
        );
        assert_eq!(
            no_branches_but(
                "u",
                &refs(&["refs/tags/v1", "refs/tags/v2", "refs/notes/x"])
            ),
            "u has no branches, but refs/tags/v1 and 2 more refs"
        );
    }

    #[test]
    fn shell_quote_closes_and_reopens_the_quotes_around_a_single_quote() {
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
    }

    #[test]
    fn shell_quote_turns_an_empty_word_into_empty_quotes_so_it_stays_an_argument() {
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn normalize_path_drops_a_leading_dot_slash_and_trailing_slashes() {
        assert_eq!(normalize_path("./vendor/a/"), "vendor/a");
        assert_eq!(normalize_path("vendor/a//"), "vendor/a");
        assert_eq!(normalize_path("vendor/a"), "vendor/a");
    }

    #[test]
    fn short_keeps_seven_characters_and_leaves_shorter_ids_whole() {
        assert_eq!(short("0123456789abcdef"), "0123456");
        assert_eq!(short("abc"), "abc");
    }

    #[test]
    fn join_names_quotes_each_name_and_puts_and_before_the_last() {
        let names = |list: &[&str]| list.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(join_names(&names(&[])), "");
        assert_eq!(join_names(&names(&["a"])), "'a'");
        assert_eq!(join_names(&names(&["a", "b"])), "'a' and 'b'");
        assert_eq!(join_names(&names(&["a", "b", "c"])), "'a', 'b' and 'c'");
    }
}

#[cfg(test)]
pub(crate) mod test_repo {
    use super::Temp;
    use std::process::{Command, Output};

    const CHILD_TEST: &str = "GIT_SPLICE_REPOSITORY_TEST";
    const PARENT_PID: &str = "GIT_SPLICE_TEST_PARENT_PID";

    fn isolated_test(name: &str) -> Output {
        let directory = Temp::new().unwrap();
        let home = directory.path.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", name, "--nocapture", "--test-threads=1"])
            .current_dir(&directory.path)
            .env(CHILD_TEST, name)
            .env(PARENT_PID, std::process::id().to_string())
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0");
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GIT_CONFIG_")
                && name != "GIT_CONFIG_GLOBAL"
                && name != "GIT_CONFIG_NOSYSTEM"
                || matches!(
                    name.as_ref(),
                    "GIT_DIR"
                        | "GIT_WORK_TREE"
                        | "GIT_COMMON_DIR"
                        | "GIT_INDEX_FILE"
                        | "GIT_OBJECT_DIRECTORY"
                        | "GIT_ALTERNATE_OBJECT_DIRECTORIES"
                        | "GIT_CONFIG"
                )
            {
                command.env_remove(key);
            }
        }
        command.output().unwrap()
    }

    static REPOSITORIES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    struct RestoreDirectory(std::path::PathBuf);

    impl Drop for RestoreDirectory {
        fn drop(&mut self) {
            std::env::set_current_dir(&self.0).unwrap();
        }
    }

    pub fn git(args: &[&str]) -> String {
        let output = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .trim_end()
            .to_string()
    }

    pub fn with_repository(test: impl FnOnce()) {
        let thread = std::thread::current();
        let name = thread
            .name()
            .expect("repository fixtures run on a named test thread");
        if std::env::var(CHILD_TEST).as_deref() == Ok(name) {
            // In the isolated test's own folder, which its parent removes.
            let number = REPOSITORIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let directory = std::env::current_dir()
                .unwrap()
                .join(format!("repository-{number}"));
            std::fs::create_dir(&directory).unwrap();
            let _restore = RestoreDirectory(std::env::current_dir().unwrap());
            std::env::set_current_dir(&directory).unwrap();
            git(&["init", "-q", "--initial-branch=main"]);
            git(&["config", "init.defaultBranch", "main"]);
            git(&["config", "user.name", "Test"]);
            git(&["config", "user.email", "test@example.com"]);
            test();
            return;
        }
        let output = isolated_test(name);
        print!("{}", String::from_utf8_lossy(&output.stdout));
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        assert!(
            output.status.success(),
            "isolated repository test {name} failed: {}",
            output.status
        );
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn repository_fixture_runs_in_its_own_process_and_home() {
            let original_directory = std::env::current_dir().unwrap();
            let original_home = std::env::var_os("HOME");
            with_repository(|| {
                let parent: u32 = std::env::var(PARENT_PID).unwrap().parse().unwrap();
                assert_ne!(std::process::id(), parent);
                let repository = std::env::current_dir().unwrap();
                let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap())
                    .canonicalize()
                    .unwrap();
                assert_eq!(repository.parent(), home.parent());
                assert_ne!(repository, home);
                assert_eq!(git(&["branch", "--show-current"]), "main");
                assert_eq!(git(&["config", "--get", "user.email"]), "test@example.com");
            });
            assert_eq!(std::env::current_dir().unwrap(), original_directory);
            assert_eq!(std::env::var_os("HOME"), original_home);
        }

        #[test]
        fn repository_fixture_discards_inherited_git_overrides() {
            const PROBE: &str = "GIT_SPLICE_CONFIG_PROBE";
            if std::env::var_os(PROBE).is_some() {
                with_repository(|| {
                    assert!(std::env::var_os("GIT_DIR").is_none());
                    assert!(std::env::var_os("GIT_INDEX_FILE").is_none());
                    assert!(std::env::var_os("GIT_CONFIG_COUNT").is_none());
                    assert!(std::env::var_os("GIT_CONFIG").is_none());
                    assert_eq!(std::env::var("GIT_CONFIG_GLOBAL").unwrap(), "/dev/null");
                    assert_eq!(std::env::var("GIT_CONFIG_NOSYSTEM").unwrap(), "1");
                    assert_eq!(git(&["config", "--get", "user.email"]), "test@example.com");
                });
                return;
            }
            let directory = Temp::new().unwrap();
            std::fs::create_dir_all(&directory.path).unwrap();
            let config = directory.path.join("inherited.config");
            let original_config = "[user]\n\temail = inherited@example.com\n";
            std::fs::write(&config, original_config).unwrap();
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "util::test_repo::tests::repository_fixture_discards_inherited_git_overrides",
                    "--nocapture",
                ])
                .env(PROBE, "1")
                .env("GIT_CONFIG", &config)
                .env("GIT_DIR", "/nonexistent/inherited-repository")
                .env("GIT_INDEX_FILE", "/nonexistent/inherited-index")
                .env("GIT_CONFIG_GLOBAL", "/nonexistent/inherited-config")
                .env("GIT_CONFIG_COUNT", "1")
                .env("GIT_CONFIG_KEY_0", "user.email")
                .env("GIT_CONFIG_VALUE_0", "inherited@example.com")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(std::fs::read_to_string(config).unwrap(), original_config);
        }

        #[test]
        fn repository_fixture_propagates_assertion_failures() {
            const PROBE: &str = "GIT_SPLICE_FAILURE_PROBE";
            if std::env::var_os(PROBE).is_some() {
                with_repository(|| panic!("intentional repository assertion failure"));
                return;
            }
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "util::test_repo::tests::repository_fixture_propagates_assertion_failures",
                    "--nocapture",
                ])
                .env(PROBE, "1")
                .output()
                .unwrap();
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr)
                .contains("intentional repository assertion failure"));
        }
    }
}

#[cfg(test)]
mod cache_tests {
    use super::git;
    use super::test_repo::{git as setup, with_repository};

    #[test]
    fn a_cached_command_answers_again_without_asking_git() {
        with_repository(|| {
            setup(&["config", "splice.test", "before"]);
            let read = || git(&["config", "--get", "splice.test"]).cached().out();
            assert_eq!(read().as_deref(), Some("before"));
            setup(&["config", "splice.test", "after"]);
            assert_eq!(read().as_deref(), Some("before"));
        });
    }

    #[test]
    fn nothing_is_cached_where_replace_refs_make_git_read_commits_otherwise() {
        with_repository(|| {
            setup(&["commit", "-q", "--allow-empty", "-m", "first"]);
            setup(&["commit", "-q", "--allow-empty", "-m", "second"]);
            setup(&["replace", "HEAD", "HEAD^1"]);
            setup(&["config", "splice.test", "before"]);
            let read = || git(&["config", "--get", "splice.test"]).cached().out();
            assert_eq!(read().as_deref(), Some("before"));
            setup(&["config", "splice.test", "after"]);
            assert_eq!(read().as_deref(), Some("after"));
        });
    }

    #[test]
    fn a_cached_command_that_failed_asks_git_again() {
        with_repository(|| {
            std::fs::write("file", "content").unwrap();
            let object = setup(&["hash-object", "file"]);
            let exists = || git(&["cat-file", "-e", &object]).cached().q().ok();
            assert!(!exists());
            setup(&["hash-object", "-w", "file"]);
            assert!(exists());
        });
    }

    #[test]
    fn a_command_about_a_name_like_head_is_not_cached() {
        with_repository(|| {
            setup(&["commit", "-q", "--allow-empty", "-m", "first"]);
            let head = || git(&["rev-parse", "HEAD"]).cached_if_ids(&["HEAD"]).out();
            let first = head();
            setup(&["commit", "-q", "--allow-empty", "-m", "second"]);
            assert_ne!(head(), first);
        });
    }

    #[test]
    fn a_command_about_an_object_id_or_its_first_parent_is_cached() {
        with_repository(|| {
            setup(&["commit", "-q", "--allow-empty", "-m", "first"]);
            setup(&["commit", "-q", "--allow-empty", "-m", "second"]);
            let id = setup(&["rev-parse", "HEAD"]);
            let parent = format!("{id}^1");
            let read = || {
                git(&["config", "--get", "splice.test"])
                    .cached_if_ids(&[&id, &parent])
                    .out()
            };
            setup(&["config", "splice.test", "before"]);
            assert_eq!(read().as_deref(), Some("before"));
            setup(&["config", "splice.test", "after"]);
            assert_eq!(read().as_deref(), Some("before"));
        });
    }

    #[test]
    fn a_command_with_its_own_environment_is_not_cached() {
        with_repository(|| {
            let read = |value: &str| {
                git(&["config", "--get", "splice.test"])
                    .env("GIT_CONFIG_COUNT", "1")
                    .env("GIT_CONFIG_KEY_0", "splice.test")
                    .env("GIT_CONFIG_VALUE_0", value)
                    .cached()
                    .out()
            };
            assert_eq!(read("one").as_deref(), Some("one"));
            assert_eq!(read("two").as_deref(), Some("two"));
        });
    }
}
