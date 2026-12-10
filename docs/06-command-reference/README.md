# status

<!-- Builds a fresh sandbox; see `just docs-check`.
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../tests/walkthrough/scrut-setup.sh"
```
-->

```scrut
$ git splice status --help | check-help preamble
NAME
    git-splice-status - Show each splice's sync state

SYNOPSIS
    git splice status [--upstream <name>] [path...]
```
## Description

```scrut
$ git splice status --help | check-help section description
    Shows the sync state of every splice. Purely local -- run 'git splice
    fetch' first for up-to-date results. Like every command, status reads
    splices from the last commit. It warns about uncommitted changes in a
    splice's folder, which push leaves out, and about mirrors, splices with
    the same id, whose files differ.
```

In the [walkthrough's repositories](../01-getting-started/02-walkthrough.md), `vendor/pkg-a/`'s upstream
has one commit the monorepo doesn't have yet:

```scrut
$ git splice status
On branch main

  behind 1  vendor/pkg-a
```

What `status` compares to tell the states apart: the
[sync model](../03-concepts/02-sync-model.md).

## Options

### `<path>...`

```scrut
$ git splice status --help | check-help option path
        Shows only these splices, by their folders. Without paths, every
        splice.
```

```scrut
$ git splice status vendor/pkg-a
On branch main

  behind 1  vendor/pkg-a
```

### `--upstream`

```scrut
$ git splice status --help | check-help option --upstream
        Compares with this one of the upstreams the splice's .splice names,
        instead of its default upstream. A splice without the named
        upstream stops the command before it starts. A splice with several
        upstreams shows its upstream branch as <name>/<branch>.
```

A splice with a fork and the original as upstreams shows which one each
line compares with
([scenario](../09-scenarios/04-upstreams/02-several-upstreams/README.md)).

## Output

[Parents stay before their nested splices](../09-scenarios/05-nested-splices/01-nested-splices/02-three-levels/status-order.md),
and status changes leave the tree in the same order.

```scrut
$ git splice status --help | check-help section output
    Every splice gets a line in stable tree order, parents before children.
    By default, paths are sorted as Git sorts them; explicit paths keep
    their given order among siblings. Status changes do not reorder the
    tree. "!!" and "??" mark problems, and quiet rows are dimmed when
    color.status colors the output.

    Like 'git status' against its upstream branch, it counts commits:
    "ahead" is how many 'git splice push' would publish, "behind" how many
    'git splice pull' would bring in. 'git splice diff --stat' shows the
    files.

    For an upstream branch other than upstream's default branch, a hint
    counts the commits the default branch, as last fetched, has and the
    splice lacks, which pull doesn't bring in: "2 commits behind
    upstream's 'main'". A splice with a default-pin gets no such hint.
