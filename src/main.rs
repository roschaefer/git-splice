//! git splice -- keep folders of a monorepo in sync with their own upstream
//! repositories, in both directions.
//!
//! A splice is a folder with a committed .splice file that names its upstream
//! URL and the upstream commit it last matched. Every splice syncs with the
//! upstream branch named like the monorepo's current branch. See
//! docs/07-design/README.md.

use git_splice::args::parse_command_args;
use git_splice::context::ExecutionContext;
use git_splice::repo::Repo;
use git_splice::util::*;
use git_splice::{clone, diff, fetch, init, key, log, merge, pull, push, status};
use std::process::ExitCode;

const USAGE: &str = include_str!("usage/top.txt");
const USAGE_REBUILD: &str = include_str!("usage/rebuild.txt");
const USAGE_BOUNDARY: &str = include_str!("usage/boundary.txt");

/// Git 2.40 is the oldest version the tests run against.
fn require_git_version() -> Res<()> {
    let Some(version) = git(&["--version"]).out() else {
        return die("git-splice needs Git, and `git --version` didn't work");
    };
    let numbers = version.strip_prefix("git version ").unwrap_or("");
    let mut numbers = numbers.split('.').map(|n| n.parse::<u32>().unwrap_or(0));
    let major = numbers.next().unwrap_or(0);
    let minor = numbers.next().unwrap_or(0);
    if major < 2 || (major == 2 && minor < 40) {
        return die(format!("git-splice requires Git >= 2.40 (found {version})"));
    }
    Ok(())
}

fn run_rebuild(context: &mut ExecutionContext, argv: &[String]) -> Res<i32> {
    let args = parse_command_args(USAGE_REBUILD, argv)?;
    args.require(USAGE_REBUILD, "rebuild", 1, 1)?;
    let path = normalize_path(&args.paths[0]);
    let mut repo = Repo::new(context, args);
    repo.open()?;
    repo.require_splice(&path)?;
    match repo.rebuild_splice(&path, "HEAD")? {
        Some(rebuilt) => {
            say(rebuilt);
            Ok(0)
        }
        None => die(Status::new(format!("{path}: has no content yet")).hint("nothing to rebuild")),
    }
}

fn run_boundary(context: &mut ExecutionContext, argv: &[String]) -> Res<i32> {
    let args = parse_command_args(USAGE_BOUNDARY, argv)?;
    args.require(USAGE_BOUNDARY, "boundary", 1, 1)?;
    let path = normalize_path(&args.paths[0]);
    let mut repo = Repo::new(context, args);
    repo.open()?;
    repo.require_splice(&path)?;
    if let Some(start) = repo.splice_start(&path, "HEAD")? {
        say(start);
    }
    Ok(0)
}

fn dispatch(argv: &[String]) -> Res<i32> {
    require_git_version()?;
    let Some(command) = argv.first() else {
        return Ok(git(&["help", "git-splice"]).run());
    };
    let rest = &argv[1..];
    let context = &mut ExecutionContext::new();
    let result = match command.as_str() {
        "-h" | "--help" => {
            say(USAGE.trim_end_matches('\n'));
            Ok(0)
        }
        "--version" => {
            say(format!("git splice version {}", env!("CARGO_PKG_VERSION")));
            Ok(0)
        }
        "status" => status::run(context, rest),
        "diff" => diff::run(context, rest),
        "log" => log::run(context, rest),
        "key" => key::run(context, rest),
        "clone" => clone::run(context, rest),
        "init" => init::run(context, rest),
        "push" => push::run(context, rest),
        "fetch" => fetch::run(context, rest),
        "merge" => merge::run(context, rest),
        "pull" => pull::run(context, rest),
        "rebuild" => run_rebuild(context, rest),
        "boundary" => run_boundary(context, rest),
        _ => {
            log_err(format!("unknown command: {command}"));
            eprint_text(USAGE);
            Ok(1)
        }
    };
    let left_out = context.left_out();
    // status shows them as rows of their own.
    if !left_out.is_empty() && command != "status" {
        log_err(format!("Failed: {}", left_out.join(" ")));
    }
    result.map(|code| context.exit_code(code))
}

fn main() -> ExitCode {
    let Some(argv) = std::env::args_os()
        .skip(1)
        .map(|arg| arg.into_string().ok())
        .collect::<Option<Vec<String>>>()
    else {
        log_err("arguments must be valid UTF-8");
        return ExitCode::FAILURE;
    };
    let code = dispatch(&argv).unwrap_or_else(|fail| match fail {
        Fail::Code(code) => code,
        _ => 1,
    });
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
