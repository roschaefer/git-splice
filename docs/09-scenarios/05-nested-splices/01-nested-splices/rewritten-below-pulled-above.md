# Scenario: nested-splices, a rewrite below pulled from above

> **Known bug, [#633](https://github.com/roschaefer/git-splice/issues/633).** This page shows what `git-splice` does today, bug included. See [known bugs and limitations](../../99-known-bugs.md#known-bugs).

The inner upstream rewrites a commit that the outer upstream and the
monorepo have both pulled. The outer upstream pulls the rewrite, and the
monorepo gets it from there, with one pull of `vendor/a/`. The monorepo
has nothing of its own in `vendor/a/b/`, but its rebuild refuses, as if
the pull had mixed changes of its own into the rewrite. From the next
change in `vendor/a/b/` on, `status` and `push` fail.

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

<div align="center">

![The monorepo's a, H; in the lane vendor/a/, a's upstream commits k and l, T and U(H) at l; in vendor/a/b/, drawn inside it, b's upstream commit m, T, U(H) and U(l)](rewrite-below-before.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/rewrite-below-before.drawio.svg" \
>   a=HEAD k=refs/splices/a/heads/main~1 l=refs/splices/a/heads/main \
>   m=refs/splices/b/heads/main
ok   rewrite-below-before.drawio.svg: 4 commits, 4 arrows, 3 boxes, 2 lanes
```
-->

## Both pull a change below

The inner upstream has a new commit:

```scrut
$ git clone -q https://git.example.com/b.git ../b-work &&
>   echo "b change" >>../b-work/file.txt &&
>   git -C ../b-work commit -q -a -m "c: change b" &&
>   git -C ../b-work push -q origin main
```

Someone working in the outer upstream pulls it there, in a clone:

```scrut
$ git clone -q https://git.example.com/a.git ../a-work
```

The next commands run in that clone:

```scrut
$ cd ../a-work
```

```scrut
$ git splice pull -m "q: pull b" b
ok   b fetched
ok   b: pulled 6719655
```

```scrut
$ git push -q origin main
```

The next commands run in the monorepo again:

```scrut
$ cd ../monorepo
```

```scrut
$ git splice pull -m "p: pull vendor/a" vendor/a
ok   vendor/a fetched (main moved ddf42f3..e5442c1)
ok   vendor/a/b fetched (main moved 11f4ee8..6719655)
ok   vendor/a: pulled e5442c1
```

*p* records *q* in `vendor/a/`, and *c* in `vendor/a/b/`, as *q* does:

<div align="center">

![The monorepo's a and p, H at p; in the lane vendor/a/, a's upstream commits k, l and q, T and U(H) at q; in vendor/a/b/, drawn inside it, b's upstream commits m and c, T, U(H) and U(q) at c](rewrite-below-pulled.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/rewrite-below-pulled.drawio.svg" \
>   a=HEAD~1 k=refs/splices/a/heads/main~2 l=refs/splices/a/heads/main~1 \
>   m=refs/splices/b/heads/main~1
ok   rewrite-below-pulled.drawio.svg: 7 commits, 7 arrows, 3 boxes, 2 lanes
```
-->

## The inner upstream rewrites its change

The inner upstream rewords *c* into *d*, and force-pushes:

```scrut
$ git -C ../b-work commit -q --amend -m "d: change b, reworded" &&
>   git -C ../b-work push -q --force origin main
```

The outer upstream pulls the rewrite:

```scrut
$ cd ../a-work
```

```scrut
$ git splice pull -m "r: pull b again" b
ok   b fetched (main moved 6719655..cd461a8)
ok   b: recorded cd461a8 as the synced commit -- the folder already has its files
```

```scrut
$ git push -q origin main
```

## The monorepo pulls the rewrite from above

```scrut
$ cd ../monorepo
```

```scrut
$ git splice pull -m "s: pull vendor/a again" vendor/a
ok   vendor/a fetched (main moved e5442c1..8f653c5)
ok   vendor/a/b fetched (main moved 6719655..cd461a8)
ok   vendor/a: pulled 8f653c5
```

One commit, *s*, moves `vendor/a/b/` from *c* to *d*, across the
rewrite. No upstream branch has *c* any more. The folder has *d*'s files,
and nothing of the monorepo's own:

<div align="center">

![The monorepo's a, p and s, H at s; in the lane vendor/a/, a's upstream commits k, l, q and r, U(p) at q, T and U(H) at r; in vendor/a/b/, drawn inside it, b's upstream commit m, and on top of it, side by side, c, dashed, U(p) and U(q), and d, T, U(H) and U(r)](rewrite-below-rewritten.drawio.svg)

</div>

<!--
```scrut
$ c="$(git show HEAD~1:vendor/a/b/.splice | git config --file - splice.commit)" &&
>   check_drawing "$TESTDIR/rewrite-below-rewritten.drawio.svg" \
>   a=HEAD~2 k=refs/splices/a/heads/main~3 l=refs/splices/a/heads/main~2 \
>   m=refs/splices/b/heads/main~1 c="$c"
ok   rewrite-below-rewritten.drawio.svg: 10 commits, 12 arrows, 5 boxes, 2 lanes
```
-->

`status` still reports both splices up to date:

```scrut
$ git splice status
On branch main

  up to date  vendor/a
  up to date  vendor/a/b
```

The rebuild of `vendor/a/b/` refuses. *c* isn't in *d*'s history, and
the upstream rewrote it away, so it takes *s* for a commit with changes
of its own. Joining *c* and *d* would publish *c* again, so the rebuild
is right not to join them. But *s*'s folder is *d*, so the rebuild could
be *d*, as after a pull of a force-push straight into `vendor/a/b/`:

```scrut
$ git splice rebuild vendor/a/b
!!   vendor/a/b: 82c7a82 records cd461a8, which the upstream rewrote from 6719655, and has changes of its own -- commit the folder's changes on top of the upstream branch yourself, push them there, then pull: the rebuild would publish the rewritten-away commits again
[1]
```

## A change below

The monorepo changes `vendor/a/b/`:

```scrut
$ echo "b local" >>vendor/a/b/file.txt &&
>   git commit -q -a -m "e: change vendor/a/b"
```

<div align="center">

![The monorepo's a, p, s and e, H at e; in the lane vendor/a/, a's upstream commits k, l, q and r, U(p) at q, T and U(H) at r; in vendor/a/b/, drawn inside it, b's upstream commit m, and on top of it c, dashed, U(p) and U(q), and d, T, U(H) and U(r); no R, as the rebuild fails](rewrite-below-changed.drawio.svg)

</div>

<!--
```scrut
$ c="$(git show HEAD~2:vendor/a/b/.splice | git config --file - splice.commit)" &&
>   check_drawing "$TESTDIR/rewrite-below-changed.drawio.svg" \
>   a=HEAD~3 k=refs/splices/a/heads/main~3 l=refs/splices/a/heads/main~2 \
>   m=refs/splices/b/heads/main~1 c="$c"
ok   rewrite-below-changed.drawio.svg: 11 commits, 13 arrows, 5 boxes, 2 lanes
```
-->

`status` now needs the rebuild of `vendor/a/b/`, and fails with its
refusal:

```scrut
$ git splice status
!!   vendor/a/b: 82c7a82 records cd461a8, which the upstream rewrote from 6719655, and has changes of its own -- commit the folder's changes on top of the upstream branch yourself, push them there, then pull: the rebuild would publish the rewritten-away commits again
[1]
```

So do both pushes, of `vendor/a/b/` and of the splice around it:

```scrut
$ git splice push vendor/a/b
!!   vendor/a/b: 82c7a82 records cd461a8, which the upstream rewrote from 6719655, and has changes of its own -- commit the folder's changes on top of the upstream branch yourself, push them there, then pull: the rebuild would publish the rewritten-away commits again
!!   Failed: vendor/a/b
[1]
```

```scrut
$ git splice push vendor/a
!!   vendor/a/b: 82c7a82 records cd461a8, which the upstream rewrote from 6719655, and has changes of its own -- commit the folder's changes on top of the upstream branch yourself, push them there, then pull: the rebuild would publish the rewritten-away commits again
!!   Failed: vendor/a
[1]
```
