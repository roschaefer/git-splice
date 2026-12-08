setup() {
  load 'helpers/fixtures'
  hermetic_git_config
  load '../09-scenarios/01-everyday-sync/02-up-to-date/setup'
  load '../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/setup'
  load '../09-scenarios/01-everyday-sync/02-up-to-date/01-pull-ahead/setup'
  load '../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/03-diverged-common-ancestor/setup'
  load '../09-scenarios/06-rewritten-history/03-diverged-unrelated-history/setup'
  load '../09-scenarios/01-everyday-sync/04-never-fetched/setup'
  load '../09-scenarios/04-upstreams/03-shared-remote-url/setup'
  load '../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/01-pushed-then-pulled/setup'
  load '../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/01-pushed-then-pulled/01-pushed-then-changed/setup'
  load '../09-scenarios/02-starting-a-splice/04-init-new-upstream/setup'
  load '../09-scenarios/02-starting-a-splice/05-init-then-cloned/setup'
  load '../09-scenarios/06-rewritten-history/01-edited-before-push/setup'
  load '../09-scenarios/06-rewritten-history/02-upstream-rewritten-equal-tree/setup'
  load '../09-scenarios/06-rewritten-history/04-patch-branch-rebased/01-unpushed-local-commit/setup'
  load '../04-advanced-workflows/rebase-setup'
  load '../09-scenarios/03-branches-and-teamwork/06-teammate-pulled/setup'
  load '../09-scenarios/03-branches-and-teamwork/01-feature-branch-unchanged/03-default-branch-moved/setup'
  load '../09-scenarios/03-branches-and-teamwork/01-feature-branch-unchanged/01-feature-branch-changed/setup'
  monorepo="$BATS_TEST_TMPDIR/monorepo"
  upstream="$BATS_TEST_TMPDIR/upstream.git"
}

@test "merge: adds exactly one first-parent commit and no upstream ancestors" {
  scenario_pull_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  local before
  before="$(git rev-parse HEAD)"
  run splice merge vendor/a
  [ "$status" -eq 0 ]
  [ "$(git rev-parse HEAD^)" = "$before" ]
  [ "$(git rev-list --parents -1 HEAD | wc -w)" -eq 2 ]
  ! git merge-base --is-ancestor "$(upstream_refs "$upstream")main" HEAD
  [ "$(git log -1 --format=%s)" = "splice: merge vendor/a from main at $(git rev-parse --short=7 "$(upstream_refs "$upstream")main")" ]
}

@test "merge: a divergence pulled after a move joins the unpushed commit from before the move with the upstream's, as git pull would" {
  scenario_up_to_date "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "local change" local.txt
  cd "$monorepo"
  mkdir -p libs
  git mv vendor/a libs/a
  git commit -q -m "reorganize folders"
  seed_bare_repo "$upstream" "upstream change"
  splice pull libs/a
  [ "$(cat libs/a/local.txt)" = "local change" ]
  grep -q "upstream change" libs/a/file.txt
  local rebuilt
  rebuilt="$(splice rebuild libs/a)"
  [ "$(git log -1 --format=%s "$rebuilt^1")" = "local change" ]
  [ "$(git rev-parse "$rebuilt^2")" = "$(git -C "$upstream" rev-parse main)" ]
  splice push libs/a
  [ "$(git -C "$upstream" rev-parse main)" = "$rebuilt" ]
}

@test "merge: refuses an upstream that added a submodule" {
  scenario_pull_ahead "$monorepo" "$upstream"
  local inner="$BATS_TEST_TMPDIR/inner.git"
  make_bare_repo "$inner"
  seed_bare_repo "$inner" "inner"
  add_upstream_submodule "$upstream" "$inner" libs/inner
  cd "$monorepo"
  local before
  before="$(git rev-parse HEAD)"
  run splice pull vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"vendor/a: upstream has a submodule, libs/inner, which nobody could check out"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge: brings upstream's content and records the synced commit" {
  scenario_pull_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  splice merge vendor/a
  [ "$(git rev-parse HEAD:vendor/a/file.txt)" = "$(git rev-parse "$(upstream_refs "$upstream")main":file.txt)" ]
  [ "$(splice_config vendor/a commit)" = "$(git rev-parse "$(upstream_refs "$upstream")main")" ]
  [ "$(splice_state vendor/a)" = up-to-date ]
}

@test "merge: keeps the splice's id" {
  scenario_pull_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  local id
  id="$(splice_config vendor/a id)"
  splice merge vendor/a
  [ "$(splice_config vendor/a id)" = "$id" ]
}

@test "merge: refuses an upstream that brings in a .splice at its root" {
  scenario_pull_ahead "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "[splice]" main .splice
  cd "$monorepo"
  splice fetch vendor/a >/dev/null
  local before
  before="$(git rev-parse HEAD)"
  run splice merge vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"upstream has a .splice at its root, which would replace vendor/a/.splice"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge: keeps local changes when merging a divergence" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  cd "$monorepo"
  # Make the two changes touch different files, so they merge cleanly.
  git reset -q --hard HEAD^
  commit_local "$monorepo" "vendor/a" "local change" local.txt
  run splice merge vendor/a
  [ "$status" -eq 0 ]
  [ "$(cat vendor/a/local.txt)" = "local change" ]
  grep -q "upstream change" vendor/a/file.txt
  [ "$(splice_state vendor/a)" = push ]
}

@test "merge: a conflict is resolved like any other, and git commit finishes it" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"CONFLICT"*"vendor/a/file.txt"* ]]
  [[ "$output" == *"resolve it, then:
     git commit"* ]]
  [ "$(git status --porcelain vendor/a/file.txt)" = "UU vendor/a/file.txt" ]
  printf 'seed\nboth\n' >vendor/a/file.txt
  git add vendor/a/file.txt
  git commit -q --no-edit
  [[ "$(git log -1 --format=%s)" == "splice: merge vendor/a from main at "* ]]
  [ "$(splice_config vendor/a commit)" = "$(git rev-parse "$(upstream_refs "$upstream")main")" ]
  [ "$(splice_state vendor/a)" = push ]
}

@test "merge: stops at a conflict and doesn't start the next splice" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  add_splice "$monorepo" "$upstream" vendor/b
  cd "$monorepo"
  run splice merge --all
  [ "$status" -eq 1 ]
  [[ "$output" == *"Not merged yet: vendor/b"* ]]
}

