# git-splice

`git-splice` is a developer-friendly way to work across repositories from
one monorepo. Edit them as folders, test them together, and sync both ways
with plain Git.

## The problem

A monorepo versions everything together: one commit can change several
projects, and you test them together. But sometimes a folder in it has to
be a repository of its own as well.

**A public folder in a private monorepo.** You open-source `tools/`.
Issues, pull requests and contributors arrive at `tools.git`, and their
commits have to come back into the monorepo.

<div align="center">

![The private monorepo, with a lock, with the folders accounting and tools; tools is connected to the public tools.git, with an eye, where issues, pull requests and contributors come in](docs/images/public-folder-in-a-private-monorepo.svg)

</div>

**A fix that has to go upstream.** Your app uses a library you don't own.
You fix a bug in its source in `vendor/lib/` and test the fix with the
app. To become a pull request, the fix has to reach your fork as a
library commit, without any of the app's code.

<div align="center">

![The folder vendor/lib in the monorepo goes to the fork lib-fork.git, labelled my fork, and from there as a pull request to lib.git, labelled not mine](docs/images/fix-goes-upstream.svg)

</div>

**Each team wants its own CI.** Teams share their code in one place, but
each wants a repository and pipeline of its own, so they don't block each
other.

<div align="center">

![A company with the folders team-a, team-b and team-c, each connected to its own repository with its own CI](docs/images/every-team-its-own-ci.svg)

</div>

## The common workaround

In Git, a commit always covers every folder of the repository, so no
folder can sync with a repository of its own. Instead, you keep the
project outside the monorepo: your fork, the public tools, a team's
repository with its CI. You clone it separately, and the monorepo only
gets its releases. But now you maintain two repositories, and a change to
both takes two commits, never tested together before the release.

<div align="center">

![The monorepo with app/ and the package project 1.2, and project.git with its CI, src/ and README.md; each has a commit of its own, outlined dashed, and a release goes from project.git to the package in the monorepo](docs/images/two-repositories-to-maintain.svg)

</div>

## The solution

Splice the repository in as a folder. You work on it in the monorepo or
in its own repository, and the changes flow both ways: one commit can
change the app and the library, tested together, and each repository
keeps its own history, reviews and CI.

<div align="center">

![The monorepo with app/ and vendor/lib/, and one commit, outlined dashed, covering both; git splice push sends vendor/lib/'s changes to the fork lib-fork.git, labelled my fork, and git splice pull brings the fork's back; from the fork, a pull request goes to lib.git, labelled not mine](docs/images/fix-goes-upstream-with-git-splice.svg)

</div>

## No shared history

The monorepo and the library share no commits: only file changes cross
the splice. `git splice push` rebuilds yours as library commits, and
`git splice pull` brings theirs in as one monorepo commit. So you can
compose repositories as you like, and everyone else keeps working in each
one with plain `git`.

It's worktree friendly, too. The library's own commits are fetched into
the monorepo's repository, so a linked worktree can check them out: you
work on two unrelated histories side by side, in one repository.

## More uses

A splice works for any repositories you change together:

- **Instead of submodules:** `git splice clone --from-submodule` turns a
  submodule into a folder. No more gitlinks to bump, and a change across
  the boundary is one commit.
- **Services split across repositories:** change an API and its clients
  in one commit, test them together, and push each part to its own
  repository.

## How it works

Splice your fork of the library in once:

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/docs/readme/scrut-setup.sh"
```
-->

```scrut
$ git splice clone 'https://github.com/<you>/lib.git' lib
===  lib: fetching https://github.com/<you>/lib.git
ok   lib: cloned e849115 from main
```

The folder's committed [`.splice` file](docs/03-concepts/README.md)
records its upstream and last synced commit. Say you fix the library while
working on the app, and the fork takes in an upstream release meanwhile:

<!--
```scrut
$ source "$TESTDIR/docs/readme/both-sides-move-on.sh"
```
-->

<div align="center">

![Monorepo commits a to d, with HEAD at d and boundary at a, the clone of k; library commits k to n, theirs at n; ours is d prime, the rebuilt b prime and d prime on top of k, which is U(boundary) and base](docs/09-scenarios/01-everyday-sync/01-sync-model/before-pull-git-names.drawio.svg)

</div>

`git splice push` rebuilds only the commits that changed `lib/`, in the
library's layout. `git splice status` compares that rebuild with the
fetched upstream:

```scrut
$ git splice status
On branch main

  ahead 2, behind 3  lib
```

`git splice pull lib` merges upstream changes into one monorepo commit;
`git splice push lib` publishes the rebuilt library history.
See the [sync model](docs/03-concepts/02-sync-model.md) for the details,
and [upstream worktrees](docs/06-command-reference/02-fetch.md#looking-at-an-upstream)
to work directly on the library's history.

## Why not X?

The comparisons of [Git's own tools](docs/05-comparisons/01-git/README.md)
and [third-party tools](docs/05-comparisons/02-third-party/README.md) take
one example through each of these tools until it hits the tool's pain
points, then show how `git-splice` handles them in the same example.

- [`git submodule`](docs/05-comparisons/01-git/01-git-submodule.md): a checkout of the
  monorepo is incomplete. The library stays a repository of its own inside
  it, which every clone, `git status` and fix has to handle separately.
- [`git subtree`](docs/05-comparisons/01-git/02-git-subtree.md): syncing pollutes your
  history with merges, and can bring the library's whole history along.
- [`git-subrepo`](docs/05-comparisons/02-third-party/01-git-subrepo.md): it records
  each push in a commit of your monorepo, a redundant commit that a squash
  merge or rebase makes invalid.
- [Josh](docs/05-comparisons/02-third-party/02-josh.md): the library has to share
  its history with the monorepo, so it fits repositories that are meant
  to be one, not ones with histories of their own.

## Getting started

Head over to the [documentation](https://git-splice.roschaefer.de/docs/getting-started/)
to [install `git-splice`](docs/01-getting-started/README.md), try it in a
[sandbox](docs/01-getting-started/01-sandbox.md), or follow the
[walkthrough](docs/01-getting-started/02-walkthrough.md).

## Contribute

- [Contributing](docs/08-contributing/README.md)

## License

MIT, see [LICENSE](LICENSE).
