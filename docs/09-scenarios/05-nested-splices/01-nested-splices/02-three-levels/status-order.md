# Scenario: status-order

A child's status depends on its enclosing splices: their contents and
tracking choices explain what it will pull or push. So `status` keeps each
subtree together, parents first. Sorting by urgency would move rows
between successive calls; stable tree order keeps each splice in the same
place while its state changes.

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
still show which splice needs a pull, and quiet rows are dimmed when
`color.status` colors the output. There is no blank line inside the subtree.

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

Run the default status before changing that splice:

```scrut
$ git splice status
On branch main

  ahead 1     vendor/a
  up to date  vendor/a/b
  behind 1    vendor/a/b/c
  behind 1    vendor/z
```

A local change makes `vendor/z/` diverged. Run the default status again:
the labels change, but the tree keeps its original path order:

```scrut
$ echo "other local" >vendor/z/local.txt &&
>   git add vendor/z/local.txt &&
>   git commit -q -m "other local"
```

```scrut
$ git splice status
On branch main

  ahead 1            vendor/a
  up to date         vendor/a/b
  behind 1           vendor/a/b/c
  ahead 1, behind 1  vendor/z
```

The diverged splice stays at `vendor/z/` below the same parents and child.
Its status label signals the problem without moving the row.

Explicit paths keep their given order among siblings. Parents still
precede children, even when the arguments name children first:

```scrut
$ git splice status vendor/z vendor/a/b/c vendor/a/b vendor/a
On branch main

  ahead 1, behind 1  vendor/z
  ahead 1            vendor/a
  up to date         vendor/a/b
  behind 1           vendor/a/b/c
```