@test "merge: nothing to do when up to date or only ahead" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  local before
  before="$(git rev-parse HEAD)"
  run splice merge vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"nothing to merge"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge: an upstream rewritten to the same files becomes the synced commit, so a later change pushes on top of it" {
  scenario_upstream_rewritten_equal_tree "$monorepo" "$upstream"
  cd "$monorepo"
  local before target
  before="$(git rev-parse HEAD)"
  target="$(git rev-parse "$(upstream_refs "$upstream")main")"
  run splice merge vendor/a
  [ "$status" -eq 0 ]
  [ "$(git rev-parse HEAD^)" = "$before" ]
  [ "$(git diff --name-only HEAD^ HEAD)" = "vendor/a/.splice" ]
  [ "$(splice_config vendor/a commit)" = "$target" ]
  commit_local "$monorepo" vendor/a "local change"
  [ "$(splice_state vendor/a)" = push ]
  [ "$(git rev-parse "$(splice rebuild vendor/a)^")" = "$target" ]
}

@test "merge: a rebased upstream branch merges from its fork point, where the branch was before the rebase, so its dropped patch doesn't conflict" {
  scenario_patch_branch_rebased "$monorepo" "$upstream"
  cd "$monorepo"
  local target
  target="$(git rev-parse "$(upstream_refs "$upstream")patches")"
  run splice merge vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: merged ${target:0:7}" ]
  [ "$(splice_config vendor/a commit)" = "$target" ]
  [ "$(git rev-parse HEAD:vendor/a/file.txt)" = "$(git rev-parse "$target:file.txt")" ]
  [ "$(splice rebuild vendor/a)" = "$target" ]
}

@test "merge: a rebased upstream branch is refused while the folder has changes it lacks, which the next push would publish on the dropped patch" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  local before synced
  before="$(git rev-parse HEAD)"
  synced="$(splice_config vendor/a commit)"
  run splice merge vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   vendor/a: upstream rewrote 'patches' since ${synced:0:7}, and the folder has changes 'patches' lacks" ]
  [ "${lines[1]}" = "     a merge now would publish the rewritten-away commits again with the" ]
  [ "${lines[2]}" = "     next push; to redo the changes on top:" ]
  [ "${lines[3]}" = "     git splice merge --rebase vendor/a" ]
  [ "$(git rev-parse HEAD)" = "$before" ]
  git diff --quiet HEAD
}

@test "merge: --no-fork-point merges a rebased upstream branch from Git's merge base, so its dropped patch conflicts" {
  scenario_patch_branch_rebased "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge --no-fork-point vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"!!   vendor/a: conflict
     resolve it"* ]]
}

@test "merge: without the fetched branch's reflog, e.g. in a clone that fetched only after the rebase, a rebased branch's dropped patch conflicts, as in Git" {
  scenario_patch_branch_rebased "$monorepo" "$upstream"
  cd "$monorepo"
  git reflog expire --expire=all --all
  run splice merge vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"!!   vendor/a: conflict
     resolve it"* ]]
}

@test "merge: after .splice switches to another upstream branch, a patch only the old, deleted branch had is kept: that's no rewrite" {
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "seed"
  seed_bare_repo "$upstream" "patch" patches
  init_monorepo "$monorepo"
  add_splice "$monorepo" "$upstream" vendor/a patches
  cd "$monorepo"
  git config --file vendor/a/.splice upstream.origin.default-branch patches
  git commit -q -a --amend --no-edit
  seed_bare_repo "$upstream" "release" main release.txt
  git config --file vendor/a/.splice upstream.origin.default-branch main
  git commit -q -m "vendor/a: follow main" -- vendor/a/.splice
  git -C "$upstream" branch -q -D patches
  fetch_splice "$monorepo" "$upstream" vendor/a
  run splice merge vendor/a
  [ "$status" -eq 0 ]
  [ "$(cat vendor/a/file.txt)" = "$(printf 'seed\npatch')" ]
  [ "$(cat vendor/a/release.txt)" = "release" ]
}

@test "merge: --branch merges the named upstream branch on a branch the upstream has none for, without changing .splice's default-branch" {
  scenario_patch_branch_rebased "$monorepo" "$upstream"
  cd "$monorepo"
  git switch -q -c take-the-release
  local target
  target="$(git rev-parse "$(upstream_refs "$upstream")patches")"
  run splice merge vendor/a
  [ "$output" = "ok   vendor/a: upstream has no 'take-the-release' branch
     nothing to merge ('patches' has 2 commits this splice lacks)" ]
  run splice merge --branch patches vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: merged ${target:0:7}" ]
  [ "$(splice_config vendor/a commit)" = "$target" ]
  [ "$(git config --file vendor/a/.splice upstream.origin.default-branch)" = patches ]
  [ "$(git log -1 --format=%s)" = "splice: merge vendor/a from patches at ${target:0:7}" ]
}

@test "merge: on a branch the upstream lacks, merges nothing, and says how many commits upstream's default branch has that the splice lacks" {
  scenario_default_branch_moved "$monorepo" "$upstream"
  cd "$monorepo"
  local before
  before="$(git rev-parse HEAD)"
  run splice merge vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: upstream has no 'feature' branch
     nothing to merge ('main' has 1 commit this splice lacks)" ]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "pull: on a branch the upstream lacks, pulls nothing, and counts the commits of upstream's default branch with a local change too" {
  scenario_default_branch_moved "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "another fix"
  commit_local "$monorepo" vendor/a "local change"
  cd "$monorepo"
  local before
  before="$(git rev-parse HEAD)"
  run splice pull vendor/a
  [ "$status" -eq 0 ]
  [ "${lines[-2]}" = "ok   vendor/a: upstream has no 'feature' branch" ]
  [ "${lines[-1]}" = "     nothing to pull ('main' has 2 commits this splice lacks)" ]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "pull: on a branch the upstream lacks, says only that there's nothing to pull while upstream's default branch has nothing the splice lacks" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  run splice pull vendor/a
  [ "$status" -eq 0 ]
  [ "${lines[-2]}" = "ok   vendor/a: upstream has no 'feature' branch" ]
  [ "${lines[-1]}" = "     nothing to pull" ]
}

@test "merge: --branch naming a branch the upstream lacks, e.g. a typo, fails, unlike the monorepo branch's own missing name" {
  scenario_patch_branch_rebased "$monorepo" "$upstream"
  cd "$monorepo"
  local before
  before="$(git rev-parse HEAD)"
  run splice merge --branch patchs vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   vendor/a: upstream has no 'patchs' branch, which --branch names" ]
  run splice merge --branch bad..name vendor/a
  [ "$status" -eq 1 ]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge: --branch needs a branch's name" {
  scenario_patch_branch_rebased "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge vendor/a --branch
  [ "$status" -ne 0 ]
  [[ "$output" == *"a value is required for '--branch"* ]]
}

@test "merge --rebase: takes a rebased upstream branch in under the unpushed local commit, so the rebuild is that commit on top of the branch" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  local target
  target="$(git rev-parse "$(upstream_refs "$upstream")patches")"
  run splice merge --rebase vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: merged ${target:0:7}, and rebased 1 commit onto it" ]
  [ "$(git log --format=%s -3)" = "local change
splice: merge vendor/a from patches at ${target:0:7}
a: add vendor/a" ]
  [ "$(git rev-parse HEAD~1:vendor/a/file.txt)" = "$(git rev-parse "$target:file.txt")" ]
  [ "$(splice_config vendor/a commit)" = "$target" ]
  local rebuilt
  rebuilt="$(splice rebuild vendor/a)"
  [ "$(git rev-parse "$rebuilt^")" = "$target" ]
  [ "$(git log -1 --format=%s "$rebuilt")" = "local change" ]
}

@test "merge --rebase: a diverged upstream branch goes under the local commit, so the rebuild is linear" {
  scenario_push_ahead "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "upstream change" main upstream.txt
  fetch_splice "$monorepo" "$upstream" vendor/a
  cd "$monorepo"
  local target
  target="$(git rev-parse "$(upstream_refs "$upstream")main")"
  run splice merge --rebase vendor/a
  [ "$status" -eq 0 ]
  [ "$(git rev-parse "$(splice rebuild vendor/a)^")" = "$target" ]
}

@test "merge --rebase: without local commits since the synced commit, merges as without it" {
  scenario_patch_branch_rebased "$monorepo" "$upstream"
  cd "$monorepo"
  local target
  target="$(git rev-parse "$(upstream_refs "$upstream")patches")"
  run splice merge --rebase vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: merged ${target:0:7}" ]
}

@test "merge --rebase: refuses when a remote-tracking branch has the commits it would rewrite" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  git update-ref refs/remotes/origin/main HEAD
  local before
  before="$(git rev-parse HEAD)"
  run splice merge --rebase vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   vendor/a: 'origin/main' has commits since $(git rev-parse --short=7 HEAD~1), which --rebase would rewrite" ]
  [ "${lines[1]}" = "     merge on a branch nobody else has, e.g. a pull request's" ]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge --rebase: on a conflict, stops in the rebase, and the next merge waits for it" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge --rebase vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"!!   vendor/a: conflict while rebasing onto the merge
     resolve it, then:
     git rebase --continue
     or to give up:
     git rebase --abort"* ]]
  [ -d "$(git rev-parse --git-path rebase-merge)" ]
  run splice merge vendor/a
  [ "$output" = "!!   a cherry-pick, merge or rebase is in progress
     conclude it first" ]
}

@test "merge --rebase: with uncommitted changes, says the rebase didn't start, not that it conflicts" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  echo "uncommitted" >>vendor/a/file.txt
  local before
  before="$(git rev-parse HEAD)"
  run splice merge --rebase vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"!!   vendor/a: git rebase didn't start, see above
     nothing changed"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge --rebase: with rebase.autoStash set, uncommitted changes still keep the rebase from starting" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  git config rebase.autoStash true
  echo "uncommitted" >>vendor/a/file.txt
  local before
  before="$(git rev-parse HEAD)"
  run splice merge --rebase vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"!!   vendor/a: git rebase didn't start, see above
     nothing changed"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
  [ -z "$(git stash list)" ]
}

