# Scenario: nested-splices, a bump after pushing an edited rebuild

> **Known bug, [#691](https://github.com/roschaefer/git-splice/issues/691).** This page shows what `git-splice` does today, bug included. See [known bugs and limitations](../../99-known-bugs.md#known-bugs).

`push --rebuilt-commit` sends an edited rebuild, e.g. squashed, and asks
for a `pull --bump` to record it. That bump merges instead when the
splice below was pushed after its last bump: the rebuild above then
records it at the commit its push sent, but the folder still records
the synced commit. Where the merge base records a third commit below,
as here, the merge conflicts in the `.splice` of the splice below, a
file only `git-splice` wrote. Where [the merge base records the same commit
below](bumped-after-an-edited-push-same-record-below.md) as the
monorepo, it merges cleanly and moves the record below.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh" && export GIT_CONFIG_COUNT=4 GIT_CONFIG_KEY_0="url.$UPSTREAM.insteadOf" GIT_CONFIG_VALUE_0=https://git.example.com/a.git GIT_CONFIG_KEY_1="url.$UPSTREAM-b.git.insteadOf" GIT_CONFIG_VALUE_1=https://git.example.com/b.git GIT_CONFIG_KEY_2=user.name GIT_CONFIG_VALUE_2=Test GIT_CONFIG_KEY_3=user.email GIT_CONFIG_VALUE_3=test@example.com
```
-->

[`setup.bash`](setup.bash) builds the state of the [README](README.md),
with the outer upstream reached as `https://git.example.com/a.git`:

```scrut
$ build_scenario scenario_nested_splices https://git.example.com/b.git https://git.example.com/a.git
```

The monorepo changes `vendor/a/b/` with *c*, pushes it, and records the
copy *c'* with the bump *d*:

```scrut
$ echo "c" >>vendor/a/b/file.txt &&
>   git commit -q -a -m "c: change b"
```

![The tree: the monorepo at c; vendor/a/ at l, then dashed c'; b/ at m, then dashed c'](bumped-after-an-edited-push-c-committed.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-c-committed.drawio.svg" l=$(git config --file vendor/a/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)
ok   bumped-after-an-edited-push-c-committed.drawio.svg: a tree of 3 rows
```
-->

```scrut
$ git splice push vendor/a/b
ok   vendor/a/b: pushed 8d3f563 to main
```

![The tree: the monorepo at c; vendor/a/ at l, then dashed c'; b/ at m, then c', solid](bumped-after-an-edited-push-c-pushed.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-c-pushed.drawio.svg" l=$(git config --file vendor/a/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)
ok   bumped-after-an-edited-push-c-pushed.drawio.svg: a tree of 3 rows
```
-->

```scrut
$ git splice pull --bump -m "d: bump vendor/a/b" vendor/a/b
ok   vendor/a/b fetched
ok   vendor/a/b: bumped the synced commit to 8d3f563
```

![The tree: the monorepo at d; vendor/a/ at l, then dashed c'; b/ at c'](bumped-after-an-edited-push-bumped.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-bumped.drawio.svg" l=$(git config --file vendor/a/.splice splice.commit)
ok   bumped-after-an-edited-push-bumped.drawio.svg: a tree of 3 rows
```
-->

Then it changes `vendor/a/b/` again with *e*, and pushes it, without a
bump this time:

```scrut
$ echo "e" >>vendor/a/b/file.txt &&
>   git commit -q -a -m "e: change b again"
```

![The tree: the monorepo at e; vendor/a/ at l, then dashed e'; b/ at c', then dashed e'](bumped-after-an-edited-push-e-committed.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-e-committed.drawio.svg" l=$(git config --file vendor/a/.splice splice.commit)
ok   bumped-after-an-edited-push-e-committed.drawio.svg: a tree of 3 rows
```
-->

```scrut
$ git splice push vendor/a/b
ok   vendor/a/b: pushed d5a2678 to main
```

Before: `vendor/a/` is still at *l*, which records `b/` at *m*. The
monorepo records `b/` at *c'*, and its rebuild of `vendor/a/` records
`b/` at *e'*, the commit the push of `b/` sent:

![The tree: the monorepo at e; vendor/a/ at l, then dashed e'; b/ at c', then e', solid](bumped-after-an-edited-push-before.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-before.drawio.svg" e=HEAD l=$(git config --file vendor/a/.splice splice.commit)
ok   bumped-after-an-edited-push-before.drawio.svg: a tree of 3 rows
```
-->

## The edited push

The rebuild of `vendor/a/` has two commits after *l*, *c'* and *e'*.
Squashed into one, *q*, on top of *l*:

```scrut
$ R=$(git splice rebuild vendor/a) &&
>   l=$(git config --file vendor/a/.splice splice.commit) &&
>   Q=$(git commit-tree "$R^{tree}" -p "$l" -m "q: squashed") &&
>   git log --format=%s -1 "$Q"
q: squashed
```

```scrut
$ git splice push --rebuilt-commit "$Q" vendor/a
ok   vendor/a: pushed f557370 to main
??   vendor/a: record f557370 as the synced commit before the next change to it
     git splice pull --bump vendor/a
```

*q* has the files of the rebuild, which records `b/` at *e'*, the commit
the push of `b/` sent. The folder records *c'*, the synced commit:

```scrut
$ git log --oneline refs/splices/b/heads/main
d5a2678 e: change b again
8d3f563 c: change b
11f4ee8 b seed
```

```scrut
$ git diff HEAD:vendor/a "$Q^{tree}" -- b/.splice
diff --git a/b/.splice b/b/.splice
index d462f31..2447f36 100644
--- a/b/.splice
+++ b/b/.splice
@@ -1,5 +1,5 @@
 [splice]
-\tcommit = 8d3f563c9320efc54eea13817067ee3d1a873d21 (escaped)
+\tcommit = d5a2678cfdbe37f35f376a94e27b888d6bf0eb57 (escaped)
 \tid = 548ac82ad47ea22d (escaped)
 [upstream "origin"]
 \turl = https://git.example.com/b.git (escaped)
```

## The bump

The bump that `push` asked for merges *q* in, and conflicts:

```scrut
$ git splice pull --bump -m "p: pull vendor/a" vendor/a
ok   vendor/a fetched
ok   vendor/a/b fetched
Auto-merging vendor/a/b/.splice
CONFLICT (content): Merge conflict in vendor/a/b/.splice
!!   vendor/a: conflict
     resolve it, then:
     git commit
     or to give up:
     git cherry-pick --abort
!!   vendor/a: pull failed
!!   Failed: vendor/a
[1]
```

The merge base, *l*, records `b/` at *m*; the monorepo at *c'*, and *q*
at *e'*. Three commits, so Git can't pick one:

```scrut
$ git diff vendor/a/b/.splice
diff --cc vendor/a/b/.splice
index d462f31,2447f36..0000000
--- a/vendor/a/b/.splice
+++ b/vendor/a/b/.splice
@@@ -1,5 -1,5 +1,9 @@@
  [splice]
++<<<<<<< HEAD
 +\tcommit = 8d3f563c9320efc54eea13817067ee3d1a873d21 (escaped)
++=======
+ \tcommit = d5a2678cfdbe37f35f376a94e27b888d6bf0eb57 (escaped)
++>>>>>>> 1daa4c7 (p: pull vendor/a)
  \tid = 548ac82ad47ea22d (escaped)
  [upstream "origin"]
  \turl = https://git.example.com/b.git (escaped)
```

![The tree: the monorepo at e; vendor/a/ at l, then dashed e', with q merged in, outlined red, and the folder marked conflict; b/ at c', then e', solid](bumped-after-an-edited-push-conflict.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-conflict.drawio.svg" e=HEAD l="$Q~1" q="$Q"
ok   bumped-after-an-edited-push-conflict.drawio.svg: a tree of 3 rows
```
-->

As lanes: *q* and the rebuild R branch off at *l*. Each of the three records
`b/` at another commit: *l* at *m*, the monorepo's H at *c'*, and *q*
at *e'*:

![The monorepo's c, d and e, H at e. In the lane vendor/a/: l, U(H) and merge-base(R,T); on it q, outlined red, T and main; beside it the dashed c', then the dashed e', R. Inside it, vendor/a/b/: m, U(l); c', U(H); e', U(q), T and R](bumped-after-an-edited-push-lanes.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-lanes.drawio.svg" c=HEAD~2 d=HEAD~1 e=HEAD l="$Q~1" q="$Q" m=$(git config --blob "$Q~1:b/.splice" splice.commit)
ok   bumped-after-an-edited-push-lanes.drawio.svg: 10 commits, 14 arrows, 7 boxes, 2 lanes
```
-->

## The way out

Take *q*'s side, *e'*, the commit the push of `b/` sent. It has the
folder's files, so `b/` is synced at it, and a later bump of `b/` has
nothing left to record:

```scrut
$ git checkout --theirs vendor/a/b/.splice
Updated 1 path from the index
```

```scrut
$ git add vendor/a/b/.splice &&
>   git commit -q --no-edit
```

```scrut
$ git splice status
On branch main

  up to date  vendor/a
  up to date  vendor/a/b
```

![The tree: the monorepo at p; vendor/a/ at q; b/ at e'](bumped-after-an-edited-push-after.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-after.drawio.svg" q="$Q"
ok   bumped-after-an-edited-push-after.drawio.svg: a tree of 3 rows
```
-->

## Why the bump merges

`--bump` records the upstream commit as the synced commit only if it's
part of the rebuild's history, as after a plain `push`, or if it has the
folder's files. *q* is neither: it's a commit of its own, and its
`b/.splice` records *e'*, where the folder records *c'*. So the pull
merges, as for any upstream commit.
