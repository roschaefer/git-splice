# Design

These principles explain why `git-splice` behaves the way it does. A
[change](../08-contributing/README.md#pull-requests) that needs a
different tradeoff revisits the principle it departs from.

## Principles

- **Keep each repository's history relevant to its users.** The
  monorepo's users don't need the library's whole history, and the
  library's users don't need the monorepo's other work. So changes
  cross the splice, and a pull adds one commit. What the folder held
  before it became a splice may not belong upstream, so a push follows
  the splice, not the path.
- **Store as little state as possible.** Two records of the same thing
  can disagree, as a squash merge shows in
  [`git-subrepo`](../05-comparisons/02-third-party/01-git-subrepo.md#problem-3-after-a-squash-merge-the-last-sync-is-lost),
  so `.splice` records only the last sync
  ([why](02-state.md#derive-state-instead-of-storing-redundant-records)).
- **Nesting should not change a splice's meaning.** A dependency
  shouldn't need another workflow because it sits inside another
  repository, so `vendor/a/b/` syncs as `b/` does in a clone of `a`'s
  repository
  ([state](02-state.md#sync-state-belongs-in-versioned-files),
  scenarios: [made above](../09-scenarios/05-nested-splices/01-nested-splices/pushed-and-made-above.md),
  [rebuilt in layers](../09-scenarios/05-nested-splices/01-nested-splices/rebuilt-in-layers.md)).
- **Rebuild deterministically.** The same history rebuilds to the same
  commits, so a push needs no monorepo commit to record it. Rebuilt
  commits keep their original metadata and aren't signed
  ([sync model](../03-concepts/02-sync-model.md#r-is-computed-not-stored)).
- **Keep repeated syncs scalable.** A sync shouldn't slow down as
  history grows, as
  [`git subtree split --squash`](../05-comparisons/01-git/02-git-subtree.md#problem-2-with---squash-split-walks-everything)
  does. Moving the sync point costs a monorepo commit, so a
  [bump](../04-advanced-workflows/03-bump.md) leaves that tradeoff to
  the user.
- **Preserving monorepo commit topology is a non-goal.** Following
  first parents is enough for the use cases so far, and the original
  history stays in the monorepo
  ([scenario](../09-scenarios/03-branches-and-teamwork/01-feature-branch-unchanged/02-merge-in-monorepo/README.md)).
  Mapping it faithfully adds much complexity, as
  [`git subtree`](../05-comparisons/01-git/02-git-subtree.md) and
  [Josh](../05-comparisons/02-third-party/02-josh.md) show; a use case
  that needs it can reopen the question.
- **Inspection must predict publication.** Otherwise `status` could
  promise what a push doesn't send, so `status` and `diff` compare the
  same rebuilt history that `push` publishes
  ([sync model](../03-concepts/02-sync-model.md#how-r-and-t-determine-the-status)).
- **Ask “what would Git do?”** Git has far more experience with version
  control problems. Copy it where its solution works well, like
  [branch tracking](../09-scenarios/03-branches-and-teamwork/07-tracked-branch/README.md)
  and [reflogs](../09-scenarios/06-rewritten-history/04-patch-branch-rebased/README.md),
  not where it causes problems, like the global tag namespace or
  [submodules](../05-comparisons/01-git/01-git-submodule.md)
  ([upstream choices](03-upstreams.md)).
- **Git's words keep Git's meaning.** Users bring their expectations
  from Git. Where the meaning differs, `git-splice` takes a word Git
  hasn't, like [splice](01-name.md#noun-and-verb).
- **Take advantage of Git's full power.** Git already edits history
  well, as in [rebasing](../04-advanced-workflows/README.md); doing it
  again would solve a solved problem worse and narrow the user's
  choices
  ([scenario](../09-scenarios/06-rewritten-history/01-edited-before-push/README.md)).
- **Use the user's Git so repository operations remain observable.**
  Every command `git-splice` runs is visible on the user's machine
  ([scenario](../09-scenarios/01-everyday-sync/05-git-trace/README.md)).
  A library such as gitoxide would hide them and be another
  implementation to maintain.
- **Make information easy to discover and side effects deliberate.**
  A wrong scope costs little when looking and much when writing, so
  `status` and `diff` cover every splice, and `pull` and `push` need a
  path or `--all`.
- **Design for pull requests across repositories.** A monorepo feature
  branch is work to submit upstream, so matching branch names connect it
  to the upstream PRs. Until the upstream branch exists, the work is
  compared with the default branch, and the branch is made only when
  there are commits to submit
  ([why](03-upstreams.md#matching-branch-names-keep-a-feature-together)).
- **Refuse rather than guess.** A guess can discard changes or publish
  to the wrong place; a refusal lets the user decide
  ([scenario](../09-scenarios/03-branches-and-teamwork/04-concurrent-pulls/README.md)).
- **Weigh every fix against its complexity.** A fix can add more
  failure modes than it removes, and every later change pays for it.
  So weigh how often a case happens and how much fixing it helps: a
  rare case can be documented or tracked as an
  [edge case](https://github.com/roschaefer/git-splice/issues?q=label%3A%22edge+case%22)
  instead of complicating the ordinary workflow.

## Read more

- [Why the name "splice"](01-name.md)
- Why [state](02-state.md) and [upstreams](03-upstreams.md) work the way
  they do
- [Going forward](07-going-forward/README.md): ideas and open questions,
  not released behaviour
