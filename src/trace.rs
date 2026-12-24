//! GIT_SPLICE_TRACE: what a command computes and what it takes from the
//! rebuild cache, a line each, read like Git reads GIT_TRACE.

use crate::util::*;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

const VARIABLE: &str = "GIT_SPLICE_TRACE";

#[derive(Debug, PartialEq)]
enum Destination {
    Off,
    Fd(i32),
    File(String),
    Unknown,
}

/// Where Git's GIT_TRACE would write for <value>: nowhere for "", "0" or
/// "false"; stderr for "1", "2" or "true"; file descriptors 3 to 9; a file
/// at an absolute path, appended to.
fn destination(value: &str) -> Destination {
    if value.is_empty() || value == "0" || value.eq_ignore_ascii_case("false") {
        return Destination::Off;
    }
    if value == "1" || value.eq_ignore_ascii_case("true") {
        return Destination::Fd(2);
    }
    if let [digit @ b'2'..=b'9'] = value.as_bytes() {
        return Destination::Fd(i32::from(digit - b'0'));
    }
    if std::path::Path::new(value).is_absolute() {
        return Destination::File(value.to_string());
    }
    Destination::Unknown
}

enum Sink {
    Stderr,
    File(File),
}

fn open() -> Option<Sink> {
    let value = std::env::var(VARIABLE).ok()?;
    match destination(&value) {
        Destination::Off => None,
        Destination::Fd(2) => Some(Sink::Stderr),
        Destination::Fd(fd) => from_fd(fd),
        Destination::File(path) => match OpenOptions::new().append(true).create(true).open(&path) {
            Ok(file) => Some(Sink::File(file)),
            Err(error) => {
                log_warn(format!("could not open '{path}' for tracing: {error}"));
                None
            }
        },
        Destination::Unknown => {
            log_warn(
                Status::new(format!("unknown trace value for '{VARIABLE}': {value}")).hint(
                    format!(
                        "to trace into a file, set {VARIABLE} to an absolute path (starting with /)"
                    ),
                ),
            );
            None
        }
    }
}

#[cfg(unix)]
extern "C" {
    fn dup(fd: i32) -> i32;
}

/// A file of our own for file descriptor <fd>, which whoever started us owns.
#[cfg(unix)]
fn from_fd(fd: i32) -> Option<Sink> {
    use std::os::fd::FromRawFd;
    // SAFETY: dup fails for a closed descriptor; a new one is ours to own.
    let own = unsafe { dup(fd) };
    if own < 0 {
        log_warn(format!(
            "could not trace into file descriptor {fd}: not open"
        ));
        return None;
    }
    // SAFETY: <own> is a descriptor no one else owns.
    Some(Sink::File(unsafe { File::from_raw_fd(own) }))
}

#[cfg(not(unix))]
fn from_fd(fd: i32) -> Option<Sink> {
    log_warn(format!(
        "{VARIABLE}={fd}: file descriptors aren't supported here; set it to 1 or an absolute path"
    ));
    None
}

fn sink() -> &'static Mutex<Option<Sink>> {
    static SINK: OnceLock<Mutex<Option<Sink>>> = OnceLock::new();
    SINK.get_or_init(|| Mutex::new(open()))
}

/// Writes the line <line> makes, if GIT_SPLICE_TRACE is set; <line> isn't
/// called otherwise.
pub(crate) fn trace(line: impl FnOnce() -> String) {
    let Ok(mut sink) = sink().lock() else { return };
    let Some(sink) = sink.as_mut() else { return };
    // One write per line, as Git does, so lines of processes tracing into
    // the same file don't mix.
    let bytes = format!("splice: {}\n", line()).into_bytes();
    let _ = match sink {
        Sink::Stderr => std::io::stderr().write_all(&bytes),
        Sink::File(file) => file.write_all(&bytes),
    };
}

/// What a line is about: the <kind> of splice <path> at <at>.
pub(crate) fn subject(kind: &str, path: &str, at: &str, without_synced: bool) -> String {
    let without = if without_synced {
        " without the synced commit"
    } else {
        ""
    };
    format!("{kind} {path} at {}{without}", rev(at))
}

/// <rev> for a trace line: a commit id short, as in "1234567^1".
fn rev(rev: &str) -> String {
    match rev.find(|c: char| !c.is_ascii_hexdigit()) {
        Some(end) if end < 40 => rev.to_string(),
        Some(end) => format!("{}{}", short(&rev[..end]), &rev[end..]),
        None if rev.len() >= 40 => short(rev).to_string(),
        None => rev.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_mean_what_they_mean_for_git_trace() {
        for off in ["", "0", "false", "FALSE"] {
            assert_eq!(destination(off), Destination::Off, "{off:?}");
        }
        for stderr in ["1", "2", "true", "True"] {
            assert_eq!(destination(stderr), Destination::Fd(2), "{stderr:?}");
        }
        assert_eq!(destination("3"), Destination::Fd(3));
        assert_eq!(destination("9"), Destination::Fd(9));
        assert_eq!(destination("10"), Destination::Unknown);
        assert_eq!(destination("trace.log"), Destination::Unknown);
        assert_eq!(destination("yes"), Destination::Unknown);
        #[cfg(unix)]
        assert_eq!(
            destination("/tmp/trace.log"),
            Destination::File("/tmp/trace.log".into())
        );
    }

    #[test]
    fn revisions_show_commit_ids_short() {
        let id = "1234567890123456789012345678901234567890";
        assert_eq!(rev(id), "1234567");
        assert_eq!(rev(&format!("{id}^1")), "1234567^1");
        assert_eq!(rev("HEAD"), "HEAD");
        assert_eq!(rev("abc"), "abc");
    }
}
