//! Parsing the arguments every command shares.

use crate::help;
use crate::message::Shortlog;
use crate::util::*;

#[derive(Default, Clone)]
pub struct Args {
    pub all: bool,
    pub upstream: String,
    pub rebuilt_commit: String,
    pub branch: String,
    pub message: String,
    pub message_template: String,
    /// --shortlog: a commit limit or all commits in {shortlog}.
    pub shortlog: Option<Shortlog>,
    pub exec: String,
    pub paths: Vec<String>,
    pub flags: Vec<String>,
}

impl Args {
    pub fn has_flag(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }

    /// Ends the command unless it got no --all and from <min> to <max> paths;
    /// with the wrong number, after printing how to call it.
    pub fn require(&self, usage: &str, command: &str, min: usize, max: usize) -> Res<()> {
        if self.all {
            return die(format!("{command} takes no --all"));
        }
        if self.paths.len() < min || self.paths.len() > max {
            eprint_text(usage);
            return Err(Fail::Hard);
        }
        Ok(())
    }

    /// -m names one splice's commit.
    pub fn require_one_splice_for_message(&self) -> Res<()> {
        if !self.message.is_empty() && (self.all || self.paths.len() > 1) {
            return die(Status::new("-m names one splice's commit")
                .hint("name one path, not several or --all"));
        }
        Ok(())
    }

    /// --track tracks the branch --branch names.
    pub fn require_branch_for_track(&self) -> Res<()> {
        if self.has_flag("--track") && self.has_flag("--no-track") {
            return die(
                Status::new("--track and --no-track contradict each other").hint("give one")
            );
        }
        if self.has_flag("--track") && self.branch.is_empty() {
            return die(
                Status::new("--track tracks the branch --branch names").hint("add --branch <name>")
            );
        }
        Ok(())
    }
}

/// Parses a command's options from their headings in its full reference.
pub fn parse_command_args(usage: &str, argv: &[String]) -> Res<Args> {
    let allowed = help::options(usage)
        .iter()
        .flat_map(|heading| heading.split_whitespace())
        .filter(|word| word.starts_with('-') && *word != "--all")
        .collect::<Vec<_>>()
        .join(" ");
    parse_args(usage, &allowed, argv)
}

