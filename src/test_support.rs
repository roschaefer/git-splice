//! Fixtures for the unit tests: a repository of their own for each test,
//! and splices mounted in it. Compiled for `cargo test` only.

use crate::util::Temp;
use std::process::{Command, Output};

const CHILD_TEST: &str = "GIT_SPLICE_REPOSITORY_TEST";
const PARENT_PID: &str = "GIT_SPLICE_TEST_PARENT_PID";

/// Mounts splice vendor/a, with a file, in a commit of its own, and
/// returns that commit.
pub fn mount_splice() -> String {
    std::fs::create_dir_all("vendor/a").unwrap();
    std::fs::write(
        "vendor/a/.splice",
        "[splice]\n id = test\n[upstream \"origin\"]\n url = ../upstream.git\n",
    )
    .unwrap();
    std::fs::write("vendor/a/file", "one").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "mount"]);
    git(&["rev-parse", "HEAD"])
}

/// Splice vendor/a with vendor/a/b inside, both mounted in commit
/// "mount"; then "change b" changes b.
pub fn mount_nested_splices() {
    for (dir, id) in [("vendor/a", "a"), ("vendor/a/b", "b")] {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            format!("{dir}/.splice"),
            format!("[splice]\n id = {id}\n[upstream \"origin\"]\n url = ../{id}.git\n"),
        )
        .unwrap();
        std::fs::write(format!("{dir}/file"), "one").unwrap();
    }
    git(&["add", "."]);
    git(&["commit", "-qm", "mount"]);
    std::fs::write("vendor/a/b/file", "two").unwrap();
    git(&["commit", "-qam", "change b"]);
}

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
                "test_support::tests::repository_fixture_discards_inherited_git_overrides",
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
                "test_support::tests::repository_fixture_propagates_assertion_failures",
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
