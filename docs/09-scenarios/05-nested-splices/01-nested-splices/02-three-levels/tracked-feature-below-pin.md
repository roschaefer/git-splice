# Scenario: tracked-feature-below-pin

A pin supplies no branch name, but it must not prevent a feature selected
explicitly below it from passing down to further nested splices.

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds three levels of splices:

```scrut
$ build_scenario scenario_three_levels
```

Pin `vendor/a/` and give `vendor/a/b/c/` its own default branch.
`vendor/a/b/` has no recorded default branch: it cannot inherit one from
its pinned parent.

```scrut
$ git -C "$UPSTREAM" tag v1 main &&
>   git config --file vendor/a/.splice upstream.origin.default-pin v1 &&
>   git config --file vendor/a/b/c/.splice upstream.origin.default-branch main &&
>   git add vendor/a/.splice vendor/a/b/c/.splice &&
>   git commit -q -m "pin ancestor and record deepest default"
```

Without a choice of its own, the middle splice refuses:

```scrut
$ git splice status
!!   vendor/a/b follows the default branch of vendor/a, which pins the tag 'v1'
     record one for vendor/a/b:
     git config --file vendor/a/b/.splice upstream.<name>.default-branch <branch>
[1]
```

Select `development` explicitly in `vendor/a/b/`, with a change waiting
on that branch in the upstream of `vendor/a/b/c/`:

```scrut
$ git -C "$UPSTREAM-b.git" branch development main &&
>   seed_bare_repo "$UPSTREAM-c.git" "deep feature" development &&
>   git splice fetch --branch development --track vendor/a/b
ok   vendor/a/b fetched
ok   vendor/a/b: 'main' tracks 'development' from now on
```

Fetch all three upstreams before inspecting their targets together:

```scrut
$ git splice fetch
ok   vendor/a fetched
ok   vendor/a/b fetched
ok   vendor/a/b/c fetched
```

```scrut
$ git splice status
On branch main

  ahead 1   vendor/a -> tags/v1
  ahead 1   vendor/a/b -> development    tracked on main, local
  behind 1  vendor/a/b/c -> development  branch inherited from vendor/a/b
```

The effective branch is `development`, regardless of the unavailable
default. `vendor/a/b/c/` inherits that feature and can pull it:

```scrut
$ git splice pull vendor/a/b/c
ok   vendor/a/b/c fetched
ok   vendor/a/b/c: pulled d012d64
```

```scrut
$ tail -1 vendor/a/b/c/file.txt
deep feature
```

```scrut
$ git splice status
On branch main

  ahead 2     vendor/a -> tags/v1
  ahead 2     vendor/a/b -> development    tracked on main, local
  up to date  vendor/a/b/c -> development  branch inherited from vendor/a/b
```

The enclosing splices are ahead because the nested configuration and
content changed; their selected targets remain visible alongside the child.

Before the fix, selecting the deepest splice tried to resolve the middle
splice's default branch through the pin and refused. An explicit feature
choice must remain usable without that default; the deepest splice's
recorded default is still available for PR comparisons.
