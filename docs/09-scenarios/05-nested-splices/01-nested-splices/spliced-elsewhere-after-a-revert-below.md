# Scenario: nested-splices, spliced elsewhere after a revert below

As in [spliced elsewhere before the push below](spliced-elsewhere-before-the-push-below.md),
the monorepo pushes only `vendor/a/`, and another monorepo clones the
outer upstream before `vendor/a/b/` is pushed. Here `vendor/a/b/` has a
change, its revert and another change. The outer upstream records the
inner synced commit after the revert as the one before the change.
Recovery tries earlier records of that sync point, keeping the change
and its revert when rebuilding the last change. It accepts a recovered
commit only when its hash matches the recorded commit. The resulting
history is the same one a push of `vendor/a/b/` from the first monorepo
would send.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh" && export GIT_CONFIG_COUNT=3 GIT_CONFIG_KEY_0="url.$UPSTREAM-b.git.insteadOf" GIT_CONFIG_VALUE_0=https://git.example.com/b.git GIT_CONFIG_KEY_1=user.name GIT_CONFIG_VALUE_1=Other GIT_CONFIG_KEY_2=user.email GIT_CONFIG_VALUE_2=other@example.com
```
-->


[`setup.bash`](setup.bash) builds the state of the [README](README.md):

```scrut
$ build_scenario scenario_nested_splices https://git.example.com/b.git
```

As a tree: the monorepo at *a*, `vendor/a/` at *l*, and `b/` in it at *m*:

![The tree: the monorepo at a; vendor/a/ at l; b/ at m](elsewhere-before.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/elsewhere-before.drawio.svg" a=HEAD l=refs/splices/upstream/heads/main m=refs/splices/b/heads/main
ok   elsewhere-before.drawio.svg: a tree of 3 rows
```
-->

The monorepo changes `vendor/a/b/`, reverts the change, and changes it again,
in `b again`:

```scrut
$ echo "b first" >>vendor/a/b/file.txt &&
>   git commit -q -a -m "b first" &&
>   git checkout HEAD~1 -- vendor/a/b/file.txt &&
>   git commit -q -m "b revert" &&
>   echo "b again" >>vendor/a/b/file.txt &&
>   git commit -q -a -m "b again"
```

It pushes only `vendor/a/`:

```scrut
$ git splice push vendor/a
ok   vendor/a: pushed 3ff7143 to main
```

The outer upstream has a copy of each. The copy of `b revert` records *m* again in `b/.splice`, as the folder is *m*'s files again:

```scrut
$ git -C "$UPSTREAM" log --format="%h %s" main
3ff7143 b again
81e9d17 b revert
b0b40d6 b first
07512e3 add b
e1802cd a seed
```

```scrut
$ git -C "$UPSTREAM" show main~1:b/.splice | git config --file - splice.commit | cut -c1-7
1879be4
```

## Another monorepo splices the outer upstream in

```scrut
$ git init -q -b main ../other &&
>   cd ../other &&
>   git commit -q --allow-empty -m "other monorepo"
```

```scrut
$ git splice clone "$UPSTREAM" vendor/a >/dev/null && git splice fetch
ok   vendor/a fetched
ok   vendor/a/b fetched
```

*o* clones the outer upstream at *p*, so `vendor/a/b/` is at *c'*, which the inner upstream doesn't have:

![The tree: the other monorepo at o; vendor/a/ at p; b/ at c', which this clone makes again](elsewhere-cloned-after-a-revert-below.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/elsewhere-cloned-after-a-revert-below.drawio.svg" o=HEAD p=$(git config --file vendor/a/.splice splice.commit) c\'=$(git config --file vendor/a/b/.splice splice.commit)
ok   elsewhere-cloned-after-a-revert-below.drawio.svg: a tree of 3 rows
```
-->

```scrut
$ git splice status
??   vendor/a/b: synced commit 1a0d40f isn't on main -- made it again here: 1879be4 and 3 commits on top
On branch main

  ahead 3     vendor/a/b

  up to date  vendor/a
```

The clone can now push the same *c'* to the inner upstream:

```scrut
$ git splice push vendor/a/b
??   vendor/a/b: synced commit 1a0d40f isn't on main -- made it again here: 1879be4 and 3 commits on top
ok   vendor/a/b: pushed 1a0d40f to main
```

The recorded tree stays the same; the inner upstream now has *c'* too:

![The tree: the other monorepo at o; vendor/a/ at p; b/ at c', now also in the inner upstream](elsewhere-cloned-after-a-revert-below.drawio.svg)

<!--
```scrut
$ test "$(git -C "$UPSTREAM-b.git" rev-parse main)" = "$(git config --file vendor/a/b/.splice splice.commit)"
```

```scrut
$ check_drawing "$TESTDIR/elsewhere-cloned-after-a-revert-below.drawio.svg" o=HEAD p=$(git config --file vendor/a/.splice splice.commit) c\'=$(git config --file vendor/a/b/.splice splice.commit)
ok   elsewhere-cloned-after-a-revert-below.drawio.svg: a tree of 3 rows
```
-->
