# Push before the fetch

In the [same state](README.md), a fresh clone after `init`, a push before
the first fetch can rebuild from monorepo history and attempt publication.
Git checks whether the remote accepts the update.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_init_then_cloned
```

```scrut
$ git splice push lib/a
===  lib/a: no upstream branches recorded
     attempting push to 'main'
ok   lib/a: pushed f9832ad to main
```

```scrut
$ git -C "$UPSTREAM" log --format=%s main
second version
splice: init lib/a
```

The push records the upstream branch locally. The monorepo history is
unchanged: *a*, *i* and *b* are the monorepo's own commits. The diagram
below shows only those commits:

<div align="center">

![In the fresh clone: a, i and b, H at b; lib/a/ is empty](init-then-cloned.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/init-then-cloned.drawio.svg" a=HEAD~2 i=HEAD~1 b=HEAD
ok   init-then-cloned.drawio.svg: 3 commits, 3 arrows, 1 boxes, 1 lanes
```
-->
