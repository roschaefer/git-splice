//! The two forms of a command's help: `--help` prints its usage text, the
//! full reference; `-h` prints a summary, as Git does: the SYNOPSIS lines
//! as `usage:` lines, then each option with a one-line phrase.

/// Where the phrases start, as in Git's `-h`.
const PHRASE_COLUMN: usize = 26;

/// The option headings in the full reference, in display order.
pub(crate) fn options(usage: &str) -> Vec<&str> {
    section(usage, "OPTIONS")
        .into_iter()
        .filter(|line| line.starts_with("    -"))
        .map(str::trim)
        .collect()
}

/// Shared wording for options; only their command-specific meaning differs.
fn phrase(command: &str, option: &str) -> Option<&'static str> {
    Some(match (command, option) {
        ("clone", "--merge") => "make differing files conflicts instead of refusing",
        ("clone", "--from-submodule") => "turn the submodule at <path> into a splice",
        ("clone", "--recursive") => "with --from-submodule, also convert nested submodules",
        ("pull", "--recursive") => "also pull the splices inside each splice",
        (_, "-m <message>") => "use <message> as the commit message",
        ("init", "--message-template <template>") => "make the commit message from <template>",
        (_, "--message-template <template>") => "make the commit messages from <template>",
        ("diff" | "log" | "status", "--upstream <name>") => {
            "compare with this upstream instead of the default one"
        }
        ("fetch", "--upstream <name>") => "fetch only this upstream",
        ("key", "--upstream <name>") => "the upstream whose key to print or rename",
        ("merge", "--upstream <name>") => "merge from this upstream instead of the default one",
        ("pull", "--upstream <name>") => "pull from this upstream instead of the default one",
        ("push", "--upstream <name>") => "push to this upstream instead of the default one",
        (_, "--stat") => "show a diffstat instead of the patch",
        (_, "--graph") => "draw both sides as a graph",
        (_, "--branch <name> --track") => "track this upstream branch on the current branch",
        (_, "--no-track") => "stop tracking an upstream branch",
        ("merge", "--all") => "merge every splice",
        ("pull", "--all") => "pull every splice",
        ("push", "--all") => "push every splice",
        ("merge", "--branch <name>") => "merge this upstream branch instead of the usual one",
        ("pull", "--branch <name>") => "pull this upstream branch instead of the usual one",
        ("push", "--branch <name>") => "push to this upstream branch, for this push only",
        (_, "--track") => "with --branch, track that branch on the current branch",
        ("merge", "--bump") => "move the synced commit up even with nothing to merge",
        ("pull", "--bump") => "move the synced commit up even with nothing to pull",
        (_, "--rebase") => "rebase instead of merging",
        (_, "--no-fork-point") => "merge from the merge base, not the fork point",
        ("merge", "--rebuilt-commit <commit>") => "merge <commit>, made on top of the rebuild",
        ("push", "--rebuilt-commit <commit>") => "push <commit> instead of the rebuild",
        (_, "--shortlog <n>") => "list at most <n> commits in {shortlog}, or all",
        (_, "--exec <command>") => "run <command> at each checkpoint",
        (_, "--force") => "overwrite the upstream branch",
        (_, "--force-if-includes") => "overwrite only pushes this branch includes",
        _ => return None,
    })
}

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
    let phrases: Vec<_> = options(usage)
        .into_iter()
        .filter_map(|option| {
            phrase(name.trim_start_matches("git-splice-"), option).map(|phrase| (option, phrase))
        })
        .collect();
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
    fn every_documented_option_has_a_lowercase_phrase_without_a_full_stop_that_fits_80_columns() {
        for (command, usage) in USAGES {
            for option in options(usage) {
                let phrase =
                    phrase(command, option).expect("every option needs a short help phrase");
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
