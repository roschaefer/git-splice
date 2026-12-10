# Scenario: nested-splices, a bump after a push above

A bump of the splice above records the commit its push sent. That
commit records the splice below too, at the commit the rebuild of that
splice is. Where the upstream below has that commit, the bump records
it below as well. Where it doesn't, because the splice below wasn't
pushed yet, the bump keeps the record below, and `status` shows the
splice below ahead.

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

![The tree: the monorepo at c; vendor/a/ at l, then dashed c'; b/ at m, then dashed c'](bumped-after-a-push-before.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-a-push-before.drawio.svg" c=HEAD l=$(git config --file vendor/a/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)
ok   bumped-after-a-push-before.drawio.svg: a tree of 3 rows
```
-->

## The splice below pushed first

It pushes `vendor/a/b/`, then `vendor/a/`, and bumps `vendor/a/`:

```scrut
$ git splice push vendor/a/b
ok   vendor/a/b: pushed 8d3f563 to main
```

```scrut
$ git splice push vendor/a
ok   vendor/a: pushed c73d51c to main
```

```scrut
$ git splice pull --bump -m "d: bump vendor/a" vendor/a
ok   vendor/a fetched
ok   vendor/a/b fetched
ok   vendor/a: bumped the synced commit to c73d51c
```

The bump records `b/` at *c'*, the commit the push of `b/` sent, so a
bump of `b/` has nothing left to record:

```scrut
$ git config --file vendor/a/b/.splice splice.commit
8d3f563c9320efc54eea13817067ee3d1a873d21
```

```scrut
$ git splice pull --bump vendor/a/b
ok   vendor/a/b fetched
ok   vendor/a/b: nothing to bump
     already synced at 8d3f563
```

![The tree: the monorepo at d; vendor/a/ at c'; b/ at c'](bumped-after-a-push-bumped.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-a-push-bumped.drawio.svg" c=HEAD~1 d=HEAD
ok   bumped-after-a-push-bumped.drawio.svg: a tree of 3 rows
```
-->

## The splice below not pushed yet

It changes `vendor/a/b/` again with *e*, and this time pushes only
`vendor/a/`, then bumps it:

```scrut
$ echo "e" >>vendor/a/b/file.txt &&
>   git commit -q -a -m "e: change b again"
```

```scrut
$ git splice push vendor/a
ok   vendor/a: pushed 55abf37 to main
```

```scrut
$ git splice pull --bump -m "f: bump vendor/a" vendor/a
ok   vendor/a fetched
ok   vendor/a/b fetched
ok   vendor/a: bumped the synced commit to 55abf37
```

The upstream of `b/` doesn't have *e'* yet, so the bump keeps `b/` at
*c'*, and `b/` is ahead:

```scrut
$ git config --file vendor/a/b/.splice splice.commit
8d3f563c9320efc54eea13817067ee3d1a873d21
```

```scrut
$ git splice status
On branch main

  up to date  vendor/a
  ahead 1     vendor/a/b
```

![The tree: the monorepo at f; vendor/a/ at e'; b/ at c', then dashed e'](bumped-after-a-push-ahead.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-a-push-ahead.drawio.svg" c=HEAD~3 e=HEAD~1 f=HEAD
ok   bumped-after-a-push-ahead.drawio.svg: a tree of 3 rows
```
-->

Pushing `vendor/a/b/` and bumping it records *e'*:

```scrut
$ git splice push vendor/a/b
ok   vendor/a/b: pushed d5a2678 to main
```

```scrut
$ git splice pull --bump -m "g: bump vendor/a/b" vendor/a/b
ok   vendor/a/b fetched
ok   vendor/a/b: bumped the synced commit to d5a2678
```

```scrut
$ git splice status
On branch main

  up to date  vendor/a
  up to date  vendor/a/b
```

After: both splices at *e'*:

![The tree: the monorepo at g; vendor/a/ at e'; b/ at e'](bumped-after-a-push-after.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped-after-a-push-after.drawio.svg" e=HEAD~2 g=HEAD
ok   bumped-after-a-push-after.drawio.svg: a tree of 3 rows
```
-->