```

Each state comes with a small, tested scenario, and `merge`, `pull` and
`push` act on it. In the drawings, H is `HEAD`, R the rebuild `push`
would send, and T the fetched upstream branch; dashed commits are on no
upstream branch yet ([sync model](../03-concepts/02-sync-model.md)).

| `status` shows | Meaning | What to do |
| --- | --- | --- |
| `?? never fetched` | No key is allocated for this upstream URL in this clone. ([example](../09-scenarios/01-everyday-sync/04-never-fetched/README.md)) | Fetch to inspect upstream; push can attempt publication from available commits. |
| `?? no upstream branches recorded` | A key is allocated, but there are no local branch refs. A fetch may have failed or returned no branches, or a push may have allocated the key. | Push can attempt publication from available commits. |
| `?? synced commit X isn't here` | `.splice` names an upstream commit this clone doesn't have, e.g. after `git pull` brought in a teammate's `git splice pull`. ([example](../09-scenarios/03-branches-and-teamwork/06-teammate-pulled/README.md)) | Run `git splice fetch`. If upstream doesn't have the commit any more, `pull` and `push` print the ways to pick a side. A commit this branch pushed and then recorded, e.g. with `pull --bump`, is made again from its history instead: the commits the upstream lacks count as this branch's own, with a warning ([example](../09-scenarios/03-branches-and-teamwork/08-bumped-on-a-feature-branch/README.md#merged-before-the-library-a-commit-that-disappears)). |
| `up to date, synced commit X isn't here` | The upstream branch has the folder's files, but `.splice` names a commit this clone doesn't have, and no rebuild makes it again, e.g. one the library's maintainer signed after a bump. The next change on either side stops at it. ([example](../09-scenarios/03-branches-and-teamwork/08-bumped-on-a-feature-branch/signed-before-the-bump.md#a-fresh-clone-before-the-library-goes-on)) | Run `git splice pull --bump` to record the upstream's commit. For a splice with several upstreams, run `git splice fetch` first: another upstream may have the commit; bump if none has it. |
| `up to date` | Both sides are the same. ([example](../09-scenarios/01-everyday-sync/02-up-to-date/README.md))<br/>![T and R point at the same commit k](../09-scenarios/01-everyday-sync/02-up-to-date/up-to-date.drawio.svg) | Nothing to do. |
| `ahead N` | Only your side changed. ([example](../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/README.md))<br/>![b changes the folder; its rebuild b prime, R, is on top of k, T](../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/ahead.drawio.svg) | Run `git splice push`. |
| `behind N` | Only the upstream changed. ([example](../09-scenarios/01-everyday-sync/02-up-to-date/01-pull-ahead/README.md))<br/>![The upstream has l, T, on top of k, R](../09-scenarios/01-everyday-sync/02-up-to-date/01-pull-ahead/behind.drawio.svg) | Run `git splice pull`. |
| `ahead N, behind M` | Both sides changed since they last matched. ([example](../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/03-diverged-common-ancestor/README.md))<br/>![l, T, and the rebuild b prime, R, both on top of k](../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/03-diverged-common-ancestor/diverged.drawio.svg) | Run `git splice pull`, then `push`. On a conflict, resolve it and `git commit` first. |
| `!! unrelated history` | Both sides changed and share no history, e.g. the upstream was rebuilt from scratch. ([example](../09-scenarios/06-rewritten-history/03-diverged-unrelated-history/README.md))<br/>![The upstream has only z, T; the rebuild b prime, R, is on top of k, which no upstream branch has any more](../09-scenarios/06-rewritten-history/03-diverged-unrelated-history/unrelated-history.drawio.svg) | Pick a side. `merge`, `pull` and `push` refuse to guess and print the commands to keep either side, or both. |

## No upstream branch

```scrut
$ git splice status --help | check-help section no-upstream-branch
    For a splice whose upstream has no branch named like the current one,
    the comparison is with upstream's default branch, as for a PR: "new"
    counts the commits the push that creates the branch would publish, and
    "behind <n> on <branch>" the commits the default branch has that the
    splice lacks, which pull and merge don't bring in. "unchanged" means a
    PR from the branch would show no changes: the default branch has every
    commit, or the others change no files, e.g. a change and its revert.
```

On a branch the upstream doesn't have, the splice is compared with
upstream's default branch, as a PR would be. Here `feature` has *b*,
which upstream's `main` lacks, so the splice is `new, ahead 1`, and a
push would create `feature` upstream with *b'*:

<div align="center">

![The monorepo's main branch at a and feature branch at b, and the upstream's main at k with b prime ready for a feature branch](../09-scenarios/03-branches-and-teamwork/02-feature-branch-from-main/feature-branch-from-main.drawio.svg)

</div>

`unchanged, no upstream branch` means the PR would show no changes;
`new, ahead N` that the default branch lacks N commits, also ones from
the branch yours was cut from. `git splice push` creates the branch only
in that case
([unchanged](../09-scenarios/03-branches-and-teamwork/01-feature-branch-unchanged/README.md),
[changed](../09-scenarios/03-branches-and-teamwork/01-feature-branch-unchanged/01-feature-branch-changed/README.md),
[behind `main`](../09-scenarios/03-branches-and-teamwork/01-feature-branch-unchanged/03-default-branch-moved/README.md),
[from `main`](../09-scenarios/03-branches-and-teamwork/02-feature-branch-from-main/README.md),
[stacked](../09-scenarios/03-branches-and-teamwork/01-feature-branch-unchanged/01-feature-branch-changed/01-stacked-branch/README.md)).

## Tracked branches

```scrut
$ git splice status --help | check-help section tracked-branches
    A splice that tracks an upstream branch on the current branch, by
    'git splice fetch --track' (or push, pull, merge), says so: "tracked on
    <branch>, local". It's in this repository's config only, so another
    clone of the monorepo shows the usual branch there. A nested splice
    whose selection follows an ancestor's tracking choice says "branch
    inherited from <parent>". Its own tracking choice takes precedence.
```

A splice that syncs with another branch than the one named like yours
names it, with `tracked on <branch>, local`
([scenario](../09-scenarios/03-branches-and-teamwork/07-tracked-branch/README.md)).

<!-- Checks that every linked help section appears above, in order.
```scrut
$ git splice status --help | check-help document "$TESTDIR/$TESTFILE"
```
-->
