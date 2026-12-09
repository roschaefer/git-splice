# teammate-pushed: merged instead of rebased

> **Limitation.** This page shows behaviour `git-splice` keeps on purpose, and the way out. See [known bugs and limitations](../../99-known-bugs.md#limitations).

As in [the README](README.md), Alice pushed *b* to the monorepo and *b'*
to the upstream, and Bob's push of *c* is refused. Here Bob merges
Alice's *b* instead of rebasing onto it. The rebuild follows the
monorepo's first parents, so it copies the merge *m* as one more commit
with Alice's change, and the upstream gets that change twice.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_teammate_pushed
```

```scrut
$ echo "Bob's change" >vendor/a/bob.txt &&
>   git add vendor/a/bob.txt &&
>   git commit -q -m "c: Bob's change"
```

<div align="center">

![The monorepo's a and c, B at a and H at c; in vendor/a/, k, which is T, U(H) and U(B), and on top of it, dashed, c prime, R](before-the-push.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/before-the-push.drawio.svg"
ok   before-the-push.drawio.svg: 4 commits, 6 arrows, 4 boxes, 1 lanes
```
-->

### Merge the monorepo's `main`

```scrut
$ git fetch -q &&
>   git merge -q -m "m: merge Alice's change" origin/main
```

```scrut
$ git splice fetch vendor/a
ok   vendor/a fetched (main moved 2101c34..025503d)
```

R has *c'* and *m'*, the upstream has *b'*, so they diverged:

```scrut
$ git splice status
On branch main

  ahead 2, behind 1  vendor/a
```

<div align="center">

![The monorepo's a, c and m on main, and b, a child of a, merged into m; H at m, B at a; in vendor/a/, k, which is U(H) and U(B), with two children: dashed, c prime, with m prime on it, R, and b prime, T](merged-fetched.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/merged-fetched.drawio.svg" b=HEAD^2
ok   merged-fetched.drawio.svg: 8 commits, 12 arrows, 5 boxes, 1 lanes
```
-->

```scrut
$ git splice push vendor/a
!!   vendor/a: upstream has commits this branch lacks
!!   Failed: vendor/a
[1]
```

### Pull, then push

A pull records *b'*. A rebase is no way out once Bob has shared the
merge, and the pull works either way.

```scrut
$ git splice pull -m "p: pull vendor/a" vendor/a
ok   vendor/a fetched
ok   vendor/a: pulled 025503d
```

The folder already has *b'*'s files, so only `.splice` changes:

```scrut
$ git show --stat --format=%s HEAD
p: pull vendor/a

 vendor/a/.splice | 2 +-
 1 file changed, 1 insertion(+), 1 deletion(-)
```

<div align="center">

![The monorepo's a, c, m and p on main, b merged into m; H at p, B at a; in vendor/a/, k, which is U(B), with c prime and b prime, which is T and U(H); dashed, m prime on c prime and p prime merging m prime and b prime, R](merged-pulled.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/merged-pulled.drawio.svg" b=HEAD~1^2
ok   merged-pulled.drawio.svg: 10 commits, 15 arrows, 5 boxes, 1 lanes
```
-->

```scrut
$ git splice push vendor/a
ok   vendor/a: pushed 7986e78 to main
```

The upstream has Alice's change in *b'*, and again in *m'*:

```scrut
$ git -C "$UPSTREAM" log --graph --format=%s main
*   p: pull vendor/a
|\  
| * b: Alice's change
* | m: merge Alice's change
* | c: Bob's change
|/  
* k: seed
```

```scrut
$ git -C "$UPSTREAM" log --format=%s -G "Alice's change" main
m: merge Alice's change
b: Alice's change
```

<div align="center">

![The monorepo's a, c, m and p on main, and b, a child of a, merged into m; H at p and B at a; in vendor/a/, k with the children c prime and b prime, m prime on c prime, and p prime merging m prime and b prime; T and R at p prime, U(H) at b prime, U(B) at k](merged-and-pushed.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/merged-and-pushed.drawio.svg" b=HEAD~1^2
ok   merged-and-pushed.drawio.svg: 10 commits, 15 arrows, 5 boxes, 1 lanes
```
-->

[Rebasing onto `main`](README.md#rebase-onto-the-monorepos-main) instead
keeps Alice's *b'* the only copy of her change.
