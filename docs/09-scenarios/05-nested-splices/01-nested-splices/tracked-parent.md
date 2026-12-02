# Scenario: tracked-parent

The monorepo is on `feature`, but `vendor/a/` tracks `main`. Its nested
splice `vendor/a/b/` should select the same branch as in a standalone
checkout of the upstream of `vendor/a/` on `main`
([#613](https://github.com/roschaefer/git-splice/issues/613)).

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds the two nested splices:

```scrut
$ build_scenario scenario_nested_splices
```

Give `vendor/a/b/` a different default branch, `child-main`, and commit
the setting before switching to `feature`:

```scrut
$ git -C "$UPSTREAM-b.git" branch child-main main &&
>   git config --file vendor/a/b/.splice upstream.origin.default-branch child-main &&
>   git add vendor/a/b/.splice &&
>   git commit -q -m "record child's default" &&
>   git switch -q -c feature
```

## A parent's default selects the child's default

Tracking `main` for `vendor/a/` selects `child-main` in `vendor/a/b/`,
rather than carrying `feature` down from the root:

```scrut
$ git splice fetch --branch main --track vendor/a &&
>   git splice fetch vendor/a/b
ok   vendor/a fetched
ok   vendor/a: 'feature' tracks 'main' from now on
ok   vendor/a/b fetched
```

```scrut
$ git splice status
On branch feature

  ahead 1     vendor/a -> main          tracked on feature, local

  up to date  vendor/a/b -> child-main  branch inherited from vendor/a
```

The parent is ahead because we changed its child's `.splice`.
The `branch inherited from vendor/a` hint explains where the selection
comes from. Tracking is local to this clone; another clone needs its own
tracking choices.

## A parent's feature name passes down

Create a `development` branch in both upstreams and track it for
`vendor/a/`:

```scrut
$ git -C "$UPSTREAM" branch development main &&
>   git -C "$UPSTREAM-b.git" branch development child-main &&
>   git splice fetch --branch development --track vendor/a &&
>   git splice fetch vendor/a/b
ok   vendor/a fetched
ok   vendor/a: 'feature' tracks 'development' from now on
ok   vendor/a/b fetched
```

```scrut
$ git splice status
On branch feature

  ahead 1     vendor/a -> development    tracked on feature, local

  up to date  vendor/a/b -> development  branch inherited from vendor/a
```

`vendor/a/b/` now selects `development` too. This repeats at each nesting
level; a middle splice's override becomes the selection its children
inherit ([three levels below a pin](02-three-levels/tracked-feature-below-pin.md)).

## A child's override wins on the root branch

Track `review` for `vendor/a/b/` while the monorepo is still on `feature`:

```scrut
$ git -C "$UPSTREAM-b.git" branch review child-main &&
>   git splice fetch --branch review --track vendor/a/b
ok   vendor/a/b fetched
ok   vendor/a/b: 'feature' tracks 'review' from now on
```

```scrut
$ git splice status
On branch feature

  ahead 1     vendor/a -> development  tracked on feature, local

  up to date  vendor/a/b -> review     tracked on feature, local
```

The override belongs to root branch `feature`, even though the parent
selects `development`. A one-off `--branch` also takes precedence.
Removing the override restores inheritance:

```scrut
$ git splice fetch --no-track vendor/a/b
ok   vendor/a/b fetched
ok   vendor/a/b: 'feature' no longer tracks 'review'
```

```scrut
$ git splice status
On branch feature

  ahead 1     vendor/a -> development    tracked on feature, local

  up to date  vendor/a/b -> development  branch inherited from vendor/a
```

## A missing feature stays missing

Delete the child's `development` branch upstream and fetch again:

```scrut
$ git -C "$UPSTREAM-b.git" branch -D development &&
>   git splice fetch vendor/a/b
Deleted branch development (was 11f4ee8).
ok   vendor/a/b fetched
```

```scrut
$ git splice status
On branch feature

  ahead 1                        vendor/a -> development    tracked on feature, local

  unchanged, no upstream branch  vendor/a/b -> development  branch inherited from vendor/a
```

The sync target remains `development`; `child-main` only supplies the PR
comparison. A missing feature never silently redirects syncing to the
default branch.

A pinned parent supplies no branch name. Its child needs its own recorded
default target or an explicit tracking choice
([default pins](../../04-upstreams/06-default-pin/README.md),
[feature inheritance below a pin](02-three-levels/tracked-feature-below-pin.md)).
