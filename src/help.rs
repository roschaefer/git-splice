//! The two forms of a command's help: `--help` prints its usage text, the
//! full reference; `-h` prints a summary, as Git does: the SYNOPSIS lines
//! as `usage:` lines, then each option with a one-line phrase.

/// Where the phrases start, as in Git's `-h`.
const PHRASE_COLUMN: usize = 26;

/// Each command's options, as its OPTIONS section heads them, with the
/// phrase `-h` prints for them. Like Git's option help: lowercase, no full
/// stop, one line.
const PHRASES: &[(&str, &[(&str, &str)])] = &[
    (
        "clone",
        &[
            (
                "--merge",
                "make differing files conflicts instead of refusing",
            ),
            (
                "--from-submodule",
                "turn the submodule at <path> into a splice",
            ),
            (
                "--recursive",
                "with --from-submodule, also convert nested submodules",
            ),
            ("-m <message>", "use <message> as the commit message"),
            (
                "--message-template <template>",
                "make the commit messages from <template>",
            ),
        ],
    ),
    (
        "diff",
        &[
            (
                "--upstream <name>",
                "compare with this upstream instead of the default one",
            ),
            ("--stat", "show a diffstat instead of the patch"),
        ],
    ),
    (
        "fetch",
        &[
            ("--upstream <name>", "fetch only this upstream"),
            (
                "--branch <name> --track",
                "track this upstream branch on the current branch",
            ),
            ("--no-track", "stop tracking an upstream branch"),
        ],
    ),
    (
        "init",
        &[
            ("-m <message>", "use <message> as the commit message"),
            (
                "--message-template <template>",
                "make the commit message from <template>",
            ),
        ],
    ),
    (
        "key",
        &[(
            "--upstream <name>",
            "the upstream whose key to print or rename",
        )],
    ),
    (
        "log",
        &[
            (
                "--upstream <name>",
                "compare with this upstream instead of the default one",
            ),
            ("--graph", "draw both sides as a graph"),
        ],
    ),
    (
        "merge",
        &[
            ("--all", "merge every splice"),
            (
                "--upstream <name>",
                "merge from this upstream instead of the default one",
            ),
            (
                "--branch <name>",
                "merge this upstream branch instead of the usual one",
            ),
            (
                "--track",
                "with --branch, track that branch on the current branch",
            ),
            (
                "--bump",
                "move the synced commit up even with nothing to merge",
            ),
            ("--rebase", "rebase instead of merging"),
            (
                "--no-fork-point",
                "merge from the merge base, not the fork point",
            ),
            (
                "--rebuilt-commit <commit>",
                "merge <commit>, made on top of the rebuild",
            ),
            ("-m <message>", "use <message> as the commit message"),
            (
                "--message-template <template>",
                "make the commit messages from <template>",
            ),
            (
                "--shortlog <n>",
                "list at most <n> commits in {shortlog}, or all",
            ),
        ],
    ),
    (
        "pull",
        &[
            ("--all", "pull every splice"),
            (
                "--upstream <name>",
                "pull from this upstream instead of the default one",
            ),
            (
                "--branch <name>",
                "pull this upstream branch instead of the usual one",
            ),
            (
                "--track",
                "with --branch, track that branch on the current branch",
            ),
            (
                "--bump",
                "move the synced commit up even with nothing to pull",
            ),
            ("--rebase", "rebase instead of merging"),
            (
                "--no-fork-point",
                "merge from the merge base, not the fork point",
            ),
            ("-m <message>", "use <message> as the commit message"),
            (
                "--message-template <template>",
                "make the commit messages from <template>",
            ),
            (
                "--shortlog <n>",
                "list at most <n> commits in {shortlog}, or all",
            ),
            ("--recursive", "also pull the splices inside each splice"),
            ("--exec <command>", "run <command> at each checkpoint"),
        ],
    ),
    (
        "push",
        &[
            ("--all", "push every splice"),
            (
                "--upstream <name>",
                "push to this upstream instead of the default one",
            ),
            (
                "--branch <name>",
                "push to this upstream branch, for this push only",
            ),
            (
                "--track",
                "with --branch, track that branch on the current branch",
            ),
            ("--force", "overwrite the upstream branch"),
            (
                "--force-if-includes",
                "overwrite only pushes this branch includes",
            ),
            (
                "--rebuilt-commit <commit>",
                "push <commit> instead of the rebuild",
            ),
            ("--exec <command>", "run <command> at each checkpoint"),
        ],
    ),
    (
        "status",
        &[(
            "--upstream <name>",
            "compare with this upstream instead of the default one",
        )],
    ),
];

