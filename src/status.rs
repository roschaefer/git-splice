//! git splice status.

use crate::args::parse_args;
use crate::context::ExecutionContext;
use crate::repo::*;
use crate::util::*;

pub const USAGE: &str = include_str!("usage/status.txt");

struct Row {
    splice: String,
    /// Needs nothing from the user: printed dimmed.
    quiet: bool,
    label: String,
    path: String,
    hint: String,
}

fn add_hint(hint: &mut String, more: &str) {
    if !hint.is_empty() {
        hint.push_str("; ");
    }
    hint.push_str(more);
}

fn classify_row(repo: &mut Repo, path: &str, branch: &str) -> Res<Row> {
    let c = repo.classify_splice(path, branch)?;
    let option = repo.upstream_option(path);
    let column = if c.upstream_label == branch {
        path.to_string()
    } else {
        format!("{path} -> {}", c.upstream_label)
    };
    let fetch_hint = format!(
        "run 'git splice fetch {option}{}', or check that upstream has it",
        shell_path(path)
    );
    let (mut quiet, label, mut hint) = match c.state {
        State::NoLocalBranches if repo.key_of(path).is_empty() => (
            false,
            "?? never fetched".to_string(),
            format!("run 'git splice fetch {option}{}'", shell_path(path)),
        ),
        State::NoLocalBranches => (
            false,
            "?? no upstream branches recorded".to_string(),
            "push can attempt publication from available commits".to_string(),
        ),
        State::MissingBranch => {
            let compared = quietly(|| repo.compare_with_default_branch(path));
            match compared {
                // A refusal, which only rebuild errors are quiet for: says why.
                Err((Fail::Hard, _)) => {
                    return repo
                        .compare_with_default_branch(path)
                        .map_err(|(failure, _)| failure)
                        .and(Err(Fail::Hard))
                }
                Err((_, default_branch)) => {
                    let hint = if default_branch.is_empty() {
                        "upstream's default branch unknown".to_string()
                    } else {
                        format!("could not compare with upstream's '{}'", default_branch)
                    };
                    (false, "?? no upstream branch".to_string(), hint)
                }
                Ok(d) if d.no_changes => {
                    let label = if d.behind_commits == "0" {
                        "unchanged, no upstream branch".to_string()
                    } else {
                        format!(
                            "unchanged, behind {} on {}",
                            d.behind_commits, d.default_branch
                        )
                    };
                    (true, label, String::new())
                }
                Ok(d) => {
                    let mut label = format!("new, ahead {}", d.new_commits);
                    if d.behind_commits != "0" {
                        label.push_str(&format!(
                            ", behind {} on {}",
                            d.behind_commits, d.default_branch
                        ));
                    }
                    (
                        false,
                        label,
                        "push attempts to publish the branch".to_string(),
                    )
                }
            }
        }
        State::MissingSynced => (
            false,
            format!("?? synced commit {} isn't here", short(&c.synced)),
            fetch_hint,
        ),
        State::MissingPin => (
            false,
            format!("!! {} isn't here", c.target.description()),
            fetch_hint,
        ),
        // This clone lacks the synced commit, and no rebuild makes it again,
        // but the upstream branch has the folder's files: the next change to
        // either side needs a record of a commit the upstream has, as push
        // reminds too. Another upstream of the splice may still have it.
        State::UpToDate if !c.synced.is_empty() && !commit_here(&c.synced) => (
            false,
            format!("up to date, synced commit {} isn't here", short(&c.synced)),
            if repo.several_upstreams(path) {
                format!(
                    "run 'git splice fetch {}' to fetch every upstream, then 'git splice pull --bump {option}{}' if none has it",
                    shell_path(path),
                    shell_path(path)
                )
            } else {
                format!(
                    "run 'git splice pull --bump {option}{}' to record {} before the next change",
                    shell_path(path),
                    short(&c.target_commit.clone().unwrap_or_default())
                )
            },
        ),
        State::UpToDate => (true, "up to date".to_string(), String::new()),
        State::Push | State::Pull | State::Diverged => {
            // Ahead: commits of the rebuild R the upstream branch T lacks,
            // which push publishes. Behind: commits of T that R lacks, which
            // pull brings in. If they can't be counted, the state alone still
            // holds.
            let counts = git(&[
                "rev-list",
                "--left-right",
                "--count",
                &format!("{}...{}", c.rebuilt, c.target_ref),
            ])
            .q()
            .out();
            let label = if let Some(counts) = counts {
                let mut counts = counts.split_whitespace();
                let ahead = counts.next().unwrap_or("0");
                let behind = counts.next().unwrap_or("0");
                match c.state {
                    State::Push => format!("ahead {ahead}"),
                    State::Pull => format!("behind {behind}"),
                    _ => format!("ahead {ahead}, behind {behind}"),
                }
            } else {
                match c.state {
                    State::Push => "ahead",
                    State::Pull => "behind",
                    _ => "diverged",
                }
                .to_string()
            };
            (false, label, String::new())
        }
        State::UnrelatedHistory => (
            false,
            "!! unrelated history".to_string(),
            format!(
                "see 'git splice merge {option}{}' for options",
                shell_path(path)
            ),
        ),
    };
    if matches!(
        c.state,
        State::UpToDate | State::Push | State::Pull | State::Diverged
    ) {
        if let Some(lacking) = default_branch_lacking(repo, path, &c) {
            add_hint(&mut hint, &lacking);
        }
    }
    if !repo.tracked_branch(path, branch).is_empty() {
        add_hint(&mut hint, &format!("tracked on {branch}, local"));
    } else if let Some(above) = repo.branch_inherited_from(path, branch) {
        add_hint(&mut hint, &format!("branch inherited from {above}"));
    }
    let uncommitted = match repo.has_uncommitted_changes(path) {
        Uncommitted::Changes => "uncommitted changes",
        Uncommitted::Failed => "could not check for uncommitted changes (git status failed)",
        Uncommitted::NoChanges => "",
    };
    let mirrors = repo.mirror_difference(path)?;
    if !mirrors.is_empty() {
        add_hint(&mut hint, &mirrors);
        // Mirrors that differ need the user even where the splice doesn't.
        quiet = false;
    }
    if !uncommitted.is_empty() {
        add_hint(&mut hint, uncommitted);
        // Uncommitted changes need the user even where the splice doesn't.
        quiet = false;
    }
    Ok(Row {
        splice: path.to_string(),
        quiet,
        label,
        path: column,
        hint,
    })
}

