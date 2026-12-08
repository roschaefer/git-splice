# Scenario: cycle

> **Limitation.** This page shows behaviour `git-splice` keeps on purpose, and the way out. See [known bugs and limitations](../../99-known-bugs.md#limitations).

The upstream of `vendor/a/` splices in the monorepo, so the monorepo
contains a copy of itself, which contains a copy of itself, and so on: a
*cycle*. A package manager can allow cycles, since it installs each
package once. A splice contains its files, though, and a
[nested](../../../03-concepts/04-nesting.md) `.splice` is one of them, so
a cycle is an endless tree of folders. The repeated
[id](../../../03-concepts/03-splice-identity.md) shows it.

```text
      M ──> A
      ^     │
      └─────┘   A's upstream splices M in at i/
```

**Not refused.** A recursive pull, and `pull --all`, stops at a copy
of a splice it's inside when it reaches one, but nothing refuses a
cycle, and a pull that names the copy pulls it. The stop comes
one level late, since the monorepo has no `.splice` of its own: here,
`vendor/a/i/` is a copy of the monorepo, but nothing above it has its
id. Refusing an upstream URL that is one of the monorepo's remotes
would show it a level earlier, but it would also refuse harmless
remotes, e.g. one kept from a `git subtree` workflow, and miss the
same repository under another URL
([#86](https://github.com/roschaefer/git-splice/issues/86)). The way
out is in the upstream: [remove the copy there](#the-way-out-remove-the-copy-upstream),
and undo a push of the copy.

- **Monorepo** (published as `https://git.example.com/m.git`):
  `vendor/a/`, a splice of the upstream below.
- **Upstream of `vendor/a/`** (`https://git.example.com/a.git`): `seed`,
  then `add i`, which spliced the monorepo in at `i/`, with `vendor/a/`
  in it.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_cycle
```

### Every pull nests one more copy

The first pull brings in the upstream's `i/`, a copy of the monorepo
with `vendor/a/` in it:

```scrut
$ git splice pull vendor/a
ok   vendor/a fetched (main moved bde4164..885fc31)
ok   vendor/a: pulled 885fc31
ok   vendor/a/i fetched
ok   vendor/a/i/vendor/a fetched
```

```scrut
$ git grep 'id = ' -- '*/.splice' | tr '\t' ' '
vendor/a/.splice: id = 224f2c2563d3b6f7
vendor/a/i/.splice: id = 0ceff458bb3bb1f7
vendor/a/i/vendor/a/.splice: id = 224f2c2563d3b6f7
```

`vendor/a/i/vendor/a/` has the id of `vendor/a/`, above it: the cycle.

`pull --all` goes down the tree, pulling each splice below the one
above it, and stops at a copy of a splice it's inside: pulling
`vendor/a/i/vendor/a/` would bring in another copy below it, and that
one the next. So the pull ends, and the tree stays as deep as it is:

```scrut
$ git splice pull --all
ok   vendor/a fetched
ok   vendor/a/i fetched
ok   vendor/a/i/vendor/a fetched
ok   vendor/a: nothing to pull
ok   vendor/a/i: nothing to pull
ok   vendor/a/i/vendor/a: a copy of vendor/a, which it's inside
     not pulled
```

```scrut
$ git grep 'id = ' -- '*/.splice' | tr '\t' ' '
vendor/a/.splice: id = 224f2c2563d3b6f7
vendor/a/i/.splice: id = 0ceff458bb3bb1f7
vendor/a/i/vendor/a/.splice: id = 224f2c2563d3b6f7
```

Once the monorepo is pushed, the `i/` splices sync with a version that
has every level so far, so a pull nests them all once more. The copies
of the nested `.splice` files then conflict, as both sides pulled them
to different commits
([nested conflicts](../01-nested-splices/02-three-levels/every-level-conflicts.md)).

### The monorepo pushes to itself

`vendor/a/i/` is a splice of the monorepo's own upstream. So its push
sends a copy of the monorepo, from when the upstream of `vendor/a/` last
pulled it, to the monorepo's `main`. A change in the copy:

```scrut
$ echo "note" >vendor/a/i/note.txt &&
>   git add vendor/a/i/note.txt &&
>   git commit -q -m "note in i"
```

```scrut
$ git splice push vendor/a/i
ok   vendor/a/i: pushed a8eb2b9 to main
```

Nobody pushed the monorepo since the setup, so this was a fast-forward.
The monorepo's upstream now has the copy as `main`, which is neither the
monorepo's history nor its tree:

```scrut
$ git -C "$UPSTREAM-m" log --format=%s main
note in i
add vendor/a
initial commit
```

```scrut
$ git -C "$UPSTREAM-m" ls-tree --name-only main
note.txt
vendor
```

```scrut
$ git ls-tree --name-only HEAD
vendor
```

And the monorepo's own push is rejected:

```scrut
$ git push -q https://git.example.com/m.git main
To $UPSTREAM-m
 ! [rejected]        main -> main (non-fast-forward)
error: failed to push some refs to '$UPSTREAM-m'
hint: Updates were rejected because the tip of your current branch is behind
hint: its remote counterpart. If you want to integrate the remote changes,
hint: use 'git pull' before pushing again.
hint: See the 'Note about fast-forwards' in 'git push --help' for details.
[1]
```

### The way out: remove the copy upstream

The copy comes from the upstream of `vendor/a/`, so it goes there:

```scrut
$ git clone -q "$UPSTREAM" ../a-work &&
>   git -C ../a-work rm -q -r i &&
>   git -C ../a-work -c user.name=Test -c user.email=test@example.com commit -q -m "remove i" &&
>   git -C ../a-work push -q origin main
```

```scrut
$ git splice pull vendor/a
ok   vendor/a fetched (main moved 885fc31..c07f824)
ok   vendor/a/i fetched
ok   vendor/a/i/vendor/a fetched (main moved 885fc31..c07f824)
ok   vendor/a: pulled c07f824
```

```scrut
$ git grep 'id = ' -- '*/.splice' | tr '\t' ' '
vendor/a/.splice: id = 224f2c2563d3b6f7
```

Only the monorepo's own change in the copy stays, as a plain file:

```scrut
$ git ls-files vendor/a/i
vendor/a/i/note.txt
```

The push of the copy is still on the monorepo's upstream, so the
monorepo's own push is still rejected. That commit doesn't belong
there: its tree is the old copy. Put the monorepo's `main` back over
it, but only over that commit:

```scrut
$ git fetch -q https://git.example.com/m.git main &&
>   git log -1 --format=%s FETCH_HEAD
note in i
```

```scrut
$ git push -q --force-with-lease=main:FETCH_HEAD https://git.example.com/m.git main
```

```scrut
$ git -C "$UPSTREAM-m" log --format=%s main
splice: pull vendor/a from main at c07f824
note in i
splice: pull vendor/a from main at 885fc31
add vendor/a
initial commit
```

That's the monorepo's own history again. Its `note in i` is the
monorepo's commit that changed the copy, not the commit the copy's
push made.