@test "merge --rebase: with rebase.updateRefs set, leaves other local branches on the commits it rewrites alone" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  git config rebase.updateRefs true
  git branch -q other HEAD
  local before
  before="$(git rev-parse HEAD)"
  run splice merge --rebase vendor/a
  [ "$status" -eq 0 ]
  [ "$(git rev-parse other)" = "$before" ]
  [ "$(git rev-parse HEAD)" != "$before" ]
}

@test "merge --rebase: on a conflict, the splices after it wait for 'git rebase --continue'" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  add_splice "$monorepo" "$upstream" vendor/b
  cd "$monorepo"
  run splice merge --rebase --all
  [ "$status" -eq 1 ]
  [[ "$output" == *"!!   Not merged yet: vendor/b
     resolve the conflict, then:
     git rebase --continue
     and re-run merge"* ]]
}

@test "merge --rebase: refuses a splice that init made and push published, which has no synced commit to rebase onto" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null 2>&1
  splice push lib/a >/dev/null 2>&1
  [ -z "$(splice_config lib/a commit)" ]
  seed_bare_repo "$upstream" "upstream change" main upstream.txt
  splice fetch lib/a >/dev/null
  run splice merge --rebase lib/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   lib/a: no synced commit recorded yet, e.g. after init" ]
  [ "${lines[1]}" = "     nothing to rebase onto; merge without --rebase" ]
}

@test "merge --rebase: refuses a merge commit among the commits to rebase, whose own changes the rebase would drop" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  git switch -q -c side HEAD~1
  commit_local "$monorepo" vendor/a "side change" side.txt
  git switch -q main
  git merge -q --no-ff -m "merge side" side
  local before
  before="$(git rev-parse HEAD)"
  run splice merge --rebase vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   vendor/a: there's a merge commit since $(git rev-parse --short=7 HEAD~1~1), whose own changes --rebase would drop" ]
  [ "${lines[1]}" = "     merge without --rebase" ]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge --rebase: refuses with its message when a remote-tracking branch has several of the commits it would rewrite" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  commit_local "$monorepo" vendor/a "another change" another.txt
  commit_local "$monorepo" vendor/a "a third change" third.txt
  git update-ref refs/remotes/origin/main HEAD
  run splice merge --rebase vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   vendor/a: 'origin/main' has commits since $(git rev-parse --short=7 HEAD~3), which --rebase would rewrite" ]
  [ "${lines[1]}" = "     merge on a branch nobody else has, e.g. a pull request's" ]
}

