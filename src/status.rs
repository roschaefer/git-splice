//! git splice status.

use crate::args::parse_args;
use crate::context::ExecutionContext;
use crate::repo::*;
use crate::util::*;

pub const USAGE: &str = include_str!("usage/status.txt");

/// Ranks, most urgent first. A subtree's most urgent row sets its position.
/// Quiet subtrees come last, after a blank line. Rank 6 is a quiet splice
/// with uncommitted changes.
const QUIET_RANK: u8 = 7;
const PROBLEM: u8 = 0;
const WARNING: u8 = 1;
const DIVERGED: u8 = 2;
const PULL: u8 = 3;
const PUSH: u8 = 4;
const NEW: u8 = 5;
const UP_TO_DATE: u8 = 7;
const UNCHANGED: u8 = 8;

struct Row {
    splice: String,
    rank: u8,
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
    let fetch_hint =
        format!("run 'git splice fetch {option}{path}', or check that upstream has it");
    let (mut rank, label, mut hint) = match c.state {
        State::NoLocalBranches if repo.key_of(path).is_empty() => (
            WARNING,
            "?? never fetched".to_string(),
            format!("run 'git splice fetch {option}{path}'"),
        ),
        State::NoLocalBranches => (
            WARNING,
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
                    (WARNING, "?? no upstream branch".to_string(), hint)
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
                    (UNCHANGED, label, String::new())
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
                        NEW,
                        label,
                        "push attempts to publish the branch".to_string(),
                    )
                }
            }
        }
        State::MissingSynced => (
            WARNING,
            format!("?? synced commit {} isn't here", short(&c.synced)),
            fetch_hint,
        ),
        State::MissingPin => (
            PROBLEM,
            format!("!! {} isn't here", c.target.description()),
            fetch_hint,
        ),
        State::UpToDate => (UP_TO_DATE, "up to date".to_string(), String::new()),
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
            let rank = match c.state {
                State::Push => PUSH,
                State::Pull => PULL,
                _ => DIVERGED,
            };
            (rank, label, String::new())
        }
        State::UnrelatedHistory => (
            PROBLEM,
            "!! unrelated history".to_string(),
            format!("see 'git splice merge {option}{path}' for options"),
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
        rank = rank.min(QUIET_RANK - 1);
    }
    if !uncommitted.is_empty() {
        add_hint(&mut hint, uncommitted);
        // Uncommitted changes need the user even where the splice doesn't.
        rank = rank.min(QUIET_RANK - 1);
    }
    Ok(Row {
        splice: path.to_string(),
        rank,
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

fn row_groups(rows: &[Row]) -> Vec<Vec<&Row>> {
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
    fn collect<'a>(index: usize, rows: &'a [Row], children: &[Vec<usize>]) -> (u8, Vec<&'a Row>) {
        let mut branches: Vec<_> = children[index]
            .iter()
            .map(|&child| collect(child, rows, children))
            .collect();
        branches.sort_by_key(|(rank, _)| *rank);
        let rank = branches
            .iter()
            .map(|(rank, _)| *rank)
            .min()
            .unwrap_or(rows[index].rank)
            .min(rows[index].rank);
        let mut group = vec![&rows[index]];
        for (_, branch) in branches {
            group.extend(branch);
        }
        (rank, group)
    }
    let mut groups: Vec<_> = roots
        .into_iter()
        .map(|root| collect(root, rows, &children))
        .collect();
    groups.sort_by_key(|(rank, _)| *rank);
    groups.into_iter().map(|(_, rows)| rows).collect()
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
    let mut shown_rank = None;
    for group in row_groups(rows) {
        let rank = group.iter().map(|row| row.rank).min().unwrap();
        if shown_rank.is_some_and(|shown| shown < QUIET_RANK) && rank >= QUIET_RANK {
            say("");
        }
        shown_rank = Some(rank);
        for row in group {
            let line = if row.hint.is_empty() {
                format!("  {:label_width$}  {}", row.label, row.path)
            } else {
                format!(
                    "  {:label_width$}  {:path_width$}  {}",
                    row.label, row.path, row.hint
                )
            };
            if row.rank >= QUIET_RANK {
                say(format!("{dim}{line}{reset}"));
            } else {
                say(line);
            }
        }
    }
}

pub fn run(context: &mut ExecutionContext, argv: &[String]) -> Res<i32> {
    let mut repo = Repo::new(context, parse_args(USAGE, "--upstream", argv)?);
    repo.open()?;
    if repo.all_paths.is_empty() && repo.args.paths.is_empty() {
        log_ok("no splices -- 'git splice clone <url> <path>' adds one");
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
            rank: PROBLEM,
            label: format!("!! can't use {STATE_FILE}"),
            path: path.clone(),
            hint: if unreadable == path {
                why.joined("; ")
            } else {
                in_tree_of(unreadable)
            },
        });
    }
    say(format!("On branch {branch}\n"));
    print_rows(&rows);
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::test_repo::{git, with_repository};

    #[test]
    fn subtree_order_uses_real_paths_and_keeps_urgent_descendants_with_their_parents() {
        let rows: Vec<_> = [
            ("lib/ab", UP_TO_DATE),
            ("lib/a/b", PULL),
            ("lib/a", PUSH),
            ("quiet", UP_TO_DATE),
            ("lib/z", PROBLEM),
            ("lib/a/c", WARNING),
        ]
        .into_iter()
        .map(|(splice, rank)| Row {
            splice: splice.to_string(),
            rank,
            label: String::new(),
            path: format!("{splice} -> development"),
            hint: String::new(),
        })
        .collect();
        let groups: Vec<Vec<_>> = row_groups(&rows)
            .into_iter()
            .map(|group| group.into_iter().map(|row| row.splice.as_str()).collect())
            .collect();
        assert_eq!(
            groups,
            vec![
                vec!["lib/z"],
                vec!["lib/a", "lib/a/c", "lib/a/b"],
                vec!["lib/ab"],
                vec!["quiet"],
            ]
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