/// Parses the arguments of a command. <allowed> names the options it takes,
/// e.g. "--merge -m". --help prints <usage> and ends the command, -h its
/// summary.
/// Everything after `--` is a path.
pub fn parse_args(usage: &str, allowed: &str, argv: &[String]) -> Res<Args> {
    use clap::{builder::NonEmptyStringValueParser, Arg, ArgAction, Command};

    let allowed: Vec<_> = allowed.split_whitespace().collect();
    let values = [
        "--upstream",
        "--rebuilt-commit",
        "--branch",
        "--message-template",
        "--shortlog",
        "--exec",
        "-m",
    ];
    let name = usage
        .lines()
        .nth(1)
        .and_then(|line| line.split_whitespace().next())
        .unwrap_or("git-splice");
    let mut command = Command::new("git-splice")
        .bin_name(name.replacen("git-splice-", "git splice ", 1))
        .no_binary_name(true)
        .override_help(usage.to_string())
        .disable_help_flag(true)
        .arg(
            Arg::new("-h")
                .short('h')
                .action(ArgAction::SetTrue)
                .overrides_with("-h"),
        )
        .arg(
            Arg::new("--help")
                .long("help")
                .action(ArgAction::SetTrue)
                .overrides_with("--help"),
        )
        .arg(
            Arg::new("--all")
                .long("all")
                .action(ArgAction::SetTrue)
                .overrides_with("--all"),
        )
        .arg(Arg::new("paths").num_args(0..));
    for option in &allowed {
        let mut arg = Arg::new(option.to_string());
        if *option == "-m" {
            arg = arg
                .short('m')
                .long("message")
                .action(ArgAction::Append)
                .allow_hyphen_values(true);
        } else {
            arg = arg.long(option.trim_start_matches("--").to_string());
            if !["--exec", "--shortlog"].contains(option) {
                arg = arg.overrides_with(option.to_string());
            }
        }
        arg = if values.contains(option) {
            arg.value_parser(NonEmptyStringValueParser::new())
                .value_name("VALUE")
        } else {
            arg.action(ArgAction::SetTrue)
        };
        command = command.arg(arg);
    }
    let mut matches = command.try_get_matches_from(argv).map_err(|error| {
        let _ = error.print();
        Fail::Code(error.exit_code())
    })?;
    if matches.get_flag("-h") {
        say(help::concise(usage).trim_end_matches('\n'));
        std::process::exit(0);
    }
    if matches.get_flag("--help") {
        say(usage.trim_end_matches('\n'));
        std::process::exit(0);
    }
    let mut take = |name: &str| {
        matches
            .try_remove_one::<String>(name)
            .ok()
            .flatten()
            .unwrap_or_default()
    };
    let mut args = Args {
        upstream: take("--upstream"),
        rebuilt_commit: take("--rebuilt-commit"),
        branch: take("--branch"),
        message_template: take("--message-template"),
        exec: take("--exec"),
        ..Args::default()
    };
    let shortlog = take("--shortlog");
    if !shortlog.is_empty() {
        args.shortlog = Some(match shortlog.as_str() {
            "all" => Shortlog::All,
            value => match value.parse() {
                Ok(limit) if value.bytes().all(|b| b.is_ascii_digit()) && limit < i32::MAX as usize => Shortlog::Limit(limit),
                _ => return die("--shortlog needs a number of commits or all, e.g. --shortlog=50 or --shortlog=all"),
            },
        });
    }
    args.all = matches.get_flag("--all");
    args.paths = matches
        .remove_many::<String>("paths")
        .map(Iterator::collect)
        .unwrap_or_default();
    args.message = matches
        .try_remove_many::<String>("-m")
        .ok()
        .flatten()
        .map(|messages| messages.collect::<Vec<_>>().join("\n\n"))
        .unwrap_or_default();
    args.flags = allowed
        .iter()
        .filter(|option| !values.contains(option) && matches.get_flag(option))
        .map(|option| option.to_string())
        .collect();
    if !args.message.is_empty() && !args.message_template.is_empty() {
        return die(
            Status::new("-m and --message-template both give the message").hint("give one"),
        );
    }
    if args.shortlog.is_some() && args.message_template.is_empty() {
        return die(Status::new(
            "--shortlog limits {shortlog} in the template --message-template gives",
        )
        .hint("add --message-template <template>"));
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(argv: &[&str]) -> Res<Args> {
        let argv = argv.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        parse_args(
            include_str!("usage/pull.txt"),
            "--upstream --rebuilt-commit --branch --message-template --exec -m",
            &argv,
        )
    }

    #[test]
    fn option_looking_values_need_equals_except_commit_messages() {
        for option in [
            "--upstream",
            "--rebuilt-commit",
            "--branch",
            "--message-template",
            "--exec",
        ] {
            assert!(parse(&[option, "--all", "vendor/a"]).is_err(), "{option}");
            let explicit = format!("{option}=--all");
            assert!(parse(&[&explicit, "vendor/a"]).is_ok(), "{explicit}");
        }
        assert_eq!(
            parse(&["-m", "--all", "vendor/a"]).unwrap().message,
            "--all"
        );
        assert_eq!(
            parse(&["--exec=-x foo", "vendor/a"]).unwrap().exec,
            "-x foo"
        );
    }

    #[test]
    fn repeated_values_keep_the_last_but_messages_append_and_exec_cannot_repeat() {
        let args = parse(&[
            "--branch=first",
            "--branch",
            "last",
            "-mone",
            "--message",
            "two",
        ])
        .unwrap();
        assert_eq!(args.branch, "last");
        assert_eq!(args.message, "one\n\ntwo");
        assert!(parse(&["--exec", "first", "--exec", "second"]).is_err());
    }

    #[test]
    fn help_after_the_option_terminator_is_a_path() {
        assert_eq!(
            parse(&["--", "--help", "-h"]).unwrap().paths,
            ["--help", "-h"]
        );
    }
}