/// For a splice synced with an upstream branch other than upstream's default
/// branch: the commits of the default branch, as fetched, that the splice
/// lacks, as a PR from that branch would show them behind.
fn default_branch_lacking(repo: &mut Repo, path: &str, c: &Classified) -> Option<String> {
    if c.target.kind != TargetKind::Branch {
        return None;
    }
    let default = quietly(|| repo.resolve_default_target(path, None)).ok()?;
    if default.kind != TargetKind::Branch
        || default.name.is_empty()
        || default.name == c.target.name
    {
        return None;
    }
    commit_of(&default.reference)?;
    let ours = if c.rebuilt.is_empty() {
        &c.target_ref
    } else {
        &c.rebuilt
    };
    let n = git(&[
        "rev-list",
        "--count",
        &format!("{ours}..{}", default.reference),
    ])
    .q()
    .out()?;
    if n == "0" {
        return None;
    }
    Some(format!(
        "{} behind upstream's '{}'",
        commits(&n),
        default.label()
    ))
}

/// Byte order of the paths, as Git sorts them.
fn sort_by_path(rows: &mut [Row]) {
    rows.sort_by(|left, right| left.splice.cmp(&right.splice));
}

fn tree_rows(rows: &[Row]) -> Vec<&Row> {
    let mut children = vec![Vec::new(); rows.len()];
    let mut roots = Vec::new();
    let by_path: std::collections::HashMap<_, _> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| (row.splice.as_str(), index))
        .collect();
    for (index, row) in rows.iter().enumerate() {
        let mut ancestor = row.splice.as_str();
        let mut parent = None;
        while let Some((above, _)) = ancestor.rsplit_once('/') {
            if let Some(&index) = by_path.get(above) {
                parent = Some(index);
                break;
            }
            ancestor = above;
        }
        if let Some(parent) = parent {
            children[parent].push(index);
        } else {
            roots.push(index);
        }
    }
    fn collect<'a>(
        index: usize,
        rows: &'a [Row],
        children: &[Vec<usize>],
        ordered: &mut Vec<&'a Row>,
    ) {
        ordered.push(&rows[index]);
        for &child in &children[index] {
            collect(child, rows, children, ordered);
        }
    }
    let mut ordered = Vec::with_capacity(rows.len());
    for root in roots {
        collect(root, rows, &children, &mut ordered);
    }
    ordered
}

