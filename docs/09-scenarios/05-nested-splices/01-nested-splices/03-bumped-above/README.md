# Scenario: nested-splices, bumped above

A push of `vendor/a/` sends a rebuild, and that rebuild records `b/` at
the commit the rebuild of `b/` is: the commit the push of `b/` sent, or
will send. The folder in the monorepo still records `b/` at its synced
commit, which can be older. So when `pull --bump vendor/a` records what
the push of `vendor/a/` sent, it takes that commit's record of `b/` as
well, where the upstream of `b/` already has it. Otherwise `b/` would
stay behind its upstream while `status` says it's up to date, and a
later bump of `b/` would still have something to record.

| Before `pull --bump vendor/a` | `b/` after it | Scenario |
| --- | --- | --- |
| `b/` pushed, then `vendor/a/` | the commit the push of `b/` sent | this page |
| only `vendor/a/` pushed | kept; `status` shows `b/` ahead | [not pushed below](not-pushed-below.md) |
| `b/` pushed after a bump, then `vendor/a/` pushed as an edited commit | the commit the push of `b/` sent | [edited push](edited-push.md) |
| `b/` pushed but never bumped, then `vendor/a/` pushed as an edited commit | the commit the push of `b/` sent | [edited push, never bumped below](edited-push-never-bumped-below.md) |

An edited commit, from `push --rebuilt-commit`, isn't part of the
rebuild's history, so before
[#691](https://github.com/roschaefer/git-splice/issues/691) the bump
merged it instead, and that merge could conflict in `b/.splice`.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../../readme-setup.sh" && export GIT_CONFIG_COUNT=4 GIT_CONFIG_KEY_0="url.$UPSTREAM.insteadOf" GIT_CONFIG_VALUE_0=https://git.example.com/a.git GIT_CONFIG_KEY_1="url.$UPSTREAM-b.git.insteadOf" GIT_CONFIG_VALUE_1=https://git.example.com/b.git GIT_CONFIG_KEY_2=user.name GIT_CONFIG_VALUE_2=Test GIT_CONFIG_KEY_3=user.email GIT_CONFIG_VALUE_3=test@example.com
```
-->

[`setup.bash`](setup.bash) builds the state of the
[parent scenario](../README.md), with the outer upstream reached as
`https://git.example.com/a.git`:

```scrut
$ build_scenario scenario_bumped_above https://git.example.com/b.git https://git.example.com/a.git
```

Before: the monorepo changes `vendor/a/b/` with *c*:

```scrut
$ echo "c" >>vendor/a/b/file.txt &&
>   git commit -q -a -m "c: change b"
```

![The tree: the monorepo at c; vendor/a/ at l, then dashed c'; b/ at m, then dashed c'](before.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/before.drawio.svg" c=HEAD l=$(git config --file vendor/a/.splice splice.commit) m=$(git config --file vendor/a/b/.splice splice.commit)
ok   before.drawio.svg: a tree of 3 rows
```
-->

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
ok   vendor/a/b: bumped the synced commit to 8d3f563
     vendor/a records it at c73d51c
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

After: both splices at *c'*:

![The tree: the monorepo at d; vendor/a/ at c'; b/ at c'](bumped.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/bumped.drawio.svg" c=HEAD~1 d=HEAD
ok   bumped.drawio.svg: a tree of 3 rows
```
-->
