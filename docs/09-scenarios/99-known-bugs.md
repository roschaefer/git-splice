# Known bugs and limitations

Some scenarios explore how `git-splice` behaves where a reader might
not expect it, and show the workarounds. They show it as it is today, so
the output stays real and the page changes when the behaviour does. A
banner under each one's title says where the problem stands, and the
section here that lists it:

- **[Known bug](#known-bugs):** we want to fix it, and an open issue
  tracks the fix.
- **[Undecided](#undecided):** whether to change it is open, and an
  open issue holds the question.
- **[Limitation](#limitations):** we decided to keep it, often because a
  fix would cost more than a rare case is worth. No issue tracks it.

A problem without a scenario is only in the
[issue list](https://github.com/roschaefer/git-splice/issues).

## Known bugs

| Scenario | Issue | What goes wrong today |
| --- | --- | --- |
| [up-to-date: a monorepo commit as the synced commit](01-everyday-sync/02-up-to-date/monorepo-commit-as-synced-commit.md) | [#7](https://github.com/roschaefer/git-splice/issues/7) | A push builds on the commit `.splice` names, so a monorepo commit there publishes the monorepo's history. |
| [up-to-date: Git LFS only in the monorepo](01-everyday-sync/02-up-to-date/lfs-only-in-the-monorepo.md) | [#311](https://github.com/roschaefer/git-splice/issues/311) | A rule the monorepo adds after the splice stores the splice's new files in Git LFS. Where the monorepo has no LFS server of its own, `push` gives the upstream LFS pointers without a rule that says so, and a clone of the upstream has the pointers, not the files. |
| [monorepo-line-endings: attributes added later](02-starting-a-splice/08-clone-from-submodule/04-monorepo-line-endings/README.md) | [#311](https://github.com/roschaefer/git-splice/issues/311) | A `.gitattributes` rule added after the line `clone` asked for applies to the splice's files again, and no command says so; a push then stores line endings the upstream's own attributes wouldn't. |
| [upstream-macro](02-starting-a-splice/08-clone-from-submodule/06-upstream-macro/README.md) | [#311](https://github.com/roschaefer/git-splice/issues/311) | `clone` refuses an upstream whose `.gitattributes` defines a macro; a copy of the definition in the monorepo's root `.gitattributes` gets past it. A macro a later pull brings in isn't checked, and a push stores its files as the upstream's attributes wouldn't. |
| [lfs-upstream](04-upstreams/08-lfs-upstream/README.md) | [#407](https://github.com/roschaefer/git-splice/issues/407) | `clone` of an upstream that stores files in Git LFS fails; Git LFS isn't supported yet. |
| [lfs-upstream: retrained-upstream](04-upstreams/08-lfs-upstream/01-cloned-by-hand/01-retrained-upstream/README.md) | [#407](https://github.com/roschaefer/git-splice/issues/407) | `pull` of a changed Git LFS file fails, as `clone` does. |
| [nested-splices: a bump after pushing an edited rebuild](05-nested-splices/01-nested-splices/bumped-after-an-edited-push.md) | [#691](https://github.com/roschaefer/git-splice/issues/691) | After a push below without a bump, `push --rebuilt-commit` above asks for `pull --bump`, which merges instead: the edited rebuild records the commit the push below sent, the folder the synced commit. It conflicts in the `.splice` below where the merge base records a third commit there. |
| [nested-splices: a bump after pushing an edited rebuild, the same record below](05-nested-splices/01-nested-splices/bumped-after-an-edited-push-same-record-below.md) | [#691](https://github.com/roschaefer/git-splice/issues/691) | Where the merge base above records the same commit below as the monorepo, the same `pull --bump` merges instead of recording the edited commit, without a conflict: the records come out right, and only "pulled", not "bumped", shows it. |
| [nested-splices: a fresh clone after a rewrite below](05-nested-splices/01-nested-splices/rewritten-below-fresh-clone.md) | [#643](https://github.com/roschaefer/git-splice/issues/643) | After the monorepo pulls a rewrite of the inner upstream from above, a fresh clone can't rebuild the inner splice: the rebuild asks for the rewritten-away commit, which no upstream has any more, so a change below can't be pushed. |
| [edited-before-push: a change before the pull](06-rewritten-history/01-edited-before-push/change-before-the-pull.md) | [#82](https://github.com/roschaefer/git-splice/issues/82) | The next push publishes the original commit next to its edited version; `pull -s ours` isn't implemented. |
| [mirrors: mirrors that swap paths](07-moved-folders/03-mirrors/swapped-paths.md) | [#193](https://github.com/roschaefer/git-splice/issues/193) | After two mirrors swap paths, each path keeps its own history, so a push can publish what a mirror removed, and a moved commit reaches the upstream without its message and author. |
| [mirrors: mirrors that swap paths after one pulled](07-moved-folders/03-mirrors/swapped-after-a-pull.md) | [#193](https://github.com/roschaefer/git-splice/issues/193) | After two mirrors with different `.splice` files swap paths, a push undoes an upstream commit that one of them had pulled. |
| [jujutsu-named-branch](09-vcs-compatibility/03-jujutsu-named-branch/README.md) | [#41](https://github.com/roschaefer/git-splice/issues/41) | In a colocated jj repository, syncing needs a named Git branch, which jj doesn't keep selected; it has to be selected again for each sync. |

## Undecided

None at the moment.

## Limitations

| Scenario | What happens | Way out |
| --- | --- | --- |
| [clone-from-submodule, with a nested submodule, pushed](02-starting-a-splice/08-clone-from-submodule/07-nested-submodules/README.md) | After `clone --from-submodule --recursive`, the next push of the folder above turns the upstream's own submodules into splices there too. | If that upstream's owners keep their submodules, push to a fork of yours. |
| [squash-merged-pull: feature branch deleted upstream](03-branches-and-teamwork/03-squash-merged-pull/feature-branch-deleted.md) | Recording a commit in `.splice` does not protect it from garbage collection. | Keep a ref on the synced commit, e.g. a tag. |
| [bumped-on-a-feature-branch: signed before the bump](03-branches-and-teamwork/08-bumped-on-a-feature-branch/signed-before-the-bump.md) | A bump records a commit the library's maintainer signed; once the library no longer has it, a fresh clone can't make it again, since rebuilt commits are never signed. | Share the commit from a repository that has it, e.g. with a tag. |
| [teammate-pushed: merged instead of rebased](03-branches-and-teamwork/09-teammate-pushed/merged.md) | After a teammate pushed the same splice, a merge of the monorepo's `main` is rebuilt as one more commit with the teammate's change, so the upstream gets that change twice. | Rebase onto the monorepo's `main` instead of merging. Once the merge is shared, pull and push, and the change is published twice. |
| [splice-refs: key renamed while fetching](04-upstreams/05-splice-refs/renamed-while-fetching.md) | A `git splice key` in another worktree during a fetch, pull or push leaves the fetched refs under the old key, and the splice looks up to date until the next fetch. | Fetch again, then delete the refs left under the old key. |
| [splice-refs: two fetches at once](04-upstreams/05-splice-refs/two-fetches-at-once.md) | Two fetches at once, in two worktrees, may both move one ref, and one fails with `cannot lock ref`. | Run it again. |
| [cloned-by-hand: the monorepo's own LFS server](04-upstreams/08-lfs-upstream/01-cloned-by-hand/monorepo-lfs-url.md) | Where the monorepo sets `lfs.url` or `lfs.pushurl`, `push` refuses a splice that stores files in Git LFS: Git LFS would upload their content to the monorepo's LFS server. | Take the setting out for the push, and put it back; `git config --show-origin` names the file that sets it. |
| [encrypted-upstream: the `.splice` in plaintext](04-upstreams/09-encrypted-upstream/splice-in-plaintext.md) | The `.splice` stays out of git-crypt's filter, so whoever reads the monorepo reads it, the upstream's URL included. | Keep nothing secret in the URL. |
| [upstream-mailmap](04-upstreams/10-upstream-mailmap/README.md) | Git reads upstream's `.mailmap` only at the top of a repository, so `git log` of upstream's commits under `refs/splices/`, and `git splice log`, show the old addresses it maps. | `git -c mailmap.blob=<ref>:.mailmap log …`; none for `git splice log` |
| [upstream-rewritten-equal-tree: `push --force`](06-rewritten-history/02-upstream-rewritten-equal-tree/push-force-undoes-the-rewrite.md) | `push --force`, one of the ways out `merge` prints, publishes the history the upstream rewrote away, as a forced push from an old clone does in plain Git. | If the rewrite removed something, like a secret, keep the upstream's version instead. |
| [cycle](05-nested-splices/04-cycle/README.md) | A splice whose upstream splices the monorepo back in nests the monorepo one level deeper with each pull after a push, and a push of the copy goes to the monorepo's own upstream. `pull --all` stops at the repeated id, but nothing refuses a cycle. | Remove the copy in the upstream, then pull. Put the monorepo's own branch back over a push of the copy. |
| [nested-splices: spliced elsewhere after a revert below](05-nested-splices/01-nested-splices/spliced-elsewhere-after-a-revert-below.md) | After a change, its revert and another change below, pushed with the splice above alone, a clone of its upstream elsewhere makes the inner synced commit again with another hash and reports it missing. | Push the splice below from the monorepo that made the changes. |
| [nested-splices: the two splices swap only their ids](05-nested-splices/01-nested-splices/swapped-ids-only.md) | Swapping only the ids makes a push include the other splice's history. | Restore each splice's original id before pushing. |
| [non-UTF-8 input](10-platform-compatibility/01-platform-restrictions/README.md) | Arguments, repository and splice paths, and author or committer identities that aren't UTF-8 are refused, not changed. | Rename paths, and rewrite identities to UTF-8, before using them with `git-splice`. |
| [paging output on Windows](10-platform-compatibility/01-platform-restrictions/windows-paging.md) | `log` and `diff` write to the terminal without a pager. | Pipe the output to a pager. |

## Every entry

This check lists every document with a banner, what it says, and its
issue. It fails if the tables above don't link exactly these documents,
each in the section its banner names:

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/readme-setup.sh"
```
-->

```scrut {output_stream: combined}
$ check_known_bugs
ok 01-everyday-sync/02-up-to-date/lfs-only-in-the-monorepo.md bug #311
ok 01-everyday-sync/02-up-to-date/monorepo-commit-as-synced-commit.md bug #7
ok 02-starting-a-splice/08-clone-from-submodule/04-monorepo-line-endings/README.md bug #311
ok 02-starting-a-splice/08-clone-from-submodule/06-upstream-macro/README.md bug #311
ok 02-starting-a-splice/08-clone-from-submodule/07-nested-submodules/README.md limitation
ok 03-branches-and-teamwork/03-squash-merged-pull/feature-branch-deleted.md limitation
ok 03-branches-and-teamwork/08-bumped-on-a-feature-branch/signed-before-the-bump.md limitation
ok 03-branches-and-teamwork/09-teammate-pushed/merged.md limitation
ok 04-upstreams/05-splice-refs/renamed-while-fetching.md limitation
ok 04-upstreams/05-splice-refs/two-fetches-at-once.md limitation
ok 04-upstreams/08-lfs-upstream/01-cloned-by-hand/01-retrained-upstream/README.md bug #407
ok 04-upstreams/08-lfs-upstream/01-cloned-by-hand/monorepo-lfs-url.md limitation
ok 04-upstreams/08-lfs-upstream/README.md bug #407
ok 04-upstreams/09-encrypted-upstream/splice-in-plaintext.md limitation
ok 04-upstreams/10-upstream-mailmap/README.md limitation
ok 05-nested-splices/01-nested-splices/bumped-after-an-edited-push-same-record-below.md bug #691
ok 05-nested-splices/01-nested-splices/bumped-after-an-edited-push.md bug #691
ok 05-nested-splices/01-nested-splices/rewritten-below-fresh-clone.md bug #643
ok 05-nested-splices/01-nested-splices/spliced-elsewhere-after-a-revert-below.md limitation
ok 05-nested-splices/01-nested-splices/swapped-ids-only.md limitation
ok 05-nested-splices/04-cycle/README.md limitation
ok 06-rewritten-history/01-edited-before-push/change-before-the-pull.md bug #82
ok 06-rewritten-history/02-upstream-rewritten-equal-tree/push-force-undoes-the-rewrite.md limitation
ok 07-moved-folders/03-mirrors/swapped-after-a-pull.md bug #193
ok 07-moved-folders/03-mirrors/swapped-paths.md bug #193
ok 09-vcs-compatibility/03-jujutsu-named-branch/README.md bug #41
ok 10-platform-compatibility/01-platform-restrictions/README.md limitation
ok 10-platform-compatibility/01-platform-restrictions/windows-paging.md limitation
```

## Adding an entry

1. Put the banner on the line after the document's title, with a
   relative link to this page. From a scenario at the top of its
   chapter, that's `../../99-known-bugs.md`, with one more `../` per
   level below. A known bug or an undecided one names its open issue:

       > **Known bug, [#N](https://github.com/roschaefer/git-splice/issues/N).** This page shows what `git-splice` does today, bug included. See [known bugs and limitations](../../99-known-bugs.md#known-bugs).

       > **Undecided, [#N](https://github.com/roschaefer/git-splice/issues/N).** This page shows what `git-splice` does today; whether to change it is open. See [known bugs and limitations](../../99-known-bugs.md#undecided).

       > **Limitation.** This page shows behaviour `git-splice` keeps on purpose, and the way out. See [known bugs and limitations](../../99-known-bugs.md#limitations).

2. Add a row to the banner's section above.
3. Run `just docs-check --write` and read the new line under "Every
   entry".

When the state changes, change the banner and move the row in the same
PR: when a bug is fixed, remove both; when a question is decided, the
page becomes a known bug or a limitation, and a limitation's issue is
closed.