@test "merge --rebase: refuses when the upstream branch lacks the synced commit and its reflog doesn't show it had it, e.g. after 'git rebase main', whose changes it would drop" {
  scenario_feature_branch_behind_default_branch "$monorepo" "$upstream"
  git -C "$monorepo" rebase -q main
  cd "$monorepo"
  local before synced
  before="$(git rev-parse HEAD)"
  synced="$(splice_config vendor/a commit)"
  run splice merge --rebase vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   vendor/a: 'feature' lacks the synced commit ${synced:0:7}, and its reflog here doesn't show it ever had it" ]
  [ "${lines[1]}" = "     --rebase would drop that commit's changes" ]
  [[ "$output" != *"git splice"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge --rebase: in a fresh clone of the monorepo, whose reflog starts after the upstream rebased its branch, refuses with the same facts and suggests no push --force, which would overwrite that rebase" {
  scenario_patch_branch_rebased "$monorepo" "$upstream"
  git clone -q "$monorepo" "$BATS_TEST_TMPDIR/clone"
  cd "$BATS_TEST_TMPDIR/clone"
  splice fetch vendor/a >/dev/null
  local synced
  synced="$(splice_config vendor/a commit)"
  run splice merge --rebase vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   vendor/a: 'patches' lacks the synced commit ${synced:0:7}, and its reflog here doesn't show it ever had it" ]
  [ "${lines[1]}" = "     --rebase would drop that commit's changes" ]
  [[ "$output" != *"--force"* ]]
}

@test "merge --rebase: once the upstream branch is rebased too, --rebase again takes the rebased upstream branch in under the local commits, without the copies a merge would join in" {
  scenario_feature_branch_behind_default_branch "$monorepo" "$upstream"
  git -C "$monorepo" rebase -q main
  commit_local "$monorepo" vendor/a "d: more work" more.txt
  local clone="$BATS_TEST_TMPDIR/clone"
  git clone -q -b feature "$upstream" "$clone"
  git -C "$clone" -c user.name=Test -c user.email=test@example.com rebase -q origin/main
  git -C "$clone" push -q --force origin feature
  cd "$monorepo"
  splice fetch vendor/a >/dev/null
  run splice merge --rebase vendor/a
  [ "$status" -eq 0 ]
  [ "$(git log --format=%s -1 "$(splice rebuild vendor/a)")" = "d: more work" ]
  [ "$(git rev-parse "$(splice rebuild vendor/a)^")" = "$(git -C "$upstream" rev-parse feature)" ]
}

@test "merge --rebase: refuses by the upstream branch alone, also when no other upstream branch has the synced commit" {
  scenario_feature_branch_behind_default_branch "$monorepo" "$upstream"
  git -C "$monorepo" rebase -q main
  git -C "$upstream" update-ref refs/heads/main main~1
  cd "$monorepo"
  splice fetch vendor/a >/dev/null
  run splice merge --rebase vendor/a
  [ "$status" -eq 1 ]
  [[ "${lines[0]}" == *"'feature' lacks the synced commit"* ]]
}

@test "merge --rebase: without the fetched branch's reflog, e.g. in a clone that fetched only after the rebase, can't tell a rebased upstream branch from one that never had the synced commit, and refuses" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  git reflog expire --expire=all --all
  run splice merge --rebase vendor/a
  [ "$status" -eq 1 ]
  [[ "${lines[0]}" == *"'patches' lacks the synced commit"* ]]
}

@test "merge --rebase: takes the upstream branch in once it was rebased upstream too, and has the synced commit" {
  scenario_feature_branch_behind_default_branch "$monorepo" "$upstream"
  git -C "$monorepo" rebase -q main
  local clone="$BATS_TEST_TMPDIR/clone"
  git clone -q -b feature "$upstream" "$clone"
  git -C "$clone" -c user.name=Test -c user.email=test@example.com rebase -q origin/main
  git -C "$clone" push -q --force origin feature
  cd "$monorepo"
  splice fetch vendor/a >/dev/null
  run splice merge --rebase vendor/a
  [ "$status" -eq 0 ]
  [ "$(cat vendor/a/lock.txt)" = "m: bump dep" ]
}

@test "merge: the suggested --rebase keeps the --branch the refused merge had" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  git switch -q -c take-the-release
  run splice merge --branch patches vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[3]}" = "     git splice merge --rebase --branch patches vendor/a" ]
}

@test "merge: --bump and --rebase don't go together" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge --bump --rebase vendor/a
  [ "$status" -eq 1 ]
  [ "$output" = "!!   --bump and --rebase don't go together" ]
}

@test "merge: a rebased upstream branch that already has the pushed local commit is merged, and the rebuild is that branch" {
  scenario_patch_branch_rebased "$monorepo" "$upstream"
  cd "$monorepo"
  # Undo the rebase: patches is the two patches again, and gets a local commit
  # pushed on top of it.
  git -C "$upstream" update-ref refs/heads/patches "$(splice_config vendor/a commit)"
  fetch_splice "$monorepo" "$upstream" vendor/a
  commit_local "$monorepo" vendor/a "local change" local.txt
  splice push vendor/a >/dev/null
  # The fork rebases patches onto main, which took the first patch reworded:
  # the other patch and the local commit are left on top.
  local fork="$BATS_TEST_TMPDIR/fork" rebased
  git clone -q "$upstream" "$fork"
  git -C "$fork" checkout -q main
  git -C "$fork" checkout origin/patches -- other.txt
  git -C "$fork" -c user.name=Test -c user.email=test@example.com commit -q -m "other patch"
  git -C "$fork" checkout origin/patches -- local.txt
  git -C "$fork" -c user.name=Test -c user.email=test@example.com commit -q -m "local change"
  git -C "$fork" push -q --force origin main:patches
  rebased="$(git -C "$upstream" rev-parse patches)"
  fetch_splice "$monorepo" "$upstream" vendor/a
  run splice merge vendor/a
  [ "$status" -eq 0 ]
  [ "$(splice_config vendor/a commit)" = "$rebased" ]
  [ "$(splice rebuild vendor/a)" = "$rebased" ]
}

