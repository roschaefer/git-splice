# Scenario: many-splices

A monorepo with five splices, each in a different state, on the
monorepo's default branch.

These splices are independent; [nested splices stay together](../../05-nested-splices/01-nested-splices/02-three-levels/status-order.md).
`status` gives every splice a line. Those that need something come first,
most urgent first: diverged, then behind, then ahead. Those with nothing
to do come last, after a blank line. A splice names its upstream branch
only where it differs from the monorepo's, like `theme`'s `master`.

The other documents here show the same monorepo
[on a feature branch](feature-branch.md),
[with uncommitted changes](uncommitted-changes.md),
[in a fresh clone](fresh-clone.md),
[what a release tagged in it contains](release-contents.md), and
[with a `.splice` that can't be read](unreadable-splice.md).

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_many_splices
```

<div align="center">

![Monorepo commits a to g, and one lane per splice: cli up to date, http behind by m and n, parser ahead by f prime, store diverged with o and g prime, theme up to date](many-splices.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/many-splices.drawio.svg" \
>   a=HEAD~6 b=HEAD~5 c=HEAD~4 d=HEAD~3 e=HEAD~2 f=HEAD~1 g=HEAD \
>   m=refs/splices/upstream-http/heads/main~1 n=refs/splices/upstream-http/heads/main \
>   o=refs/splices/upstream-store/heads/main
ok   many-splices.drawio.svg: 17 commits, 20 arrows, 9 boxes, 5 lanes
```
-->

```scrut
$ git splice status
On branch main

  ahead 1, behind 1  libs/store
  behind 2           libs/http
  ahead 1            libs/parser

  up to date         libs/cli
  up to date         libs/theme -> master
```
