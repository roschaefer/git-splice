//! Logging, failures and running git.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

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

fn column_after(text: &str, mut column: usize) -> usize {
    use unicode_width::UnicodeWidthStr;
    for (line_index, line) in text.split('\n').enumerate() {
        if line_index > 0 {
            column = 0;
        }
        for (tab_index, part) in line.split('\t').enumerate() {
            if tab_index > 0 {
                column += 8 - column % 8;
            }
            column += part.width();
        }
    }
    column
}

/// Where <text> has a space outside 'quotes', read as a shell reads them,
/// except that an apostrophe between letters, as in "isn't", opens none.
fn unquoted_spaces(text: &str) -> Vec<usize> {
    let mut spaces = Vec::new();
    let mut quoted = false;
    let mut previous = ' ';
    let mut chars = text.char_indices().peekable();
    while let Some((at, mut c)) = chars.next() {
        let next = chars.peek().map_or(' ', |&(_, next)| next);
        match c {
            '\'' if quoted => quoted = false,
            '\'' if !(previous.is_alphanumeric() && next.is_alphanumeric()) => quoted = true,
            '\\' if !quoted => c = chars.next().map_or(c, |(_, escaped)| escaped),
            ' ' if !quoted => spaces.push(at),
            _ => {}
        }
        previous = c;
    }
    spaces
}

/// A message is a fact, then a hint after " -- ". The hint goes on lines of
/// its own, broken at spaces to fit 72 columns, but never inside 'quotes' or
/// in a command: from an unquoted git to the end of the hint.
pub fn status_message(marker: &str, message: impl AsRef<str>) -> String {
    let message = message.as_ref();
    let spaces = unquoted_spaces(message);
    let Some(&fact_end) = spaces.iter().find(|&&at| message[at..].starts_with(" -- ")) else {
        return format!("{marker:5}{message}");
    };
    let hint_start = fact_end + " -- ".len();
    let hint = &message[hint_start..];
    let mut output = format!("{marker:5}{}\n     ", &message[..fact_end]);
    let mut breaks = Vec::new();
    if !hint.starts_with("git ") {
        for at in spaces.iter().filter_map(|&at| at.checked_sub(hint_start)) {
            breaks.push(at);
            if hint[at + 1..].starts_with("git ") {
                break;
            }
        }
    }
    let mut column = 5;
    let mut word_start = 0;
    for at in breaks.into_iter().chain([hint.len()]) {
        let word = &hint[word_start..at];
        if word_start > 0 {
            let first_line = word.split('\n').next().unwrap_or_default();
            if column > 5 && column_after(first_line, column + 1) > 72 {
                output.push_str("\n     ");
                column = 5;
            } else {
                output.push(' ');
                column += 1;
            }
        }
        output.push_str(word);
        column = column_after(word, column);
        word_start = at + 1;
    }
    output
}

pub fn log_ok(message: impl AsRef<str>) {
    say(status_message("ok", message));
}

pub fn log_step(message: impl AsRef<str>) {
    say(status_message("===", message));
}

pub fn log_warn(message: impl AsRef<str>) {
    eprint_line(&status_message("??", message));
}

pub fn log_err(message: impl AsRef<str>) {
    eprint_line(&status_message("!!", message));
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
}

pub fn git(args: &[&str]) -> Git {
    let mut command = Command::new("git");
    command.args(args);
    Git {
        command,
        input: None,
        quiet: QUIET.load(Ordering::Relaxed),
    }
}

