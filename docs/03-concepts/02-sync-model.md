# Sync model

A splice's folder has two histories: the monorepo's, where it's a
folder, and its upstream's, where it's the whole repository. Commits
don't cross between them, changes do. This is the
[README](../../README.md)'s drawing, with letters for its names:

## Before the pull

<div align="center">

![Monorepo commits a to d, upstream commits k to n, and the rebuilt commits b' and d' on top of k: U(H) = U(B) = k](../09-scenarios/01-everyday-sync/01-sync-model/before-pull.drawio.svg)

</div>

The letters are nicknames: H for `HEAD`, B for the boundary, T for the
tracked upstream tip, and R for the rebuild. H is the monorepo commit whose
splice is being examined. From H, the model finds five other commits:

| Name | Meaning | Also called | Lives in |
|---|---|---|---|
| B | The [boundary](../06-command-reference/09-boundary.md), where the rebuild starts: usually the last pull ([where exactly](#where-b-is)). | *boundary* | the monorepo |
| U(H) | The synced commit: the upstream commit `.splice` records at `HEAD`. | | the upstream |
| U(B) | The upstream commit recorded by B's `.splice`. R starts there. Usually U(H). | | the upstream |
| T | The fetched tip of tracked(X), in `refs/splices/`: the branch [tracked](../09-scenarios/03-branches-and-teamwork/07-tracked-branch/README.md) for monorepo branch X, or the upstream branch named X. | *tracked*, *theirs* | the upstream |
| R | The [rebuild](../06-command-reference/10-rebuild.md), *ours*: the folder's history since B, rebuilt as upstream commits on top of U(B). | *rebuild*, *ours* | computed |

<!-- Build the scenario in the diagram; see `just docs-check`.
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../09-scenarios/readme-setup.sh" &&
>   source "$TESTDIR/../09-scenarios/01-everyday-sync/01-sync-model/setup.bash" &&
>   scenario_sync_model "$PWD/monorepo" "$UPSTREAM" &&
>   cd monorepo && scenario_built=1
```
-->

These commands locate the five commits in the diagram:

```scrut
$ B="$(git splice boundary lib)" &&
>   U_H="$(git config --file lib/.splice splice.commit)" &&
>   U_B="$(git config --blob "$B:lib/.splice" splice.commit)" &&
>   T="$(git rev-parse "splices/$(git splice key lib)/heads/main")" &&
>   R="$(git splice rebuild lib)" &&
>   git show -s --format='B: %s' "$B" &&
>   git show -s --format='U(H): %s' "$U_H" &&
>   git show -s --format='U(B): %s' "$U_B" &&
>   git show -s --format='T: %s' "$T" &&
>   git show -s --format='R: %s' "$R"
B: a
U(H): k
U(B): k
T: n
R: d
```

R is *d'*, the rebuilt copy of *d*: it keeps the original commit subject.

U(X) in `lib/` is the upstream commit recorded in `lib/.splice` at
monorepo commit *X*.

The sync point changes only when `.splice` changes, for example in a pull.
The monorepo commits between two such changes share the same sync point. A
pull commit *X* normally brought in U(X^)..U(X), the range between the
previous and new sync points. A push between them is the exception
([scenario](../09-scenarios/03-branches-and-teamwork/05-bisect-into-a-pull/01-after-a-push/README.md)).

## How R and T determine the status

R and T are two histories of the same folder, as upstream commits. How
they relate is the [sync state](../06-command-reference/README.md#output):

| R and T | `status` shows |
|---|---|
| the same files, or the same commit | `up to date` |
| T is an ancestor of R | `ahead N` |
| R is an ancestor of T | `behind N` |
| neither, but with a common ancestor | `ahead N, behind M` |
| no common ancestor | `!! unrelated history` |

In the drawing, R and T meet at *k*. R adds *b'* and *d'*, which a push
would send, and T adds *l*, *m* and *n*, which a pull would bring in:

```scrut
$ git splice status
On branch main

  ahead 2, behind 3  lib
```

[`log`](../06-command-reference/03-log.md) lists them:

```scrut
$ git splice log --graph lib
===  lib (main)
< d4da194 (R) d  (Test <test@example.com>)
< 9ec734f b  (Test <test@example.com>)
| > df79a48 (T) n  (Test <test@example.com>)
| > d34c417 m  (Test <test@example.com>)
| > 5ba0fc7 l  (Test <test@example.com>)
|/  
o ae8b31f k  (Test <test@example.com>)
```

U(H) and T may be missing: right after `init`, there's no U(H) yet, and R
starts as a root commit. T is missing when no upstream branch is recorded
locally. With no upstream key allocated, status can say `never fetched`.
With a key but no branch refs, it says `no upstream branches recorded`:
fetch may have failed or succeeded without any branches, or a push may
have allocated the key. Neither state prevents push from attempting
publication when the commits needed to rebuild are available.

A pull is a **three-way merge**, in the monorepo's layout:

- **base**: normally the newest commit R and T have in common,
  `git merge-base R T`; after an upstream rewrite, pull can use the fetched
  branch's [fork point](../09-scenarios/06-rewritten-history/04-patch-branch-rebased/README.md)
- **ours**: `HEAD`, with the folder as it is
- **theirs**: `HEAD` with T's files in the folder

Git merges them as usual. Only the folder differs between base and
theirs, so only the folder can conflict. The result is one ordinary
monorepo commit, which records T as the new U(H). It's the new B too,
unless it merged commits that were never pushed.

The base is usually U(H). After a push, it's the pushed commit: R contains
it, so the merge doesn't replay changes the upstream already has. That's
also why U(H) alone says little about where a splice stands. A push moves
T, and with it R's relation to T, but not U(H).

## Where B is

B is the newest commit on the monorepo's first-parent history that
changed `.splice` and whose folder is the upstream commit it recorded.
A pull that merged unpushed commits is not B because its folder also
contains those local changes. Two exceptions:

- **Where the splice starts**, its *mount* (its first `.splice`), B is
  that commit whatever its folder. The rebuild copies it too where its
  folder isn't U(B), e.g. after `init`. A `git mv` of the folder isn't a
  start: the rebuild follows it to the old path
  ([scenario](../09-scenarios/07-moved-folders/01-moved-with-unpushed-commits/README.md)).
- **For a nested splice**, B can be the last pull of the splice above,
  and R's history up to there comes from the upstream above, at its
  synced commit ([nesting](04-nesting.md)).

[`boundary`](../06-command-reference/09-boundary.md) prints B.

## R, the rebuild

[`git splice rebuild`](../06-command-reference/10-rebuild.md) computes R. It
recreates each monorepo commit since B that changed the folder as an
upstream commit on top of U(B). A rebuilt commit contains the folder's
tree without `.splice` and keeps the original author, dates and message.

### After the pull

Pulling the upstream creates commit *e* in the next diagram:

```scrut
$ git splice pull -m e lib
ok   lib fetched
ok   lib: pulled df79a48
```

<div align="center">

![The same graphs after a pull: the pull commit e records n, so U(H) = n; B stays at a, and U(B) = k; R is e', a merge of the rebuilt d' and n](../09-scenarios/01-everyday-sync/01-sync-model/01-after-pull/after-pull.drawio.svg)

</div>

The pull commit *e* records *n* as U(H), but its folder also contains
the unpushed changes from *b* and *d*. Because the folder differs from
*n*, *e* is not B: B stays at *a*, and U(B) stays at *k*.

The rebuild preserves both histories: *e'* merges the unpushed changes
ending at *d'* with the pulled history ending at *n*. R now contains T,
so there's nothing left to pull, and three commits to push:

```scrut
$ git splice log lib
===  lib (main)
< 8430dba e  (Test <test@example.com>)
< d4da194 d  (Test <test@example.com>)
< 9ec734f b  (Test <test@example.com>)
```

The [scenario](../09-scenarios/01-everyday-sync/01-sync-model/01-after-pull/README.md)
builds this state.

### After the push and bump

A push sends *b'*, *d'* and *e'*. B and U(B) stay where they are until
[`git splice pull --bump`](../04-advanced-workflows/03-bump.md) records *e'* as U(H),
in a new commit *f*:

```scrut
$ git splice push lib
ok   lib: pushed 8430dba to main
```

```scrut
$ git splice pull --bump -m f lib
ok   lib fetched
ok   lib: bumped the synced commit to 8430dba
```

```scrut
$ git splice status
On branch main

  up to date  lib
```

<div align="center">

![After the push and the bump: the bump commit f is H and B, U(H) = U(B) = e', and T and R point at e' too](../09-scenarios/01-everyday-sync/01-sync-model/01-after-pull/01-pushed/pushed-and-bumped.drawio.svg)

</div>

*f*'s folder is *e'*, so *f* is the new B, and the rebuild has nothing to add:
R = T = U(H) = U(B) = *e'*
([scenario](../09-scenarios/01-everyday-sync/01-sync-model/01-after-pull/01-pushed/README.md)).

### Parents of rebuilt commits

After the [pull](#after-the-pull), the rebuild reaches H, the pull commit
*e*, with *d'* as its tip and *n* as the synced commit U(H). Neither
contains the other, so *e'* gets *d'* as its first parent and *n* as its
second. This final rebuilt commit is R.

Git numbers these parents first and second:

```scrut
$ R="$(git splice rebuild lib)" &&
>   git show -s --format='R^1 (first parent): %s' "$R^1" &&
>   git show -s --format='R^2 (second parent): %s' "$R^2"
R^1 (first parent): d
R^2 (second parent): n
```

An ordinary commit is copied on top of the rebuilt tip. A pull's copy
may also need the new synced commit as a parent, depending on their
relationship:

| Rebuilt tip and synced commit | The copy's parents | Common situation |
|---|---|---|
| neither contains the other | rebuilt tip as first parent, synced commit as second: a merge | pulling after both the monorepo and upstream changed, without rewritten upstream history ([scenario](../09-scenarios/01-everyday-sync/02-up-to-date/03-diverged-then-pulled/README.md))<br/>![The pull e is rebuilt as e', a merge with b' as its first parent and l as its second](../09-scenarios/01-everyday-sync/02-up-to-date/03-diverged-then-pulled/diverged-then-pulled.drawio.svg) |
| synced commit contains the rebuilt tip, or there is no rebuilt tip | synced commit | squash-merging a feature branch that also changed the folder ([scenario](../09-scenarios/03-branches-and-teamwork/03-squash-merged-pull/01-local-edit-in-the-squash/README.md)), or starting a splice<br/>![The synced commit U(H) contains U(B), and the squash merge s is rebuilt as s' on top of U(H)](synced-commit-contains-rebuilt-tip.drawio.svg) |
| rebuilt tip contains the synced commit | rebuilt tip, and no copy if the folder didn't change | bumping after a push while newer commits remain local ([scenario](../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/01-pushed-then-pulled/bump-after-push.md#a-bump-while-ahead)), or editing `.splice` by hand<br/>![The bump f records d', which the rebuild e' already contains, so f adds no copy](../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/01-pushed-then-pulled/bump-while-ahead.drawio.svg) |

Each copy becomes the new tip; the final tip at H is R. A
[scenario with two pulls](../09-scenarios/01-everyday-sync/01-sync-model/01-after-pull/02-pulled-again/README.md)
shows each pull becoming a separate merge in R's history.

### R is computed, not stored

R is never recorded in the monorepo's history. It's computed from
`HEAD`, and the same `HEAD` always gives the same R. So a commit pushed
once is rebuilt identically, and the next push is a fast-forward. Since R is computed,
`.splice` needs no monorepo commit ids, which a rebase or a squash merge
would invalidate
([design](../07-design/README.md#principles)).

A push moves T but doesn't write to the monorepo, so U(H) stays at the
last pull. It need not record anything: `status` compares R with T, and
the deterministic rebuild contains the pushed commit with the same hash.
A later pull normally starts where R and T meet
([example](../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/01-pushed-then-pulled/README.md)).

After `git splice push --rebuilt-commit`, R doesn't contain the edited
commit. `git splice pull --bump` must record it as U(H) before the next
change, as `push` reminds you
([scenario](../09-scenarios/06-rewritten-history/01-edited-before-push/README.md)).
Rebuilding walks every commit since B, pushed or not. Each clone
remembers the commits it rebuilt in `.git/splice-rebuilds`, so later
runs only walk the commits added since. The file is a cache: deleting
it is safe, and the next run walks everything again, as the first run
in a fresh clone does. With `GIT_SPLICE_TRACE=1`, a command prints which
rebuilds and steps it computes, takes from the cache, or forgets, a line
each, as `GIT_TRACE` prints Git's commands.
[`pull --bump`](../04-advanced-workflows/03-bump.md) moves B forward where that cost
matters.

A pull could have been a merge, with U(H) as its second parent:
[weak parents](../07-design/07-going-forward/05-weak-parents.md) compares the two.
