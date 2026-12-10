# Scenario: nested-splices, bumped above, not pushed below

As in [bumped above](README.md), but the monorepo pushes only
`vendor/a/`. Its upstream then records `b/` at a commit the upstream of
`b/` doesn't have yet, so the bump of `vendor/a/` keeps the record of
`b/`, and `status` shows `b/` ahead until it's pushed.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../../readme-setup.sh" && export GIT_CONFIG_COUNT=4 GIT_CONFIG_KEY_0="url.$UPSTREAM.insteadOf" GIT_CONFIG_VALUE_0=https://git.example.com/a.git GIT_CONFIG_KEY_1="url.$UPSTREAM-b.git.insteadOf" GIT_CONFIG_VALUE_1=https://git.example.com/b.git GIT_CONFIG_KEY_2=user.name GIT_CONFIG_VALUE_2=Test GIT_CONFIG_KEY_3=user.email GIT_CONFIG_VALUE_3=test@example.com
```
-->

[`setup.bash`](setup.bash) builds the state of the
[bumped above](README.md), with the outer upstream reached as
`https://git.example.com/a.git`:

```scrut
$ build_scenario scenario_bumped_above https://git.example.com/b.git https://git.example.com/a.git
```

Before: the monorepo changes `vendor/a/b/` with *c*:

```scrut
$ echo "c" >>vendor/a/b/file.txt &&
>   git commit -q -a -m "c: change b"
```

![The tree: the monorepo at c; vendor/a/ at l, then dashed c'; b/ at m, then dashed c'](not-pushed-below-before.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/not-pushed-below-before.drawio.svg" c=HEAD l=$(git config --file vendor/a/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)
ok   not-pushed-below-before.drawio.svg: a tree of 3 rows
```
-->

It pushes only `vendor/a/`, and bumps it:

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

`b/` stays at *m*, and is ahead:

```scrut
$ git config --file vendor/a/b/.splice splice.commit
11f4ee8add192d7107402c1806929cb2d393d5fb
```

```scrut
$ git splice status
On branch main

  up to date  vendor/a
  ahead 1     vendor/a/b
```

![The tree: the monorepo at d; vendor/a/ at c'; b/ at m, then dashed c'](not-pushed-below-bumped.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/not-pushed-below-bumped.drawio.svg" c=HEAD~1 d=HEAD m=$(git config --file vendor/a/b/.splice splice.commit)
ok   not-pushed-below-bumped.drawio.svg: a tree of 3 rows
```
-->

Pushing `vendor/a/b/` and bumping it records *c'*:

```scrut
$ git splice push vendor/a/b
ok   vendor/a/b: pushed 8d3f563 to main
```

```scrut
$ git splice pull --bump -m "e: bump vendor/a/b" vendor/a/b
ok   vendor/a/b fetched
ok   vendor/a/b: bumped the synced commit to 8d3f563
```

```scrut
$ git splice status
On branch main

  up to date  vendor/a
  up to date  vendor/a/b
```

After: both splices at *c'*:

![The tree: the monorepo at e; vendor/a/ at c'; b/ at c'](not-pushed-below-after.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/not-pushed-below-after.drawio.svg" c=HEAD~2 e=HEAD
ok   not-pushed-below-after.drawio.svg: a tree of 3 rows
```
-->
