# Scenario: nested-splices

One splice below another: the outer splice `vendor/a/` and the inner
splice `vendor/a/b/`. The outer upstream uses `git-splice` itself: it has
the inner upstream spliced in at `b/`, with a `b/.splice` of its own.
Cloning the outer upstream into the monorepo brings that `.splice` along,
so `vendor/a/b/` is a splice in the monorepo too.

- **Inner upstream** (`$UPSTREAM-b.git`, reached as
  `https://git.example.com/b.git`): *m* (`b seed`).
- **Outer upstream** (`$UPSTREAM`): *k* (`a seed`), then *l* (`add b`),
  which spliced the inner upstream in at `b/`.
- **Monorepo**: *a* (`add vendor/a`) cloned *l* into `vendor/a/`, and with it
  `vendor/a/b/`, from the inner upstream. Both are fetched.

Each push sends its folder without its own `.splice`. So the push of
`vendor/a/` sends `vendor/a/b/.splice` with the inner splice's files, and
in the outer upstream, `b/` stays a splice that `git-splice` can pull and
push there.
[The design](../../../07-design/03-upstreams.md#upstream-connections-must-not-become-ordinary-git-remotes)
explains why both repositories agree on the inner splice's state.

*l*'s `b/.splice` and the monorepo's `vendor/a/b/.splice` record the
same commit, *m*.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh" && export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0="url.$UPSTREAM-b.git.insteadOf" GIT_CONFIG_VALUE_0=https://git.example.com/b.git
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_nested_splices https://git.example.com/b.git
```

<div align="center">

![The monorepo's a; in the lane vendor/a/, a's upstream commits k and l; in vendor/a/b/, drawn inside it, b's upstream commit m, which l's b/.splice records](nested-splices.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/nested-splices.drawio.svg" \
>   a=HEAD k=refs/splices/upstream/heads/main~1 l=refs/splices/upstream/heads/main \
>   m=refs/splices/b/heads/main
ok   nested-splices.drawio.svg: 4 commits, 5 arrows, 4 boxes, 2 lanes
```
-->

Both splices are up to date:

```scrut
$ git splice status
On branch main

  up to date  vendor/a
  up to date  vendor/a/b
```

The monorepo's commit *n* changes `vendor/a/b/`. That's a change in
`vendor/a/` too, so both splices are ahead:

```scrut
$ echo "b local" >>vendor/a/b/file.txt &&
>   git commit -q -a -m "n: b local"
```

```scrut
$ git splice status
On branch main

  ahead 1  vendor/a
  ahead 1  vendor/a/b
```

As a tree: *n* is on top of each splice's synced commit, as the copy
*n'*, dashed: no upstream has it yet.

![The tree: the monorepo at n; vendor/a/ at l, then dashed n'; b/ at m, then the same](nested-changed.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/nested-changed.drawio.svg" n=HEAD l=$(git config --file vendor/a/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)
ok   nested-changed.drawio.svg: a tree of 3 rows
```
-->

Each push sends its own folder, bottom-up. A hook stops the push once
the inner upstream has its copy:

```scrut
$ git splice push vendor/a/b vendor/a --exec 'test "$GIT_SPLICE_EVENT" != after-push'
ok   vendor/a/b: pushed 8ba29ca to main
!!   --exec stopped push at after-push of vendor/a/b, what it did so far stays -- re-run push to go on
[1]
```

`b/`'s *n'* is solid now. `vendor/a/`'s isn't yet: its rebuild records
`b/` at the commit the inner upstream just got.

![The tree: the monorepo at n; vendor/a/ at l, then dashed n'; b/ at m, then n', solid](nested-pushed-b.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/nested-pushed-b.drawio.svg" n=HEAD l=$(git config --file vendor/a/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)
ok   nested-pushed-b.drawio.svg: a tree of 3 rows
```
-->

Run again, the outer upstream gets its copy too:

```scrut
$ git splice push vendor/a/b vendor/a
ok   vendor/a/b: nothing to push
ok   vendor/a: pushed 7d86ca5 to main
```

Both copies are solid:

![The tree: the monorepo at n; vendor/a/ at l, then n', solid; b/ at m, then the same](nested-pushed.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/nested-pushed.drawio.svg" n=HEAD l=$(git config --file vendor/a/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)
ok   nested-pushed.drawio.svg: a tree of 3 rows
```
-->

The inner upstream got the change without `.splice`:

```scrut
$ git -C "$UPSTREAM-b.git" ls-tree -r --name-only main
file.txt
```

The outer upstream gets it too, with `b/.splice`:

```scrut
$ git -C "$UPSTREAM" ls-tree -r --name-only main
b/.splice
b/file.txt
file.txt
```

As lanes: each upstream has its copy of *n*, *n'*, which is T and R. The
monorepo still records *l* and *m*, its synced commits: a push doesn't
move them.

![The monorepo's a and n, H at n. In the lane vendor/a/, k, then l, U(H), then n', solid, T and R. Inside it, vendor/a/b/: m, U(H), which l records, then n', solid, T and R](nested-pushed-lanes.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/nested-pushed-lanes.drawio.svg" a=HEAD~1 n=HEAD \
>   k=$(git config --file vendor/a/.splice splice.commit)~1 l=$(git config --file vendor/a/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)
ok   nested-pushed-lanes.drawio.svg: 7 commits, 9 arrows, 5 boxes, 2 lanes
```
-->

## The outer upstream pulls the inner one

Someone working in the outer upstream pulls the inner upstream's new
commit there, and pushes the result. (`seed_bare_repo`, from
[`fixtures.bash`](../../../tests/helpers/fixtures.bash), commits a line to a file
of the inner upstream.)

```scrut
$ seed_bare_repo "$UPSTREAM-b.git" "b upstream change" main other.txt
```

```scrut
$ git clone -q "$UPSTREAM" ../a-work &&
>   git -C ../a-work -c user.name=Test -c user.email=test@example.com splice pull b &&
>   git -C ../a-work push -q origin main
ok   b fetched
ok   b: pulled 00d06b4
```

Meanwhile, the monorepo has a new commit in `vendor/a/b/`:

```scrut
$ echo "b local 2" >>vendor/a/b/file.txt && git commit -q -a -m "b local 2"
```

Pulling `vendor/a/` brings in `b/.splice` as the outer upstream has it,
with a newer synced commit. `pull` fetches the splices below `vendor/a/`
too, so that commit is there:

```scrut
$ git splice pull vendor/a
ok   vendor/a fetched (main moved 7d86ca5..d4d8d07)
ok   vendor/a/b fetched (main moved 8ba29ca..00d06b4)
ok   vendor/a: pulled d4d8d07
```

The pull records the inner splice's new synced commit. Its unpushed
commit is kept, and the next push joins it with the change in the inner
upstream:

```scrut
$ git splice status
On branch main

  ahead 2  vendor/a
  ahead 2  vendor/a/b
```

```scrut
$ git splice push vendor/a/b
ok   vendor/a/b: pushed 789eb59 to main
```

```scrut
$ git -C "$UPSTREAM-b.git" log --graph --format=%s main
*   splice: pull vendor/a from main at d4d8d07
|\  
| * b upstream change
* | b local 2
|/  
* n: b local
* b seed
```

`b/` has pushed its copy of the pull, *p'*; `vendor/a/` still has its own
*p'* to push, which records `b/` at that new commit.

![The tree: the monorepo at p; vendor/a/ at a2, then dashed p'; b/ at b2, then p', solid](nested-end.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/nested-end.drawio.svg" p=HEAD a2=$(git config --file vendor/a/.splice splice.commit) b2=$(git config --file vendor/a/b/.splice splice.commit)
ok   nested-end.drawio.svg: a tree of 3 rows
```
-->

As lanes: the outer upstream has *o*, its pull of the inner upstream's
*u*, on top of *n'*. That's T and U(H) of `vendor/a/`, and R is *p'*, the
copy of the monorepo's pull, which merges *o* with the dashed *n2'*. In
`vendor/a/b/`, the push joined *n2'* and *u* in *p'*, T and R; *u* is
U(H), the commit *o* records.

![The monorepo's a, n, n2 and p, H at p. In the lane vendor/a/: k, l, n', then o on n', T and U(H), and the dashed n2' on n'; the dashed p' merges n2' and o, R. Inside it, vendor/a/b/: m, n', then u and n2' on n'; p' merges them, T and R; u is U(H), which o records](nested-pulled-lanes.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/nested-pulled-lanes.drawio.svg" a=HEAD~3 n=HEAD~2 n2=HEAD~1 p=HEAD \
>   o=$(git config --file vendor/a/.splice splice.commit) k=$(git config --file vendor/a/.splice splice.commit)~3 l=$(git config --file vendor/a/.splice splice.commit)~2 u=$(git config --file vendor/a/b/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)~2
ok   nested-pulled-lanes.drawio.svg: 15 commits, 19 arrows, 5 boxes, 2 lanes
```
-->

If the monorepo had pulled `vendor/a/b/` as well, to a different commit,
the pull of `vendor/a/` would have conflicted. The
[three-level conflict scenario](02-three-levels/every-level-conflicts.md)
shows how to resolve such conflicts from the outside in.

Once the monorepo has pushed a change in `vendor/a/b/`, another monorepo
that splices the outer upstream in rebuilds the inner splice's history up
to the clone from the outer upstream, so the inner splice's first change
there goes on top of the pushed one:
[spliced into another monorepo](spliced-elsewhere.md). That history comes
from the splice above with the newest last pull, even two levels up
([three levels](02-three-levels/README.md)); not where the outer upstream has
another splice at `b/` ([replaced above](replaced-above.md)); and it
doesn't drop what the inner upstream got from the monorepo directly
([pushed and made above](pushed-and-made-above.md)).

A pull of `vendor/a/` can move `vendor/a/b/` to a synced commit the inner
upstream has dropped from its branches; the pull of `vendor/a/b/` then
fetches it by its hash
([dropped below](dropped-below.md)). If the inner upstream deleted it, the pull
fails, and so does a retry ([gone below](gone-below.md)).