@test "merge: right after a push, nothing is recorded: the rebuild is the upstream branch" {
  scenario_pushed_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  local before
  before="$(git rev-parse HEAD)"
  run splice merge vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: nothing to merge" ]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge --bump: right after a push, records the upstream branch, so the rebuild starts there" {
  scenario_pushed_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  local before target
  before="$(git rev-parse HEAD)"
  target="$(git rev-parse "$(upstream_refs "$upstream")main")"
  run splice merge --bump vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: bumped the synced commit to ${target:0:7}" ]
  [ "$(git rev-parse HEAD^)" = "$before" ]
  [ "$(git diff --name-only HEAD^ HEAD)" = "vendor/a/.splice" ]
  [ "$(git log -1 --format=%s)" = "splice: bump vendor/a from main at ${target:0:7}" ]
  [ "$(splice_config vendor/a commit)" = "$target" ]
  [ "$(splice boundary vendor/a)" = "$(git rev-parse HEAD)" ]
  [ "$(splice rebuild vendor/a)" = "$target" ]
}

@test "merge --bump: a later push sends the same commit as without the bump" {
  # The commit is made twice, and both must get the same hash.
  export GIT_AUTHOR_DATE=2026-01-01T00:00:00Z GIT_COMMITTER_DATE=2026-01-01T00:00:00Z
  scenario_pushed_then_changed "$monorepo" "$upstream"
  cd "$monorepo"
  local unbumped
  unbumped="$(splice rebuild vendor/a)"
  git reset -q --hard HEAD^
  splice merge --bump vendor/a >/dev/null
  commit_local "$monorepo" vendor/a "later change"
  [ "$(splice rebuild vendor/a)" = "$unbumped" ]
}

@test "merge --bump: while ahead, the unpushed commit stays in the rebuild" {
  scenario_pushed_then_changed "$monorepo" "$upstream"
  cd "$monorepo"
  local before target
  before="$(splice rebuild vendor/a)"
  target="$(git rev-parse "$(upstream_refs "$upstream")main")"
  run splice merge --bump vendor/a
  [ "$status" -eq 0 ]
  [ "$(splice_config vendor/a commit)" = "$target" ]
  [ "$(splice rebuild vendor/a)" = "$before" ]
  [ "$(splice_state vendor/a)" = push ]
}

@test "merge --bump: nothing to bump once the synced commit is the upstream branch" {
  scenario_pushed_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  splice merge --bump vendor/a >/dev/null
  local before
  before="$(git rev-parse HEAD)"
  run splice merge --bump vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: nothing to bump
     already synced at $(splice_config vendor/a commit | cut -c1-7)" ]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge --bump: nothing to bump while ahead of the upstream branch it's synced at, with the same message" {
  scenario_pushed_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  splice merge --bump vendor/a >/dev/null
  commit_local "$monorepo" vendor/a "unpushed change"
  local before
  before="$(git rev-parse HEAD)"
  run splice merge --bump vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: nothing to bump
     already synced at $(splice_config vendor/a commit | cut -c1-7)" ]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge --bump: never moves the synced commit back to a stale upstream ref" {
  scenario_pushed_then_changed "$monorepo" "$upstream"
  cd "$monorepo"
  local ref synced before
  ref="$(upstream_refs "$upstream")main"
  splice merge --bump vendor/a >/dev/null
  synced="$(splice_config vendor/a commit)"
  git update-ref "$ref" "$synced^"
  before="$(git rev-parse HEAD)"
  run splice merge --bump vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: nothing to bump
     the fetched 'main' is older than the synced commit" ]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge --bump: gives a splice that init made and push published its first synced commit" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null 2>&1
  splice push lib/a >/dev/null 2>&1
  [ -z "$(splice_config lib/a commit)" ]
  run splice merge --bump lib/a
  [ "$status" -eq 0 ]
  [ "$(splice_config lib/a commit)" = "$(git -C "$upstream" rev-parse main)" ]
}

@test "merge: a push of an edited rebuild becomes the synced commit, so the original commit is never pushed" {
  scenario_edited_before_push "$monorepo" "$upstream"
  cd "$monorepo"
  local rebuilt edited
  rebuilt="$(splice rebuild vendor/a)"
  edited="$(git commit-tree "$rebuilt^{tree}" -p "$rebuilt^" -m "fix the parser")"
  git push -q "$upstream" "$edited:refs/heads/main"
  splice fetch >/dev/null
  run splice merge vendor/a
  [ "$status" -eq 0 ]
  [ "$(splice_config vendor/a commit)" = "$edited" ]
  commit_local "$monorepo" vendor/a "another fix"
  splice push vendor/a >/dev/null
  [ "$(git -C "$upstream" log --format=%s main)" = "another fix"$'\n'"fix the parser"$'\n'"seed" ]
}

@test "merge: refuses to guess on unrelated history" {
  scenario_diverged_unrelated_history "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"share no history
     pick a side"* ]]
}

@test "merge: asks for a fetch first" {
  scenario_never_fetched "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"no upstream branches recorded"* ]]
}

@test "merge: asks for a fetch when a teammate's pull names a synced commit that isn't here" {
  scenario_teammate_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  local synced
  synced="$(splice_config vendor/a commit)"
  run splice merge vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "??   vendor/a: synced commit ${synced:0:7} isn't here" ]
  [ "${lines[1]}" = "     fetch it, or check that upstream has it:" ]
  [ "${lines[2]}" = "     git splice fetch vendor/a" ]
}

@test "pull: fetches a teammate's synced commit, and has nothing to pull then" {
  scenario_teammate_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  run splice pull vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a: nothing to pull"* ]]
}

@test "pull: offers to pick a side when upstream doesn't have the synced commit any more" {
  scenario_push_ahead "$monorepo" "$upstream"
  rm -rf "$upstream"
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "brand new unrelated history"
  cd "$monorepo"
  git for-each-ref --format='delete %(refname)' refs/splices/ | git update-ref --stdin
  git reflog expire --expire=now --all && git gc -q --prune=now
  run splice pull vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"share no history
     pick a side"* ]]
}

@test "merge -m: the commit gets the message instead of the default one, and .splice still records the synced commit" {
  scenario_pull_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge -m "b: take the faster parser" vendor/a
  [ "$status" -eq 0 ]
  [ "$(git log -1 --format=%B)" = "b: take the faster parser" ]
  [ "$(splice_config vendor/a commit)" = "$(git rev-parse "$(upstream_refs "$upstream")main")" ]
  [ "$(splice_state vendor/a)" = up-to-date ]
}

@test "merge -m: refuses several splices and --all, before merging any: each gets a commit of its own" {
  scenario_pull_ahead "$monorepo" "$upstream"
  add_splice "$monorepo" "$upstream" vendor/b
  cd "$monorepo"
  local before
  before="$(git rev-parse HEAD)"
  run splice merge -m "take both" vendor/a vendor/b
  [ "$status" -eq 1 ]
  [[ "$output" == *"-m names one splice's commit
     name one path, not several or --all"* ]]
  run splice merge -m "take all" --all
  [ "$status" -eq 1 ]
  [[ "$output" == *"-m names one splice's commit"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "merge -m: on a conflict, git commit keeps the message" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge -m "c: merge upstream's change" vendor/a
  [ "$status" -eq 1 ]
  printf 'seed\nboth\n' >vendor/a/file.txt
  git add vendor/a/file.txt
  git commit -q --no-edit
  [ "$(git log -1 --format=%s)" = "c: merge upstream's change" ]
}

@test "merge --rebase -m: the commit the rebased ones go on top of gets the message" {
  scenario_unpushed_local_commit "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge --rebase -m "d: take the rebased patches" vendor/a
  [ "$status" -eq 0 ]
  [ "$(git log --format=%s -3)" = "local change
d: take the rebased patches
a: add vendor/a" ]
}

@test "merge --bump -m: the bump gets the message" {
  scenario_pushed_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge --bump -m "e: bump vendor/a" vendor/a
  [ "$status" -eq 0 ]
  [ "$(git log -1 --format=%s)" = "e: bump vendor/a" ]
  [ "$(git diff --name-only HEAD^ HEAD)" = "vendor/a/.splice" ]
}

@test "merge: needs paths or --all" {
  scenario_pull_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge
  [ "$status" -eq 1 ]
  [[ "$output" == *"which splice?"* ]]
}

@test "merge: leaves the worktree's other changes alone" {
  scenario_pull_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  echo "work in progress" >wip.txt
  splice merge vendor/a
  [ "$(cat wip.txt)" = "work in progress" ]
  [ "$(git status --porcelain)" = "?? wip.txt" ]
}

@test "pull: fetches, then merges" {
  scenario_up_to_date "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "upstream change"
  cd "$monorepo"
  run splice pull vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a fetched (main moved"* ]]
  [[ "$output" == *"vendor/a: pulled"* ]]
  [ "$(git log -1 --format=%s)" = "splice: pull vendor/a from main at $(git rev-parse --short=7 "$(upstream_refs "$upstream")main")" ]
}

@test "pull -m: the commit gets the message, and several splices are refused before any fetch" {
  scenario_up_to_date "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "upstream change"
  cd "$monorepo"
  run splice pull -m "f: pull the change" --all
  [ "$status" -eq 1 ]
  [[ "$output" != *"fetched"* ]]
  run splice pull -m "f: pull the change" vendor/a
  [ "$status" -eq 0 ]
  [ "$(git log -1 --format=%s)" = "f: pull the change" ]
}

@test "push: takes no -m, it writes no commit to the monorepo" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push -m "g: publish" vendor/a
  [ "$status" -ne 0 ]
  [[ "$output" == *"unexpected argument '-m'"* ]]
}

@test "pull --bump: fetches, then bumps" {
  scenario_pushed_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  local before target
  before="$(git rev-parse HEAD)"
  target="$(git -C "$upstream" rev-parse main)"
  run splice pull --bump vendor/a
  [ "$status" -eq 0 ]
  [ "${lines[-1]}" = "ok   vendor/a: bumped the synced commit to ${target:0:7}" ]
  [ "$(git rev-parse HEAD^)" = "$before" ]
  [ "$(git diff --name-only HEAD^ HEAD)" = "vendor/a/.splice" ]
  [ "$(git log -1 --format=%s)" = "splice: bump vendor/a from main at ${target:0:7}" ]
  [ "$(splice_config vendor/a commit)" = "$target" ]
}

@test "pull: a failed fetch is reported, the rest still merges" {
  scenario_shared_remote_url "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "upstream change"
  cd "$monorepo"
  git config --file vendor/b/.splice upstream.origin.url "$BATS_TEST_TMPDIR/nowhere.git"
  git commit -q -am "break vendor/b"
  run splice pull --all
  [ "$status" -eq 1 ]
  [[ "$output" == *"vendor/a: pulled"* ]]
  [[ "$output" == *"Not fetched: vendor/b"* ]]
}

@test "merge: in a shallow clone that cuts off the last sync, refuses instead of recording the upstream branch" {
  scenario_up_to_date "$monorepo" "$upstream"
  git clone -q --depth 1 "file://$monorepo" "$BATS_TEST_TMPDIR/shallow"
  cd "$BATS_TEST_TMPDIR/shallow"
  splice fetch vendor/a >/dev/null
  local head
  head="$(git rev-parse HEAD)"
  run splice merge vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   vendor/a: this shallow clone may cut off where its rebuild starts, at ${head:0:7}" ]
  [ "${lines[1]}" = "     fetch the whole history:" ]
  [ "${lines[2]}" = "     git fetch --unshallow" ]
  [ "${lines[3]}" = "!!   Failed: vendor/a" ]
  [ "${#lines[@]}" -eq 4 ]
  [ "$(git rev-parse HEAD)" = "$head" ]
  [ -z "$(git status --porcelain)" ]
}

# Checks the rebuild of vendor/a out in a worktree on branch "layer", with
# one commit on top that adds other.txt, and cds back to the monorepo.
layer_with_a_commit() {
  cd "$monorepo"
  git worktree add -q -b layer "$BATS_TEST_TMPDIR/layer" "$(splice rebuild vendor/a)"
  echo "from the layer" >"$BATS_TEST_TMPDIR/layer/other.txt"
  git -C "$BATS_TEST_TMPDIR/layer" add other.txt
  git -C "$BATS_TEST_TMPDIR/layer" commit -q -m "layer change"
}

@test "merge --rebuilt-commit merges a commit made on top of the rebuild into the folder, as one commit with its message, and keeps the synced commit" {
  scenario_up_to_date "$monorepo" "$upstream"
  layer_with_a_commit
  synced="$(git config --file vendor/a/.splice splice.commit)"
  run splice merge --rebuilt-commit layer vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a: merged $(git rev-parse --short layer)"* ]]
  [ "$(git log -1 --format=%s)" = "layer change" ]
  [ "$(cat vendor/a/other.txt)" = "from the layer" ]
  [ "$(git config --file vendor/a/.splice splice.commit)" = "$synced" ]
  [ "$(git show --name-only --format= HEAD)" = "vendor/a/other.txt" ]
  [ "$(splice_state vendor/a)" = "push" ]
}

@test "merge --rebuilt-commit refuses a commit that brings a .splice that can't be read, and commits nothing" {
  scenario_up_to_date "$monorepo" "$upstream"
  layer_with_a_commit
  mkdir "$BATS_TEST_TMPDIR/layer/extra"
  echo "not a config line" >"$BATS_TEST_TMPDIR/layer/extra/.splice"
  git -C "$BATS_TEST_TMPDIR/layer" add extra/.splice
  git -C "$BATS_TEST_TMPDIR/layer" commit -q -m "extra: a broken .splice"
  local head layer
  head="$(git rev-parse HEAD)"
  layer="$(git rev-parse --short layer)"
  run splice merge --rebuilt-commit layer vendor/a
  [ "$status" -ne 0 ]
  [[ "$output" == *"vendor/a: in $layer, extra/.splice can't be read (bad config line 1 in blob $layer:extra/.splice)
     a merge would commit a .splice no command can read; fix it in a
     commit on top of $layer"* ]]
  [ "$(git rev-parse HEAD)" = "$head" ]
  [ -z "$(git status --porcelain)" ]
}

@test "merge --rebuilt-commit also keeps what the monorepo changed in the folder since the rebuild" {
  scenario_up_to_date "$monorepo" "$upstream"
  layer_with_a_commit
  commit_local "$monorepo" vendor/a "monorepo change"
  run splice merge --rebuilt-commit layer vendor/a
  [ "$status" -eq 0 ]
  [ "$(cat vendor/a/other.txt)" = "from the layer" ]
  [[ "$(cat vendor/a/file.txt)" == *"monorepo change"* ]]
}

@test "merge --rebuilt-commit leaves a conflict with what the monorepo changed since the rebuild in the working tree" {
  scenario_up_to_date "$monorepo" "$upstream"
  layer_with_a_commit
  echo "layer line" >>"$BATS_TEST_TMPDIR/layer/file.txt"
  git -C "$BATS_TEST_TMPDIR/layer" commit -q -am "layer line"
  commit_local "$monorepo" vendor/a "monorepo line"
  run splice merge --rebuilt-commit layer vendor/a
  [ "$status" -ne 0 ]
  [[ "$output" == *"CONFLICT"* ]]
  [ "$(git diff --name-only --diff-filter=U)" = "vendor/a/file.txt" ]
}

@test "merge --rebuilt-commit names several commits on top of the rebuild in its message, and -m gives another" {
  scenario_up_to_date "$monorepo" "$upstream"
  layer_with_a_commit
  git -C "$BATS_TEST_TMPDIR/layer" commit -q --allow-empty -m "second"
  run splice merge --rebuilt-commit layer vendor/a
  [ "$status" -eq 0 ]
  [ "$(git log -1 --format=%s)" = "splice: merge $(git rev-parse --short layer) into vendor/a" ]
  git reset -q --hard HEAD^
  run splice merge --rebuilt-commit layer -m "from the layer" vendor/a
  [ "$status" -eq 0 ]
  [ "$(git log -1 --format=%s)" = "from the layer" ]
}

@test "merge --rebuilt-commit has nothing to merge for a commit of the rebuild" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge --rebuilt-commit "$(splice rebuild vendor/a)^" vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"is part of the rebuild already
     nothing to merge"* ]]
  [ "$(git log -1 --format=%s)" = "local change" ]
}

@test "merge --rebuilt-commit has nothing to merge for a commit that doesn't change the files, and leaves no cherry-pick behind" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  git worktree add -q -b layer "$BATS_TEST_TMPDIR/layer" "$(splice rebuild vendor/a)"
  git -C "$BATS_TEST_TMPDIR/layer" commit -q --amend -m "reworded"
  run splice merge --rebuilt-commit layer vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a: $(git rev-parse --short layer)'s changes are in the folder already
     nothing to merge"* ]]
  [ "$(git log -1 --format=%s)" = "local change" ]
  ! git rev-parse --quiet --verify CHERRY_PICK_HEAD
  run splice status
  [ "$status" -eq 0 ]
}

@test "merge --rebuilt-commit has nothing to merge for changes the monorepo made the same way meanwhile" {
  scenario_up_to_date "$monorepo" "$upstream"
  layer_with_a_commit
  echo "from the layer" >vendor/a/other.txt
  git add vendor/a/other.txt
  git commit -q -m "same change"
  run splice merge --rebuilt-commit layer vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"changes are in the folder already
     nothing to merge"* ]]
  [ "$(git log -1 --format=%s)" = "same change" ]
  ! git rev-parse --quiet --verify CHERRY_PICK_HEAD
}

@test "merge --rebuilt-commit refuses a commit with an upstream commit the rebuild lacks, e.g. from a pull in the worktree, and merges nothing" {
  scenario_up_to_date "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "upstream change"
  cd "$monorepo"
  splice fetch vendor/a
  commit_local "$monorepo" vendor/a "local change" local.txt
  git worktree add -q -b layer "$BATS_TEST_TMPDIR/layer" "$(splice rebuild vendor/a)"
  git -C "$BATS_TEST_TMPDIR/layer" -c user.name=Test -c user.email=test@example.com \
    pull -q --no-rebase --no-edit "$upstream" main
  run splice merge --rebuilt-commit layer vendor/a
  [ "$status" -ne 0 ]
  [[ "$output" == *"vendor/a: $(git rev-parse --short layer) has $(git rev-parse --short layer^2), a commit of its upstream that the rebuild lacks, which would come in as a local change
     to take the upstream's commits in instead:
     git splice pull vendor/a" ]]
  [ "$(git log -1 --format=%s)" = "local change" ]
}

@test "merge --rebuilt-commit needs no default upstream, as it merges no upstream branch" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  git config --file vendor/a/.splice upstream.fork.url "$upstream"
  git commit -q -m "vendor/a: add fork" -- vendor/a/.splice
  layer_with_a_commit
  run splice merge --rebuilt-commit layer vendor/a
  [ "$status" -eq 0 ]
  [ "$(cat vendor/a/other.txt)" = "from the layer" ]
}

@test "merge --rebuilt-commit merges a branch merged before and continued from the new rebuild, once it's rebased onto it" {
  scenario_up_to_date "$monorepo" "$upstream"
  layer_with_a_commit
  echo second >"$BATS_TEST_TMPDIR/layer/second.txt"
  git -C "$BATS_TEST_TMPDIR/layer" add second.txt
  git -C "$BATS_TEST_TMPDIR/layer" commit -q -m "add second.txt"
  splice merge --rebuilt-commit layer vendor/a >/dev/null
  git -C "$BATS_TEST_TMPDIR/layer" rebase -q "$(splice rebuild vendor/a)"
  git -C "$BATS_TEST_TMPDIR/layer" rm -q second.txt
  git -C "$BATS_TEST_TMPDIR/layer" commit -q -m "remove second.txt"
  run splice merge --rebuilt-commit layer vendor/a
  [ "$status" -eq 0 ]
  [ ! -e vendor/a/second.txt ]
  [ "$(cat vendor/a/other.txt)" = "from the layer" ]
}

@test "merge --rebuilt-commit refuses a commit that shares no history with the rebuild" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  other="$(git commit-tree "$(git mktree </dev/null)" -m other)"
  run splice merge --rebuilt-commit "$other" vendor/a
  [ "$status" -ne 0 ]
  [[ "$output" == *"shares no history with its rebuild"* ]]
}

@test "merge --rebuilt-commit refuses the options that choose an upstream branch, and more than one splice" {
  scenario_up_to_date "$monorepo" "$upstream"
  layer_with_a_commit
  for option in "--branch main" "--upstream origin" --bump --rebase --no-fork-point; do
    # shellcheck disable=SC2086
    run splice merge --rebuilt-commit layer $option vendor/a
    [ "$status" -ne 0 ]
    [[ "$output" == *"--rebuilt-commit merges the given commit, not an upstream branch
     ${option%% *} doesn't go with it"* ]]
  done
  run splice merge --rebuilt-commit layer --all
  [ "$status" -ne 0 ]
  [[ "$output" == *"--rebuilt-commit takes exactly one splice"* ]]
}

@test "merge says an upstream not fetched in this clone isn't fetched yet, rather than that it has no branch" {
  scenario_init_then_cloned "$monorepo" "$upstream"
  cd "$monorepo"
  run splice merge lib/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"??   lib/a: no upstream branches recorded
     fetch first:
     git splice fetch lib/a"* ]]
  splice fetch lib/a
  run splice merge lib/a
  [ "$status" -eq 0 ]
}

@test "merge still says an upstream isn't fetched yet after its first fetch failed" {
  scenario_init_then_cloned "$monorepo" "$upstream"
  cd "$monorepo"
  mv "$upstream" "$upstream.away"
  run splice fetch lib/a
  [ "$status" -ne 0 ]
  mv "$upstream.away" "$upstream"
  run splice merge lib/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"??   lib/a: no upstream branches recorded
     fetch first:
     git splice fetch lib/a"* ]]
}

@test "pull says the synced commit is gone from its upstream before the ways out of a history it no longer shares" {
  scenario_up_to_date "$monorepo" "$upstream"
  git clone -q --no-local "$monorepo" "$BATS_TEST_TMPDIR/fresh"
  local work="$BATS_TEST_TMPDIR/work"
  git clone -q "$upstream" "$work"
  echo "rewritten" >"$work/file.txt"
  git -C "$work" -c user.name=Test -c user.email=test@example.com commit -q -a --amend -m "seed, rewritten"
  git -C "$work" push -q --force origin HEAD:main
  git -C "$upstream" reflog expire --expire=now --all
  git -C "$upstream" gc -q --prune=now
  cd "$BATS_TEST_TMPDIR/fresh"
  git config user.name "Test"
  git config user.email "test@example.com"
  run splice pull vendor/a
  [ "$status" -ne 0 ]
  [[ "$output" == *"!!   vendor/a: its synced commit $(git config --file vendor/a/.splice splice.commit | cut -c1-7) isn't on its upstream any more"*"pick a side"* ]]
}

# A clone of the monorepo, in $clone, whose synced commit of vendor/a is
# gone from the upstream: pushed to the upstream's feature branch and
# bumped there, merged into main, and the feature branch deleted.
synced_commit_lost_after_bump() {
  scenario_pushed_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  git switch -q -c feature
  echo "an option" >>vendor/a/file.txt
  git commit -q -am "an option"
  splice push vendor/a >/dev/null 2>&1
  splice pull --bump vendor/a >/dev/null
  git switch -q main
  git merge -q --no-ff -m "merge feature" feature
  git -C "$upstream" update-ref -d refs/heads/feature
  git -C "$upstream" gc -q --prune=now
  clone="$BATS_TEST_TMPDIR/clone"
  git clone -q --no-local "$monorepo" "$clone"
  cd "$clone"
  git config user.name "Test"
  git config user.email "test@example.com"
  splice fetch vendor/a >/dev/null
}

@test "status: a synced commit its upstream lost, which the rebuild before its bump makes again, counts as this branch's own" {
  synced_commit_lost_after_bump
  local synced fetched
  synced="$(splice_config vendor/a commit)"
  fetched="$(git -C "$upstream" rev-parse --short main)"
  run splice status vendor/a
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = "??   vendor/a: synced commit ${synced:0:7} isn't on main" ]
  [ "${lines[1]}" = "     made it again here: $fetched and 1 commit on top" ]
  [[ "$output" == *"ahead 1  vendor/a"* ]]
  [ "$(git log -1 --format=%s "$synced")" = "an option" ]
}

@test "push: sends the commits a synced commit made again has above what its upstream has" {
  synced_commit_lost_after_bump
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "an option" ]
}

@test "status: a synced commit the upstream branch's reflog shows it had isn't made again: the upstream rewound it" {
  scenario_pushed_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  echo "an option" >>vendor/a/file.txt
  git commit -q -am "an option"
  splice push vendor/a >/dev/null 2>&1
  splice pull --bump vendor/a >/dev/null
  git -C "$upstream" update-ref refs/heads/main "$(git -C "$upstream" rev-parse main^)"
  splice fetch vendor/a >/dev/null
  run splice status vendor/a
  [[ "$output" != *"made it again here"* ]]
}

# vendor/a's synced commit is one this monorepo pushed to the upstream's
# feature branch and bumped, fast-forwarded into main; the upstream then
# deleted the branch, and its main moved on with a file of its own.
bumped_on_a_deleted_branch() {
  scenario_pushed_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  git switch -q -c feature
  echo "an option" >>vendor/a/file.txt
  git commit -q -am "an option"
  splice push vendor/a >/dev/null 2>&1
  splice pull --bump vendor/a >/dev/null
  git switch -q main
  git merge -q --ff-only feature
  git -C "$upstream" update-ref -d refs/heads/feature
  seed_bare_repo "$upstream" "upstream moves on" main other.txt
}

@test "status: a synced commit made again after two pushes and bumps makes the earlier one again first" {
  scenario_pushed_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  git switch -q -c feature
  local option
  for option in one two; do
    echo "option $option" >>vendor/a/file.txt
    git commit -q -am "option $option"
    splice push vendor/a >/dev/null 2>&1
    splice pull --bump vendor/a >/dev/null
  done
  git switch -q main
  git merge -q --no-ff -m "merge feature" feature
  git -C "$upstream" update-ref -d refs/heads/feature
  git -C "$upstream" gc -q --prune=now
  clone="$BATS_TEST_TMPDIR/clone"
  git clone -q --no-local "$monorepo" "$clone"
  cd "$clone"
  splice fetch vendor/a >/dev/null
  run splice status vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"made it again here: $(git -C "$upstream" rev-parse --short main) and 2 commits on top"* ]]
  [[ "$output" == *"ahead 2  vendor/a"* ]]
}

@test "pull --rebase: refuses a synced commit made again, whose own commits can sit below the last sync, and changes nothing" {
  bumped_on_a_deleted_branch
  local before synced fetched
  before="$(git rev-parse HEAD)"
  synced="$(splice_config vendor/a commit)"
  fetched="$(git -C "$upstream" rev-parse main~1)"
  run splice pull --rebase vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"vendor/a: synced commit ${synced:0:7} was made again here
     --rebase doesn't replay what's above ${fetched:0:7}; pull without --rebase"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "pull --rebase --recursive: refuses a synced commit made again before it moves anywhere" {
  bumped_on_a_deleted_branch
  local before
  before="$(git rev-parse HEAD)"
  run splice pull --rebase --recursive vendor/a
  [ "$status" -ne 0 ]
  [[ "$output" == *"was made again here
     --rebase doesn't replay"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
  git symbolic-ref -q HEAD
}

@test "pull: merges a synced commit made again, keeping its commits above what its upstream has" {
  bumped_on_a_deleted_branch
  run splice pull vendor/a
  [ "$status" -eq 0 ]
  [ "$(splice_config vendor/a commit)" = "$(git -C "$upstream" rev-parse main)" ]
  [[ "$(cat vendor/a/file.txt)" == *"an option" ]]
  [ -f vendor/a/other.txt ]
}

@test "push: on a new branch, compares a synced commit made again with the upstream's default branch, and creates the branch" {
  synced_commit_lost_after_bump
  git switch -q -c next-feature
  echo "next" >>vendor/a/file.txt
  git commit -q -am "next"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"pushed"*"to next-feature"* ]]
  [ "$(git -C "$upstream" log -1 --format=%s next-feature)" = "next" ]
}

@test "merge --bump: reports a temporary state file write failure without committing" {
  scenario_pushed_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  head="$(git rev-parse HEAD)"
  state="$(git rev-parse HEAD:vendor/a/.splice)"
  export TMPDIR="$BATS_TEST_TMPDIR/state-temp"
  mkdir "$TMPDIR"
  stub_git '
    if [[ "$1" = cat-file && "$2" = blob && "$3" = HEAD:vendor/a/.splice ]]; then
      for folder in "$TMPDIR"/git-splice-*; do
        mkdir "$folder/tmp"
      done
    fi
  '
  run splice merge --bump vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"can't write temporary state file for vendor/a: "* ]]
  [ "$(git rev-parse HEAD)" = "$head" ]
  [ "$(git hash-object vendor/a/.splice)" = "$state" ]
}
