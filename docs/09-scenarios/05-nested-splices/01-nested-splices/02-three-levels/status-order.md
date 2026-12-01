# Scenario: status-order

A child needing a pull should stay beside the parent splices that explain
its context. Urgency orders independent subtrees; it does not detach a
nested splice from its parents.

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds three nested splices:

```scrut
$ build_scenario scenario_three_levels
```

Change the outer splice locally and the deepest upstream independently:

```scrut
$ echo "parent local" >>vendor/a/file.txt &&
>   git commit -qam "parent local" &&
>   seed_bare_repo "$UPSTREAM-c.git" "deep upstream" &&
>   git splice fetch
ok   vendor/a fetched
ok   vendor/a/b fetched
ok   vendor/a/b/c fetched (main moved 0bfc154..72193a8)
```

```scrut
$ git splice status
On branch main

  ahead 1     vendor/a
  up to date  vendor/a/b
  behind 1    vendor/a/b/c
```

The quiet middle splice stays between its parent and child. Status labels
still show which splice needs a pull, and quiet rows are dimmed in a
terminal. There is no blank line inside the subtree.

Add an independent splice that also needs a pull:

```scrut
$ make_bare_repo "$UPSTREAM-other.git" &&
>   seed_bare_repo "$UPSTREAM-other.git" "other seed" >/dev/null &&
>   git splice clone "$UPSTREAM-other.git" vendor/z &&
>   seed_bare_repo "$UPSTREAM-other.git" "other upstream" &&
>   git splice fetch vendor/z
===  vendor/z: fetching $UPSTREAM-other.git
ok   vendor/z: cloned 392cf1d from main
ok   vendor/z fetched (main moved 392cf1d..5a7e39c)
```

Both subtrees have a splice that is `behind 1`. Naming `vendor/z/` first
keeps it first when their urgency is equal:

```scrut
$ git splice status vendor/z vendor/a/b/c vendor/a/b vendor/a
On branch main

  behind 1    vendor/z
  ahead 1     vendor/a
  up to date  vendor/a/b
  behind 1    vendor/a/b/c
```

Both subtrees have a splice that is `behind 1`, so their urgency is equal.
With ties, the input order is preserved; within each subtree, parents
still precede their children.

A local change makes `vendor/z/` diverged, which is more urgent than the
pull below `vendor/a/`. Its whole subtree now comes first:

```scrut
$ echo "other local" >vendor/z/local.txt &&
>   git add vendor/z/local.txt &&
>   git commit -q -m "other local"
```

```scrut
$ git splice status
On branch main

  ahead 1, behind 1  vendor/z
  ahead 1            vendor/a
  up to date         vendor/a/b
  behind 1           vendor/a/b/c
```
