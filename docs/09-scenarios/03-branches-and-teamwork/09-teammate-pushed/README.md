# Scenario: teammate-pushed

Alice and Bob each work in a clone of the monorepo. Alice changed the
library, *b*, pushed the monorepo, and then pushed the splice. Bob, in
this monorepo, changes the library too, before he has fetched since Alice's pushes.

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

Bob's change, *c*:

```scrut
$ echo "Bob's change" >vendor/a/bob.txt &&
>   git add vendor/a/bob.txt &&
>   git commit -q -m "c: Bob's change"
```

Bob's clone hasn't fetched since Alice's push, so it knows *k* as the
upstream's newest commit:

<div align="center">

![The monorepo's a and c, B at a and H at c; in vendor/a/, k, which is T, U(H) and U(B), and on top of it, dashed, c prime, R](before-the-push.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/before-the-push.drawio.svg"
ok   before-the-push.drawio.svg: 4 commits, 6 arrows, 4 boxes, 1 lanes
```
-->

### The push is refused

The upstream has Alice's *b'* now, which Bob's rebuild doesn't, so Git
refuses the push:

```scrut
$ git splice push vendor/a
To $UPSTREAM
 ! [rejected]        8c05d20782fd9b517b5b2309f25f76697f3b4fdc -> main (fetch first)
error: failed to push some refs to '$UPSTREAM'
!!   vendor/a: push failed
!!   Failed: vendor/a
[1]
```

A fetch shows it:

```scrut
$ git splice fetch vendor/a
ok   vendor/a fetched (main moved 2101c34..025503d)
```

```scrut
$ git splice status
On branch main

  ahead 1, behind 1  vendor/a
```

*c'* and Alice's *b'* both build on *k*:

<div align="center">

![The monorepo's a and c, B at a and H at c; in vendor/a/, k, which is U(H) and U(B), with two children: dashed, c prime, R, and b prime, T](fetched.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/fetched.drawio.svg" \
>   "b'=refs/splices/a/heads/main"
ok   fetched.drawio.svg: 5 commits, 8 arrows, 5 boxes, 1 lanes
```
-->

### Rebase onto the monorepo's `main`

Bob takes Alice's *b* from the monorepo, the way he would without a
splice, and replays *c* on top:

```scrut
$ git pull -q --rebase
```

```scrut
$ git log --format=%s
c: Bob's change
b: Alice's change
a: clone vendor/a
initial commit
```

R builds on *b'* now:

<div align="center">

![The monorepo's a, b and c, B at a and H at c; in vendor/a/, k, which is U(H) and U(B), b prime on it, which is T, and on top, dashed, c prime, R](rebased.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/rebased.drawio.svg"
ok   rebased.drawio.svg: 6 commits, 9 arrows, 5 boxes, 1 lanes
```
-->

The rebuild copies *b* to the very commit Alice pushed: same tree, same
parent, same message, author, committer and dates. So the push is a fast-forward:

```scrut
$ git splice push vendor/a
ok   vendor/a: pushed f1aba9d to main
```

```scrut
$ git -C "$UPSTREAM" log --format=%s main
c: Bob's change
b: Alice's change
k: seed
```

<div align="center">

![The monorepo's a, b and c, B at a and H at c; in vendor/a/, k, b prime and c prime; T and R at c prime, U(H) and U(B) at k](rebased-and-pushed.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/rebased-and-pushed.drawio.svg"
ok   rebased-and-pushed.drawio.svg: 6 commits, 8 arrows, 4 boxes, 1 lanes
```
-->

A merge instead of the rebase
[publishes Alice's change twice](merged.md).
