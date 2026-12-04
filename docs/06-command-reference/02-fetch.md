# fetch

<!-- Builds a fresh sandbox; see `just docs-check`.
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../tests/walkthrough/scrut-setup.sh"
```
-->

```scrut
$ git splice fetch --help | check-help preamble
NAME
    git-splice-fetch - Fetch splice upstreams

SYNOPSIS
    git splice fetch [--upstream <name>] [--branch <name> --track | --no-track] [path...]
```
## Description

```scrut
$ git splice fetch --help | check-help section description
    Fetches every branch of each splice's upstreams, in parallel (at most
    8 at a time) and each upstream once, and reports when the branch a
    splice syncs with has moved. Branches deleted upstream are pruned.
```

In the [walkthrough's repositories](../01-getting-started/02-walkthrough.md), someone pushes another
commit to `pkg-a`'s upstream:

```scrut
$ git clone -q "$WALKTHROUGH/upstream/pkg-a.git" ../pkg-a &&
>   echo "pkg-a: add a feature" >>../pkg-a/file.txt &&
>   git -C ../pkg-a commit -qam "pkg-a: add a feature" &&
>   git -C ../pkg-a push -q
```

```scrut
$ git splice fetch
ok   vendor/pkg-a fetched (main moved 703b936..5099edf)
```

## Options

```scrut
$ git splice fetch --help | check-help section options
    <path>...
        Fetches only the upstreams of these splices, by their folders.
        Without paths, every splice's.
```

### `--upstream`

```scrut
$ git splice fetch --help | check-help option --upstream
        Fetches only this one of the upstreams the splice's .splice names.
        Without it, a splice with several upstreams has each fetched.
```

A splice with a fork and the original as upstreams fetches both, unless
`--upstream` names one
([scenario](../09-scenarios/04-upstreams/02-several-upstreams/README.md)).

### Branch tracking

```scrut
$ git splice fetch --help | check-help option branch-tracking
    --branch <name> --track
        Also tracks that upstream branch on the current branch, without a
        pull or push: from then on, every command syncs the splice with it
        there, and 'git splice status' compares with it. See 'git splice
        merge --help'.

    --no-track
        Stops tracking one, restoring branch selection from the enclosing
        repository: the monorepo branch, or a parent splice's selection.
```

Tracking a branch only changes this clone's config, so it needs no pull
or push ([tracking another upstream branch
locally](../03-concepts/01-upstreams.md#tracking-another-upstream-branch-locally),
[scenario](../09-scenarios/03-branches-and-teamwork/07-tracked-branch/README.md)).

## Refs

```scrut
$ git splice fetch --help | check-help section refs
    The branches go to refs/splices/<key>/heads/*, where <key> is the
    upstream's key in this repository, e.g. lib for
    https://github.com/x/lib.git -- by URL, there is no Git remote; 'git
    splice key' prints and renames keys.
```

Fetched branches are ordinary Git refs under `refs/splices/<key>/heads/`
([URLs, keys and refs](../03-concepts/01-upstreams.md#urls-keys-and-refs)).

### Looking at an upstream

Every Git command can read the fetched history, so there's nothing to
clone:

```scrut
$ git log --oneline splices/pkg-a/heads/main
5099edf pkg-a: add a feature
703b936 pkg-a: a second commit, after the clone
9bb866a pkg-a: seed
```

```scrut
$ git show splices/pkg-a/heads/main:file.txt
pkg-a: seed
pkg-a: a second commit, after the clone
pkg-a: add a feature
```

For a checkout of the upstream, without a network round trip, add a
worktree, and remove it when you're done. Commits made there don't reach
upstream; changes belong in the monorepo, and `push` publishes them.

```scrut
$ git worktree add -q --detach ../pkg-a-upstream splices/pkg-a/heads/main &&
>   ls ../pkg-a-upstream
file.txt
```

```scrut
$ git worktree remove ../pkg-a-upstream
```

`git log --all` shows the upstreams' histories too;
`git log --exclude='refs/splices/*' --all` leaves them out.

Upstreams are fetched and pushed by URL, with no Git remote, so a plain
`git push` can't send the whole monorepo to one by mistake
([refs instead of remotes](../07-design/03-upstreams.md#upstream-connections-must-not-become-ordinary-git-remotes)).

## Git LFS

```scrut
$ git splice fetch --help | check-help section git-lfs
    Where the commit a merge would take stores files in Git LFS, also
    downloads their content from the upstream's LFS server, which the
    monorepo's doesn't have yet; clone and pull do so too. The monorepo's
    next push uploads it to the monorepo's. With GIT_LFS_SKIP_SMUDGE=1, or
    where Git LFS isn't set up to check out content, files stay pointers
    and nothing is downloaded. merge downloads nothing: it refuses when
    content it would check out isn't here.
```

The [lfs-upstream scenario](../09-scenarios/04-upstreams/08-lfs-upstream/README.md)
clones, pulls and pushes an upstream that stores a file in Git LFS, and
[step by step](../09-scenarios/04-upstreams/08-lfs-upstream/01-cloned/01-retrained-upstream/step-by-step.md)
shows where the content goes. [Merge without the content](../09-scenarios/04-upstreams/08-lfs-upstream/01-cloned/01-retrained-upstream/merge-without-content.md)
shows the refusal, and [without Git LFS set up](../09-scenarios/04-upstreams/08-lfs-upstream/01-cloned/01-retrained-upstream/without-git-lfs.md)
the pointers.

<!-- Checks that every linked help section appears above, in order.
```scrut
$ git splice fetch --help | check-help document "$TESTDIR/$TESTFILE"
```
-->
