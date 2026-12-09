# Scenario: nested-splices, a fresh clone after a rewrite below

> **Known bug, [#643](https://github.com/roschaefer/git-splice/issues/643).** This page shows what `git-splice` does today, bug included. See [known bugs and limitations](../../99-known-bugs.md#known-bugs).

The monorepo pulls a rewrite below from above, as in
[a rewrite below pulled from above](rewritten-below-pulled-above.md), and
its rebuild of `vendor/a/b/` is the rewritten commit. A developer who
clones the monorepo after that can't rebuild `vendor/a/b/`: the rebuild
asks for the commit the rewrite removed, which no upstream has any more,
and a fetch can't get it. So their change below can't be pushed.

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

The steps follow [a rewrite below pulled from above](rewritten-below-pulled-above.md),
which draws each state: the inner upstream adds *c*, the outer upstream
pulls it with *q*, and the monorepo with *p*.

```scrut
$ git clone -q https://git.example.com/b.git ../b-work &&
>   echo "b change" >>../b-work/file.txt &&
>   git -C ../b-work commit -q -a -m "c: change b" &&
>   git -C ../b-work push -q origin main
```

```scrut
$ git clone -q https://git.example.com/a.git ../a-work &&
>   git -C ../a-work splice pull -m "q: pull b" b >/dev/null &&
>   git -C ../a-work push -q origin main
```

```scrut
$ git splice pull -m "p: pull vendor/a" vendor/a >/dev/null
```

The inner upstream rewords *c* into *d* and force-pushes; the outer
upstream pulls it with *r*, and the monorepo with *s*:

```scrut
$ git -C ../b-work commit -q --amend -m "d: change b, reworded" &&
>   git -C ../b-work push -q --force origin main
```

```scrut
$ git -C ../a-work splice pull -m "r: pull b again" b >/dev/null &&
>   git -C ../a-work push -q origin main
```

```scrut
$ git splice pull -m "s: pull vendor/a again" vendor/a >/dev/null
```

<div align="center">

![The monorepo's a, p and s, H at s; in the lane vendor/a/, a's upstream commits k, l, q and r, U(p) at q, T and U(H) at r; in vendor/a/b/, drawn inside it, b's upstream commit m, and on top of it, side by side, c, dashed, U(p) and U(q), and d, T, U(H) and U(r)](rewrite-below-rewritten.drawio.svg)

</div>

Here, the rebuild of `vendor/a/b/` is *d*:

```scrut
$ git splice rebuild vendor/a/b
cd461a893f7b396e91764d242be1ffa4be52702e
```

## A fresh clone

A developer clones the monorepo, and fetches its splices:

```scrut
$ git clone -q --no-local . ../fresh && cd ../fresh
```

```scrut
$ git splice fetch
ok   vendor/a fetched
ok   vendor/a/b fetched
```

The rebuild of `vendor/a/b/` needs *c*, which neither upstream has any
more, and the fetch it suggests can't get it:

```scrut
$ git splice rebuild vendor/a/b
!!   vendor/a/b: synced commit 6719655 isn't available locally
     to fetch it:
     git splice fetch vendor/a/b
[1]
```

```scrut
$ git splice fetch vendor/a/b
ok   vendor/a/b fetched
```

```scrut
$ git splice rebuild vendor/a/b
!!   vendor/a/b: synced commit 6719655 isn't available locally
     to fetch it:
     git splice fetch vendor/a/b
[1]
```

The developer changes `vendor/a/b/`:

```scrut
$ echo "b local" >>vendor/a/b/file.txt &&
>   git commit -q -a -m "e: change vendor/a/b"
```

```scrut
$ git splice status
!!   vendor/a/b: can't be rebuilt here, and the rebuild of the splice around it records it
     to fetch what it needs:
     git splice fetch vendor/a/b
[1]
```

That fetch is the one that didn't help above.

```scrut
$ git splice push vendor/a/b
!!   vendor/a/b: synced commit 6719655 isn't available locally
     to fetch it:
     git splice fetch vendor/a/b
!!   Failed: vendor/a/b
[1]
```

The fresh clone doesn't have *c*, and has no R for either splice: the
rebuild of `vendor/a/b/` stops where it needs *c*:

<div align="center">

![The monorepo's a, p, s and e, H at e; in the lane vendor/a/, a's upstream commits k, l, q and r, U(p) at q, T and U(H) at r; in vendor/a/b/, drawn inside it, b's upstream commit m, and d on top of it, T, U(H) and U(r); no c, and no R](rewrite-below-fresh-clone.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/rewrite-below-fresh-clone.drawio.svg" \
>   a=HEAD~3 k=refs/splices/a/heads/main~3 l=refs/splices/a/heads/main~2 \
>   m=refs/splices/b/heads/main~1
ok   rewrite-below-fresh-clone.drawio.svg: 10 commits, 11 arrows, 4 boxes, 2 lanes
```
-->
