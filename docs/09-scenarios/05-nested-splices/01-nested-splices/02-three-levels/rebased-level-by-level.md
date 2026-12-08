# Scenario: nested-splices, three levels: rebased one level at a time

`git splice pull --rebase --recursive vendor/a` pulls the same way as
[pulled one level at a time](pulled-level-by-level.md), but under the
monorepo's own commits: it pulls each level, top-down, at the last
pull, and then rebases the commits since onto that pull, once. The
innermost upstream and the monorepo change the same file, so the
conflict comes up once, when the monorepo's own commit is replayed.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../../readme-setup.sh" && export GIT_CONFIG_COUNT=5 GIT_CONFIG_KEY_0="url.$UPSTREAM-b.git.insteadOf" GIT_CONFIG_VALUE_0=https://git.example.com/b.git GIT_CONFIG_KEY_1="url.$UPSTREAM-c.git.insteadOf" GIT_CONFIG_VALUE_1=https://git.example.com/c.git GIT_CONFIG_KEY_2=user.name GIT_CONFIG_VALUE_2=Test GIT_CONFIG_KEY_3=user.email GIT_CONFIG_VALUE_3=test@example.com GIT_CONFIG_KEY_4=core.editor GIT_CONFIG_VALUE_4=true
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_three_levels https://git.example.com/b.git https://git.example.com/c.git
```

The inner upstream and the monorepo change the same file:

```scrut
$ git clone -q https://git.example.com/c.git ../c-work &&
>   echo "c upstream" >>../c-work/file.txt &&
>   git -C ../c-work commit -q -am "c upstream" &&
>   git -C ../c-work push -q origin main
```

```scrut
$ echo "c local" >>vendor/a/b/c/file.txt &&
>   git commit -q -am "c local"
```

```scrut
$ git splice fetch vendor/a vendor/a/b vendor/a/b/c
ok   vendor/a fetched
ok   vendor/a/b fetched
ok   vendor/a/b/c fetched (main moved 0bfc154..68ea527)
```

<!--
```scrut
$ monorepo="$PWD" s="$(git rev-parse HEAD~1)" c="$(git rev-parse HEAD)" &&
>   k="$(git config --file vendor/a/.splice splice.commit)" &&
>   l="$(git config --file vendor/a/b/.splice splice.commit)" &&
>   n="$(git config --file vendor/a/b/c/.splice splice.commit)" &&
>   u="$(git rev-parse refs/splices/c/heads/main)"
```
-->

Before the pull, each splice is at its synced commit, *k*, *l* and *n*.
The monorepo's *c* changed the innermost folder, so each level's rebuild
has a copy of it, *c'*, on top, which the next push would carry over.
Only the innermost upstream moved on, to *u*:

![The tree: the monorepo at c, outlined orange; vendor/a/ at k, then dashed c', outlined orange; b/ at l, then the same; c/ at n, then the same](levels-tree-before.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/levels-tree-before.drawio.svg" c="$c" k="$k" l="$l" n="$n"
ok   levels-tree-before.drawio.svg: a tree of 4 rows
```
-->

## The pull

The pull goes at `add vendor/a`, the last commit that changed a
`.splice` in the tree, where `vendor/a/b/c/` has its synced commit's
files, so it takes *u* without a conflict. *c* conflicts when it's
rebased onto the pull:

```scrut
$ git splice pull --rebase --recursive vendor/a
ok   vendor/a fetched
ok   vendor/a/b fetched
ok   vendor/a/b/c fetched
ok   vendor/a: nothing to pull
ok   vendor/a/b: nothing to pull
ok   vendor/a/b/c: pulled 68ea527
Auto-merging vendor/a/b/c/file.txt
CONFLICT (content): Merge conflict in vendor/a/b/c/file.txt
error: could not apply *... c local (glob)
Could not apply *... # c local (glob)
!!   conflict while rebasing onto the pull
     resolve it, then:
     git rebase --continue
     or to give up:
     git rebase --abort
[1]
```

While *c* is replayed, red as it conflicts, `HEAD` is the pull, *p*: `c/` is at *u*, and each level above has *p'*, which records the new commit below it:

![The tree at the pull, p, outlined blue, while c is replayed: c after it, outlined red, replayed and conflicting; vendor/a/ at k, then dashed p', outlined blue; b/ at l, then the same; c/ at u, outlined blue, with no commits of its own](rebased-at-the-conflict.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/rebased-at-the-conflict.drawio.svg" c="$c" k="$k" l="$l" u="$u" p=HEAD
ok   rebased-at-the-conflict.drawio.svg: a tree of 4 rows
```
-->

As lanes: `main` is still at *c*, and the pull *p* is beside it, on
*s*. The rebuilds have *p'*, and nothing of *c* yet:

![The monorepo's history: s, then c, outlined red, replayed and conflicting, with main at it, and beside it p, outlined blue, where HEAD is detached. Below, one lane per splice, each with its upstream's main: vendor/a/ k, then the dashed copy p'; vendor/a/b/ l, then p'; vendor/a/b/c/ n, then u. u and the copies of p are outlined blue](rebased-at-the-conflict-lanes.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/rebased-at-the-conflict-lanes.drawio.svg" s="$s" c=main p=HEAD k="$k" l="$l" n="$n" u="$u"
ok   rebased-at-the-conflict-lanes.drawio.svg: 9 commits, 9 arrows, 4 boxes, 3 lanes
```
-->

```scrut
$ printf 'c seed\nc local\nc upstream\n' >vendor/a/b/c/file.txt &&
>   git add vendor/a/b/c/file.txt &&
>   git rebase --continue >/dev/null
```

*c* is on top of the pull now:

```scrut
$ git log --format=%s -3
c local
splice: pull vendor/a/b/c from main at 68ea527
add vendor/a
```

![The tree: the monorepo at c; vendor/a/ at k, then dashed c', outlined blue; b/ at l, then the same; c/ at u, then dashed c', outlined blue: each level's rebuild has the rebased c on top](rebased-pulled.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/rebased-pulled.drawio.svg" k="$k" l="$l" u="$u" p=HEAD~1 c=HEAD
ok   rebased-pulled.drawio.svg: a tree of 4 rows
```
-->

## Pushed

```scrut
$ git splice push --all
ok   vendor/a/b/c: pushed e561e61 to main
ok   vendor/a/b: pushed 5bf7de9 to main
ok   vendor/a: pushed 5ce8aa1 to main
```

After the push, each upstream has *c'*, so it's solid; the monorepo still records *k*, *l* and *u*:

![The tree after the push: the monorepo at c; vendor/a/ at k, then c', solid; b/ at l, then the same; c/ at u, then the same](rebased-tree-pushed.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/rebased-tree-pushed.drawio.svg" k="$k" l="$l" u="$u" c=HEAD
ok   rebased-tree-pushed.drawio.svg: a tree of 4 rows
```
-->

Each upstream records the commit the one inside it has now:

```scrut
$ git -C "$UPSTREAM-b.git" show main:c/.splice | git config --file - splice.commit | cut -c1-7 &&
>   git -C "$UPSTREAM-c.git" rev-parse --short main
e561e61
e561e61
```

```scrut
$ git -C "$UPSTREAM" show main:b/.splice | git config --file - splice.commit | cut -c1-7 &&
>   git -C "$UPSTREAM-b.git" rev-parse --short main
5bf7de9
5bf7de9
```

```scrut
$ git splice status
On branch main

  up to date  vendor/a
  up to date  vendor/a/b
  up to date  vendor/a/b/c
```

The same state as lanes: the pull, *p'*, below *c'* in the two upstreams above, and in `c/`, *c'* on *u*: no merge, the monorepo's change replayed on top:

![The monorepo's s, p and c, H at c; in vendor/a/, k, U(H), then p' and c', T and R; in vendor/a/b/, l, U(H), then p' and c', T and R; in vendor/a/b/c/, n, then u, U(H), and c' on u, T and R](rebased-lanes-pushed.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/rebased-lanes-pushed.drawio.svg" s="$s" k="$k" l="$l" n="$n" u="$u" p=HEAD~1 c=HEAD
ok   rebased-lanes-pushed.drawio.svg: 12 commits, 15 arrows, 7 boxes, 3 lanes
```
-->