impl Git {
    pub fn env(mut self, key: &str, value: impl AsRef<std::ffi::OsStr>) -> Self {
        self.command.env(key, value);
        self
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

    fn capture(mut self) -> Option<(ExitStatus, Vec<u8>)> {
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

/// A path as a command's last argument: quoted for the shell, after `--`
/// when it would read as an option.
pub fn shell_path(path: &str) -> String {
    shell_args(&[path])
}

/// A command's last arguments: quoted for the shell, after `--` when one
/// of them would read as an option.
pub fn shell_args(args: &[&str]) -> String {
    let quoted: Vec<String> = args.iter().map(|arg| shell_quote(arg)).collect();
    if args.iter().any(|arg| arg.starts_with('-')) {
        format!("-- {}", quoted.join(" "))
    } else {
        quoted.join(" ")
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
    fn status_puts_the_hint_after_the_first_unquoted_separator_on_a_line_of_its_own() {
        assert_eq!(
            status_message("!!", "vendor/a: conflict -- resolve it -- or give up"),
            "!!   vendor/a: conflict\n     resolve it -- or give up"
        );
        let fact = "vendor/a: upstream 'a -- b' has no branch";
        assert_eq!(status_message("!!", fact), format!("!!   {fact}"));
        let long = "x ".repeat(50);
        assert_eq!(status_message("ok", &long), format!("ok   {long}"));
    }

    #[test]
    fn status_wraps_the_hint_between_words_at_72_columns() {
        assert_eq!(
            status_message("!!", "vendor/a: conflict -- resolve it, then 'git commit' (or 'git cherry-pick --abort' to give up)"),
            "!!   vendor/a: conflict\n     resolve it, then 'git commit' (or 'git cherry-pick --abort' to give\n     up)"
        );
        let word = "x".repeat(80);
        assert_eq!(
            status_message("ok", format!("fact -- {word} next")),
            format!("ok   fact\n     {word}\n     next")
        );
    }

    #[test]
    fn status_never_breaks_inside_quotes_and_keeps_their_spaces_and_newlines() {
        let subject = "word ".repeat(16);
        let template = shell_quote(&format!("{subject} it's  {{command}}\n\n  body"));
        assert_eq!(
            status_message(
                "!!",
                format!("fact -- use --message-template {template} next")
            ),
            format!("!!   fact\n     use --message-template\n     {template} next")
        );
    }

    #[test]
    fn status_reads_a_quoted_path_inside_a_quoted_command_as_a_shell_would() {
        assert_eq!(
            status_message("??", "vendor/a;b: run 'git splice pull --bump 'vendor/a;b'' first -- that records it"),
            "??   vendor/a;b: run 'git splice pull --bump 'vendor/a;b'' first\n     that records it"
        );
    }

    #[test]
    fn status_reads_an_apostrophe_inside_a_word_as_no_quote() {
        assert_eq!(
            status_message("??", format!("fact -- it isn't {} there", "y".repeat(60))),
            format!("??   fact\n     it isn't\n     {} there", "y".repeat(60))
        );
    }

    #[test]
    fn status_keeps_a_command_from_an_unquoted_git_to_the_end_of_the_hint_whole() {
        let command = "git config --file vendor/pkg-b/.splice --unset upstream.origin.default-pin";
        assert_eq!(
            status_message("!!", format!("fact -- to follow a branch again: {command}")),
            format!("!!   fact\n     to follow a branch again:\n     {command}")
        );
        assert_eq!(
            status_message("!!", format!("fact -- {command}")),
            format!("!!   fact\n     {command}")
        );
    }

    #[test]
    fn status_wraps_by_terminal_columns_for_wide_and_combining_characters() {
        let prefix = "x".repeat(34);
        let wide = "漢".repeat(18);
        assert_eq!(
            status_message("ok", format!("fact -- {prefix} {wide}")),
            format!("ok   fact\n     {prefix}\n     {wide}")
        );
        let prefix = "x".repeat(35);
        let combining = "e\u{301}".repeat(30);
        assert_eq!(
            status_message("ok", format!("fact -- {prefix} {combining} end")),
            format!("ok   fact\n     {prefix} {combining}\n     end")
        );
    }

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
    fn shell_path_quotes_the_path_and_puts_dash_dash_before_one_that_reads_as_an_option() {
        assert_eq!(shell_path("vendor/a"), "vendor/a");
        assert_eq!(shell_path("vendor/a;b"), "'vendor/a;b'");
        assert_eq!(shell_path("-a"), "-- -a");
        assert_eq!(shell_path("-a b"), "-- '-a b'");
    }

    #[test]
    fn shell_args_puts_dash_dash_before_all_of_them_when_any_reads_as_an_option() {
        assert_eq!(shell_args(&["url", "vendor/a"]), "url vendor/a");
        assert_eq!(shell_args(&["url", "-a"]), "-- url -a");
        assert_eq!(shell_args(&["-a", "url b"]), "-- -a 'url b'");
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