/// The summary `-h` prints for the command whose usage text is <usage>.
pub fn concise(usage: &str) -> String {
    let name = usage
        .lines()
        .skip_while(|line| *line != "NAME")
        .nth(1)
        .and_then(|line| line.split_whitespace().next())
        .unwrap_or("git-splice");
    let command = name.replacen("git-splice-", "git splice ", 1);
    let mut out = String::new();
    for (index, line) in section(usage, "SYNOPSIS").iter().enumerate() {
        let prefix = if index == 0 { "usage: " } else { "   or: " };
        out.push_str(&format!("{prefix}{}\n", line.trim_start()));
    }
    let phrases = phrases(name.trim_start_matches("git-splice-"));
    if !phrases.is_empty() {
        out.push('\n');
    }
    for (option, phrase) in phrases {
        out.push_str(&option_line(option, phrase));
    }
    out.push_str(&format!(
        "\n'{command} --help' prints the full reference.\n"
    ));
    out
}

fn phrases(command: &str) -> &'static [(&'static str, &'static str)] {
    PHRASES
        .iter()
        .find(|(name, _)| *name == command)
        .map_or(&[], |(_, phrases)| phrases)
}

/// <option> and its <phrase> as Git's `-h` lays them out: the phrase at
/// PHRASE_COLUMN, or on the next line when the option reaches it.
fn option_line(option: &str, phrase: &str) -> String {
    let start = format!("    {option}");
    if start.len() < PHRASE_COLUMN {
        format!("{start:PHRASE_COLUMN$}{phrase}\n")
    } else {
        format!("{start}\n{:PHRASE_COLUMN$}{phrase}\n", "")
    }
}

/// The lines of the section under <heading>, up to the next heading.
fn section<'a>(usage: &'a str, heading: &str) -> Vec<&'a str> {
    usage
        .lines()
        .skip_while(|line| *line != heading)
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with(' '))
        .filter(|line| !line.trim().is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const USAGES: &[(&str, &str)] = &[
        ("boundary", include_str!("usage/boundary.txt")),
        ("clone", include_str!("usage/clone.txt")),
        ("diff", include_str!("usage/diff.txt")),
        ("fetch", include_str!("usage/fetch.txt")),
        ("init", include_str!("usage/init.txt")),
        ("key", include_str!("usage/key.txt")),
        ("log", include_str!("usage/log.txt")),
        ("merge", include_str!("usage/merge.txt")),
        ("pull", include_str!("usage/pull.txt")),
        ("push", include_str!("usage/push.txt")),
        ("rebuild", include_str!("usage/rebuild.txt")),
        ("status", include_str!("usage/status.txt")),
    ];

    #[test]
    fn every_option_the_full_help_heads_has_a_phrase_in_the_same_order() {
        for (command, usage) in USAGES {
            let headings: Vec<&str> = section(usage, "OPTIONS")
                .iter()
                .filter(|line| line.starts_with("    -"))
                .map(|line| line.trim())
                .collect();
            let options: Vec<&str> = phrases(command).iter().map(|(option, _)| *option).collect();
            assert_eq!(options, headings, "{command}");
        }
        for (command, _) in PHRASES {
            assert!(USAGES.iter().any(|(name, _)| name == command), "{command}");
        }
    }

    #[test]
    fn phrases_are_lowercase_without_a_full_stop_and_fit_80_columns() {
        for (command, phrases) in PHRASES {
            for (option, phrase) in *phrases {
                assert!(
                    phrase.starts_with(|c: char| !c.is_uppercase())
                        && !phrase.ends_with('.')
                        && PHRASE_COLUMN + phrase.len() <= 80,
                    "{command} {option}: {phrase}"
                );
            }
        }
    }

    #[test]
    fn concise_help_is_the_synopsis_and_each_options_phrase_at_column_26() {
        assert_eq!(
            concise(include_str!("usage/push.txt")),
            "\
usage: git splice push [--upstream <name>] [--branch <name> [--track]] [--force | --force-if-includes] [--exec <command>] (<path>... | --all)
   or: git splice push [--upstream <name>] [--branch <name>] [--force | --force-if-includes] [--exec <command>] --rebuilt-commit <commit> <path>

    --all                 push every splice
    --upstream <name>     push to this upstream instead of the default one
    --branch <name>       push to this upstream branch, for this push only
    --track               with --branch, track that branch on the current branch
    --force               overwrite the upstream branch
    --force-if-includes   overwrite only pushes this branch includes
    --rebuilt-commit <commit>
                          push <commit> instead of the rebuild
    --exec <command>      run <command> at each checkpoint

'git splice push --help' prints the full reference.
"
        );
    }

    #[test]
    fn concise_help_of_a_command_without_options_is_its_synopsis() {
        assert_eq!(
            concise(include_str!("usage/rebuild.txt")),
            "usage: git splice rebuild <path>\n\n'git splice rebuild --help' prints the full reference.\n"
        );
    }
}
