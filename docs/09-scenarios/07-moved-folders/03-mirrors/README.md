# Scenario: mirrors

Two paths with the same [id](../../../03-concepts/03-splice-identity.md)
are mirrors, meant to have the same files. Here `vendor/a/` gets a mirror,
and `third_party/a/`, cloned from the same upstream, stays independent.
[What mirrors would need](../../../07-design/07-going-forward/01-mirrors.md) from
`git-splice` is a separate page.

## Keeping mirrors alike

Edit one copy, push it, and pull every mirror before merging.
`git splice status` and `git splice push` say when mirrors' files differ.
Compare mirrors in CI without their own `.splice` files, using
`git diff --quiet HEAD:vendor/a HEAD:vendor/a-copy -- ':!.splice'`.
It exits nonzero when the copies differ. The
[drift example](#a-mirror-drifts) below shows the difference and checks
that the mirrors match after syncing.
If both copies changed, a pull merges the changes; resolve any remaining
difference before treating them as mirrors again.

Use `git splice clone` for a copy that should have its own history.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_mirrors
```

```scrut
$ git splice clone https://git.example.com/a.git vendor/a
===  vendor/a: fetching https://git.example.com/a.git
ok   vendor/a: cloned bde4164 from main
```

```scrut
$ git splice clone https://git.example.com/a.git third_party/a
===  third_party/a: fetching https://git.example.com/a.git
ok   third_party/a: cloned bde4164 from main
```

### A copy shares the id

A plain copy takes `.splice` along:

```scrut
$ cp -r vendor/a vendor/a-copy &&
>   git add vendor/a-copy &&
>   git commit -q -m "copy vendor/a"
```

```scrut
$ git grep 'id = ' -- '*/.splice' | tr '\t' ' '
third_party/a/.splice: id = 9cbe29027f507b0e
vendor/a-copy/.splice: id = 224f2c2563d3b6f7
vendor/a/.splice: id = 224f2c2563d3b6f7
```

That makes `vendor/a-copy/` a mirror of `vendor/a/`. If the copy should go
its own way, use `git splice clone` instead: same files, same synced
commit, its own id.

Mirrors with different upstreams would only fight the tool, so don't change
a copy's URL.

Commands work on a path and never compare ids across paths, so each
mirror is pulled and pushed on its own:

```scrut
$ git splice status
On branch main

  up to date  third_party/a
  up to date  vendor/a-copy
  up to date  vendor/a
```

You can also get the same id twice without copying anything: when two
upstreams contain the same nested splice, both bring its `.splice` into
the monorepo. Two upstreams that each cloned the library themselves give
it two ids, as in the [diamond](../../05-nested-splices/03-diamond/README.md).

### A mirror drifts

Nothing keeps mirrors alike. The upstream moves on, and only `vendor/a/`
is pulled:

```scrut
$ seed_bare_repo "$UPSTREAM" "upstream change"
```

```scrut
$ git splice pull vendor/a
ok   vendor/a fetched (main moved bde4164..6045a98)
ok   vendor/a: pulled 6045a98
```

```scrut
$ git splice status
On branch main

  behind 1    third_party/a
  behind 1    vendor/a-copy  files differ from mirror vendor/a
  up to date  vendor/a       files differ from mirror vendor/a-copy
```

`status` says `vendor/a-copy/` is behind, the same as for `third_party/a/`,
which may stay behind, and that the two mirrors differ. To see how,
compare the two paths in `HEAD` without their `.splice`:

```scrut
$ git diff --stat HEAD:vendor/a HEAD:vendor/a-copy -- ':!.splice'
 file.txt | 1 -
 1 file changed, 1 deletion(-)
```

Pulling the copy resolves it:

```scrut
$ git splice pull vendor/a-copy
ok   vendor/a-copy fetched
ok   vendor/a-copy: pulled 6045a98
```

```scrut
$ git diff --quiet HEAD:vendor/a HEAD:vendor/a-copy -- ':!.splice' && echo "mirrors"
mirrors
```

```scrut
$ git splice status
On branch main

  behind 1    third_party/a

  up to date  vendor/a-copy
  up to date  vendor/a
```

### More than two mirrors

A third copy joins the two:

```scrut
$ cp -r vendor/a vendor/a-copy-2 &&
>   git add vendor/a-copy-2 &&
>   git commit -q -m "copy vendor/a again"
```

The upstream moves on again, and only `vendor/a/` is pulled:

```scrut
$ seed_bare_repo "$UPSTREAM" "second upstream change"
```

```scrut
$ git splice pull vendor/a
ok   vendor/a fetched (main moved 6045a98..1fb5b86)
ok   vendor/a: pulled 1fb5b86
```

Each mirror names every mirror whose files differ from its own:

```scrut
$ git splice status
On branch main

  behind 2    third_party/a
  behind 1    vendor/a-copy-2  files differ from mirror vendor/a
  behind 1    vendor/a-copy    files differ from mirror vendor/a
  up to date  vendor/a         files differ from mirrors vendor/a-copy-2, vendor/a-copy
```

`push` gives the same warning:

```scrut
$ git splice push vendor/a
??   vendor/a: files differ from mirrors vendor/a-copy-2, vendor/a-copy
ok   vendor/a: nothing to push
```

```scrut
$ git splice pull vendor/a-copy
ok   vendor/a-copy fetched
ok   vendor/a-copy: pulled 1fb5b86
```

Once `vendor/a-copy/` matches `vendor/a/`, only `vendor/a-copy-2/` is left
over:

```scrut
$ git splice status
On branch main

  behind 2    third_party/a
  behind 1    vendor/a-copy-2  files differ from mirrors vendor/a-copy, vendor/a
  up to date  vendor/a-copy    files differ from mirror vendor/a-copy-2
  up to date  vendor/a         files differ from mirror vendor/a-copy-2
```

A push doesn't move U(H), so a mirror that pushed a change has an older
U(H) than one that pulled it, with the same files
([diamond](../../05-nested-splices/03-diamond/README.md)). The mirror
comparison excludes their own `.splice`, so recording the push with
`git splice pull --bump` is not needed to clear a mirror warning.
A nested splice's `.splice` remains part of its enclosing mirror's files.

### Mirrors that swap paths

Mirrors are one splice, so the rebuild can't tell them apart: after they
swap paths, a push can publish what a mirror removed
([mirrors that swap paths](swapped-paths.md)), or undo an upstream
commit one of them pulled
([after one pulled](swapped-after-a-pull.md)).

### Which mirror a move came from

Once two paths have one id, the id alone can't say where a move came
from. A commit that adds `c/` and removes both `a/` and `b/`, which had
the same id, is a move from the one with more unchanged files. On a tie,
`libs/a/` comes from `vendor/a/`, the path with its name. Without one,
it's no move, and the splice's history starts there.
