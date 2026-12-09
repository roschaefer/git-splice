# Scenario: bumped-on-a-feature-branch, signed before the bump

> **Limitation.** This page shows behaviour `git-splice` keeps on purpose, and the way out. See [known bugs and limitations](../../99-known-bugs.md#limitations).

As in [the README](README.md), a bump on a feature branch records the
pull request's commit, and the library deletes the branch. There, a
fresh clone of the monorepo makes the commit again from the monorepo's
history. Here the library's maintainer signed the commit before the
bump. `git-splice` never signs a rebuilt commit, since a signature would
make each rebuild differ, so no rebuild gives the signed one. In a clone
that can't fetch it, the commands that need it stop, and `pull` offers
only ways out that give up one side, until a repository that still has
the commit shares it.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_bumped_on_a_feature_branch &&
>   MONOREPO="$PWD" && MAINTAINER="$(dirname "$PWD")/maintainer"
```

A feature, pushed to the library's `feature` branch, its pull request:

```scrut
$ git switch -q -c feature &&
>   echo "an option" >>vendor/a/file.txt &&
>   git commit -qam "b: an option"
```

```scrut
$ git splice push vendor/a
??   vendor/a: no local record of upstream's 'feature' branch
     attempting push
ok   vendor/a: pushed 2237ea9 to feature
```

The library's `feature` has *b'*, the copy of *b*:

<div align="center">

![The monorepo's a and b, B at a and H at b; in vendor/a/, x, which is main and U(B), and on top of it b prime, which is T and R](pushed.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/pushed.drawio.svg" \
>   x=refs/splices/upstream/heads/main
ok   pushed.drawio.svg: 4 commits, 6 arrows, 4 boxes, 1 lanes
```
-->

### The maintainer signs it

The library's maintainer signs the pull request's commit with an SSH
key, which only the maintainer has, and pushes it back. The signed
commit, *s*, has the pushed commit's files and message, but another hash:

```scrut
$ git clone -q "$UPSTREAM" "$MAINTAINER" &&
>   cd "$MAINTAINER" &&
>   git config user.name "Maintainer" &&
>   git config user.email "maintainer@example.com" &&
>   ssh-keygen -q -t ed25519 -N "" -C maintainer -f ../maintainer-key &&
>   git config gpg.format ssh &&
>   git config user.signingkey ../maintainer-key.pub
```

```scrut
$ git switch -q feature &&
>   git commit -q --amend --no-edit -S &&
>   git push -q --force origin feature
```

Back in the monorepo, a fetch sees *s* on `feature`. The rebuild is
still *b'*, which no upstream branch has now:

```scrut
$ cd "$MONOREPO" && git splice fetch vendor/a
ok   vendor/a fetched \(feature moved 2237ea9\.\.[0-9a-f]{7}\) (regex)
```

*b'* and *s* have the same files, so `status` finds nothing to do:

```scrut
$ git splice status
On branch feature

  up to date  vendor/a
```

<div align="center">

![The monorepo's a and b, B at a and H at b; in vendor/a/, x, which is main and U(B), with two children: dashed, b prime, R, and s, T](signed.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/signed.drawio.svg" \
>   x=refs/splices/upstream/heads/main s=refs/splices/upstream/heads/feature
ok   signed.drawio.svg: 5 commits, 8 arrows, 5 boxes, 1 lanes
```
-->

### The bump records the signed commit

The folder has *s*'s files, so the bump only records *s*:

```scrut
$ git splice pull --bump -m "c: bump vendor/a" vendor/a
ok   vendor/a fetched
ok   vendor/a: recorded [0-9a-f]{7} as the synced commit (regex)
     the folder already has its files
```

<div align="center">

![The monorepo's a, b and c, H and B at c; in vendor/a/, x on main, which is U(a), and on top of it s on feature, which is T, R, U(H) and U(B)](signed-and-bumped.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/signed-and-bumped.drawio.svg" \
>   x=refs/splices/upstream/heads/main s=refs/splices/upstream/heads/feature
ok   signed-and-bumped.drawio.svg: 5 commits, 6 arrows, 3 boxes, 1 lanes
```
-->

The monorepo merges `feature`, and the library squash-merges the pull
request as *q*, deletes its branch, and goes on with *f*:

```scrut
$ git switch -q main && git merge -q --no-ff -m "d: merge feature" feature
```

```scrut
$ cd "$MAINTAINER" &&
>   git switch -q main &&
>   git merge -q --squash feature
Squash commit -- not updating HEAD
```

```scrut
$ git commit -q -m "q: an option (#1)" &&
>   git push -q origin main :feature
```

```scrut
$ echo "a further change" >other.txt &&
>   git add other.txt &&
>   git commit -q -m "f: a further change" &&
>   git push -q origin main
```

The monorepo that bumped fetches them. *s* is on no upstream branch any
more, but the monorepo has it, and still records it:

```scrut
$ cd "$MONOREPO" && git splice fetch vendor/a
ok   vendor/a fetched (main moved e859a6b..9a6b441)
```

<div align="center">

![The monorepo's a and d on main, d merging b and c, H and B at d; in vendor/a/, x with the children q and, dashed, s, which is R, U(H) and U(B); f on q, which is T](squash-merged.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/squash-merged.drawio.svg" \
>   x=refs/splices/upstream/heads/main~2 \
>   s="$(git config --file vendor/a/.splice splice.commit)" \
>   b=HEAD^2~1 c=HEAD^2
ok   squash-merged.drawio.svg: 8 commits, 10 arrows, 3 boxes, 1 lanes
```
-->

Nothing upstream refers to *s* any more, and the library's `gc` removes
it:

```scrut
$ git -C "$UPSTREAM" gc -q --prune=now
```

### A fresh clone stops

```scrut
$ cd "$(dirname "$MONOREPO")" &&
>   git clone -q "file://$MONOREPO" colleague &&
>   cd colleague &&
>   git config user.name "Colleague" &&
>   git config user.email "colleague@example.com"
```

The fetch can't get *s*, and the rebuild doesn't make it again:

```scrut
$ git splice fetch vendor/a
ok   vendor/a fetched
\?\?   vendor/a: could not fetch commit [0-9a-f]{7} from upstream (regex)
```

```scrut
$ git splice status
On branch main

  \?\? synced commit [0-9a-f]{7} isn't here  vendor/a  run 'git splice fetch vendor/a', or check that upstream has it (regex)
```

`push` stops the same way:

```scrut
$ git splice push vendor/a
\?\?   vendor/a: synced commit [0-9a-f]{7} isn't here (regex)
     fetch it, or check that upstream has it:
     git splice fetch vendor/a
!!   Failed: vendor/a
[1]
```

`pull` takes the missing
synced commit for unrelated history, and offers to pick a side. Its last
way, `push --force`, would overwrite the library's `main`:

```scrut
$ git splice pull vendor/a
ok   vendor/a fetched
\?\?   vendor/a: could not fetch commit [0-9a-f]{7} from upstream (regex)
!!   vendor/a: its synced commit [0-9a-f]{7} isn't on its upstream any more (regex)
??   vendor/a: upstream and the splice share no history
     pick a side:

  # keep the upstream version, discarding local changes under vendor/a:
  git rm -r -q -- vendor/a && git commit -m 'remove vendor/a'
  git splice clone -- $UPSTREAM vendor/a

  # OR: keep both, resolving every file that differs as a conflict:
  git rm -q -- vendor/a/.splice && git commit -m 'unsplice vendor/a'
  git splice clone --merge -- $UPSTREAM vendor/a

  # OR: keep the monorepo version, overwriting upstream's branch:
  git splice push --force -- vendor/a

!!   Failed: vendor/a
[1]
```

### The way out: share the signed commit

The monorepo that bumped still has *s*, but no ref there reaches it
since its fetch pruned `feature`, so its own `gc` removes *s* once
`gc.pruneExpire` has passed, two weeks by default
([`.splice` doesn't keep it](../03-squash-merged-pull/feature-branch-deleted.md)).
Until then, a tag there keeps it, and the clone fetches the tag:

```scrut
$ s="$(git config --file vendor/a/.splice splice.commit)" &&
>   git -C "$MONOREPO" tag synced-vendor-a "$s"
```

```scrut
$ git fetch -q origin tag synced-vendor-a
```

```scrut
$ git splice pull -m "e: pull vendor/a" vendor/a
ok   vendor/a fetched
ok   vendor/a: pulled 9a6b441
```

```scrut
$ git splice status
On branch main

  up to date  vendor/a
```

<div align="center">

![The colleague's monorepo: a, d and e on main, d merging b and c, H and B at e; in vendor/a/, x with the children q and, dashed, s, which is U(d); f on q, which is T, R, U(H) and U(B)](pulled-after-the-tag.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/pulled-after-the-tag.drawio.svg" \
>   x=refs/splices/upstream/heads/main~2 s=synced-vendor-a \
>   b=HEAD~1^2~1 c=HEAD~1^2
ok   pulled-after-the-tag.drawio.svg: 9 commits, 11 arrows, 3 boxes, 1 lanes
```
-->

Without a repository that has *s*, the clone has only the ways `pull`
offered. A bump on `main` after the library's merge, rather than on
`feature`, records a commit the library keeps
([when not to bump](../../../04-advanced-workflows/03-bump.md#when-not-to-bump)).
