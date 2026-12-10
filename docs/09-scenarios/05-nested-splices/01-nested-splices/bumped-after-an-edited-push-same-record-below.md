# Scenario: nested-splices, a bump after pushing an edited rebuild, the same record below

> **Known bug, [#691](https://github.com/roschaefer/git-splice/issues/691).** This page shows what `git-splice` does today, bug included. See [known bugs and limitations](../../99-known-bugs.md#known-bugs).

This is [a bump after pushing an edited
rebuild](bumped-after-an-edited-push.md), where the merge base above
records the same commit below as the monorepo. `--bump` merges instead
of recording the edited commit, as there, but here the merge gives the
records a bump should: it moves the record below to the commit the push
of the splice below sent, without a conflict. Only "pulled", not
"bumped", shows the bug. #691's own report is the other case: there
the merge base recorded a third commit below, and the pull conflicted.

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

Before: the monorepo changes `vendor/a/b/` with *c*:

```scrut
$ echo "c" >>vendor/a/b/file.txt &&
>   git commit -q -a -m "c: change b"
```

![The tree: the monorepo at c; vendor/a/ at l, then dashed c'; b/ at m, then dashed c'](bumped-after-an-edited-push-same-record-below-before.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-same-record-below-before.drawio.svg" l=$(git config --file vendor/a/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)
ok   bumped-after-an-edited-push-same-record-below-before.drawio.svg: a tree of 3 rows
```
-->

It pushes `vendor/a/b/`, without a bump:

```scrut
$ git splice push vendor/a/b
ok   vendor/a/b: pushed 8d3f563 to main
```

![The tree: the monorepo at c; vendor/a/ at l, then dashed c'; b/ at m, then c', solid](bumped-after-an-edited-push-same-record-below-pushed.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-same-record-below-pushed.drawio.svg" l=$(git config --file vendor/a/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)
ok   bumped-after-an-edited-push-same-record-below-pushed.drawio.svg: a tree of 3 rows
```
-->

## The edited push

The rebuild of `vendor/a/` has one commit after *l*, *c'*. Pushed as
an edited commit of its own, *q*, on top of *l*:

```scrut
$ R=$(git splice rebuild vendor/a) &&
>   l=$(git config --file vendor/a/.splice splice.commit) &&
>   Q=$(git commit-tree "$R^{tree}" -p "$l" -m "q: squashed") &&
>   git log --format=%s -1 "$Q"
q: squashed
```

```scrut
$ git splice push --rebuilt-commit "$Q" vendor/a
ok   vendor/a: pushed ef0077b to main
??   vendor/a: record ef0077b as the synced commit before the next change to it
     git splice pull --bump vendor/a
```

*q* records `b/` at *c'*, the commit the push of `b/` sent. The folder
still records *m*:

```scrut
$ git diff HEAD:vendor/a "$Q^{tree}" -- b/.splice
diff --git a/b/.splice b/b/.splice
index cd7515c..d462f31 100644
--- a/b/.splice
+++ b/b/.splice
@@ -1,5 +1,5 @@
 [splice]
-\tcommit = 11f4ee8add192d7107402c1806929cb2d393d5fb (escaped)
+\tcommit = 8d3f563c9320efc54eea13817067ee3d1a873d21 (escaped)
 \tid = 548ac82ad47ea22d (escaped)
 [upstream "origin"]
 \turl = https://git.example.com/b.git (escaped)
```

As lanes: *q* and the rebuild R branch off at *l*, which records `b/` at
*m*, as the monorepo's H does. Only *q* records *c'*:

![The monorepo's c, H. In the lane vendor/a/: l, U(H) and merge-base(R,T); on it q, T and main; beside it the dashed c', R. Inside it, vendor/a/b/: m, U(H) and U(l); then c', U(q), T and R](bumped-after-an-edited-push-same-record-below-lanes.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-same-record-below-lanes.drawio.svg" c=HEAD l="$l" q="$Q" m=$(git config --file vendor/a/b/.splice splice.commit)
ok   bumped-after-an-edited-push-same-record-below-lanes.drawio.svg: 6 commits, 9 arrows, 6 boxes, 2 lanes
```
-->

## The bump

Two of the three sides record *m*, so the merge takes *q*'s *c'*
without a conflict:

```scrut
$ git splice pull --bump -m "p: pull vendor/a" vendor/a
ok   vendor/a fetched
ok   vendor/a/b fetched
ok   vendor/a: pulled ef0077b
```

```scrut
$ git splice status
On branch main

  up to date  vendor/a
  up to date  vendor/a/b
```

The pull *p* changed both records, `vendor/a/` to *q* and `b/` to *c'*:

```scrut
$ git show --stat --format=%s HEAD
p: pull vendor/a

 vendor/a/.splice   | 2 +-
 vendor/a/b/.splice | 2 +-
 2 files changed, 2 insertions(+), 2 deletions(-)
```

![The tree: the monorepo at p; vendor/a/ at q; b/ at c'](bumped-after-an-edited-push-same-record-below-after.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-an-edited-push-same-record-below-after.drawio.svg" q="$Q"
ok   bumped-after-an-edited-push-same-record-below-after.drawio.svg: a tree of 3 rows
```
-->