fn print_rows(rows: &[Row]) {
    let tty = crate::pager::stdout_is_terminal();
    let colorbool = git(&[
        "config",
        "--get-colorbool",
        "color.status",
        if tty { "true" } else { "false" },
    ])
    .out();
    let (dim, reset) = if colorbool.as_deref() == Some("true") {
        ("\x1b[2m", "\x1b[m")
    } else {
        ("", "")
    };
    let width = |text: &str| text.chars().count();
    let label_width = rows.iter().map(|r| width(&r.label)).max().unwrap_or(0);
    let path_width = rows
        .iter()
        .filter(|r| !r.hint.is_empty())
        .map(|r| width(&r.path))
        .max()
        .unwrap_or(0);
    for row in tree_rows(rows) {
        let line = if row.hint.is_empty() {
            format!("  {:label_width$}  {}", row.label, row.path)
        } else {
            format!(
                "  {:label_width$}  {:path_width$}  {}",
                row.label, row.path, row.hint
            )
        };
        if row.quiet {
            say(format!("{dim}{line}{reset}"));
        } else {
            say(line);
        }
    }
}

pub fn run(context: &mut ExecutionContext, argv: &[String]) -> Res<i32> {
    let mut repo = Repo::new(context, parse_args(USAGE, "--upstream", argv)?);
    repo.open()?;
    if repo.all_paths.is_empty() && repo.args.paths.is_empty() {
        log_ok(
            Status::new("no splices").hint("to add one:").command(
                cmd(["git", "splice", "clone"])
                    .fill_in("<url>")
                    .fill_in("<path>"),
            ),
        );
        return Ok(0);
    }
    repo.select_splices(Kind::Overview, "status")?;
    let branch = repo.monorepo_branch.clone();
    let selected = repo.selected.clone();
    repo.load_uncommitted_changes(&selected);
    let mut rows = Vec::new();
    for path in &selected {
        rows.push(classify_row(&mut repo, path, &branch)?);
    }
    for path in repo.context.left_out() {
        let Some((unreadable, why)) = repo.unreadable_in_tree(path) else {
            continue;
        };
        rows.push(Row {
            splice: path.clone(),
            quiet: false,
            label: format!("!! can't use {STATE_FILE}"),
            path: path.clone(),
            hint: if unreadable == path {
                why.joined("; ")
            } else {
                in_tree_of(unreadable)
            },
        });
    }
    if repo.args.paths.is_empty() {
        sort_by_path(&mut rows);
    }
    say(format!("On branch {branch}\n"));
    print_rows(&rows);
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{git, with_repository};

    fn rows(splices: &[&str]) -> Vec<Row> {
        splices
            .iter()
            .map(|splice| Row {
                splice: splice.to_string(),
                quiet: false,
                label: String::new(),
                path: splice.to_string(),
                hint: String::new(),
            })
            .collect()
    }

    fn order(rows: &[Row]) -> Vec<&str> {
        tree_rows(rows)
            .into_iter()
            .map(|row| row.splice.as_str())
            .collect()
    }

    #[test]
    fn default_order_sorts_paths_as_git_does_and_puts_parents_before_children() {
        let mut rows = rows(&["lib/ab", "lib/a/b", "lib/a", "quiet", "lib/Z", "lib/a/c"]);
        sort_by_path(&mut rows);
        assert_eq!(
            order(&rows),
            ["lib/Z", "lib/a", "lib/a/b", "lib/a/c", "lib/ab", "quiet"]
        );
    }

    #[test]
    fn given_order_holds_among_siblings_and_parents_still_come_first() {
        let rows = rows(&["lib/ab", "lib/a/b", "lib/a", "quiet", "lib/z", "lib/a/c"]);
        assert_eq!(
            order(&rows),
            ["lib/ab", "lib/a", "lib/a/b", "lib/a/c", "quiet", "lib/z"]
        );
    }

    #[test]
    fn status_on_a_reused_context_skips_a_splice_an_earlier_operation_left_out_for_another_reason()
    {
        with_repository(|| {
            std::fs::create_dir_all("vendor/a").unwrap();
            std::fs::write(
                "vendor/a/.splice",
                "[splice]\n id = test\n[upstream \"origin\"]\n url = ../upstream.git\n",
            )
            .unwrap();
            git(&["add", "."]);
            git(&["commit", "-qm", "mount"]);
            let mut context = ExecutionContext::new();
            context.leave_out("vendor/a");
            assert_eq!(run(&mut context, &[]).unwrap(), 0);
        });
    }
}
