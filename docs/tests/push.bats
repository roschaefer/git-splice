setup() {
  load 'helpers/fixtures'
  hermetic_git_config
  local scenario
  for scenario in \
    01-everyday-sync/02-up-to-date \
    01-everyday-sync/02-up-to-date/02-push-ahead \
    01-everyday-sync/02-up-to-date/01-pull-ahead \
    01-everyday-sync/02-up-to-date/02-push-ahead/03-diverged-common-ancestor \
    06-rewritten-history/03-diverged-unrelated-history \
    01-everyday-sync/04-never-fetched \
    02-starting-a-splice/04-init-new-upstream \
    03-branches-and-teamwork/01-feature-branch-unchanged \
    03-branches-and-teamwork/01-feature-branch-unchanged/01-feature-branch-changed \
    01-everyday-sync/02-up-to-date/03-diverged-then-pulled \
    01-everyday-sync/02-up-to-date/02-push-ahead/01-pushed-then-pulled/01-pushed-then-changed \
    04-upstreams/03-shared-remote-url \
    04-upstreams/01-default-branch \
    01-everyday-sync/02-up-to-date/02-push-ahead/02-uncommitted-changes \
    06-rewritten-history/02-upstream-rewritten-equal-tree; do
    load "../09-scenarios/$scenario/setup"
  done
  load '../04-advanced-workflows/rebase-setup'
  monorepo="$BATS_TEST_TMPDIR/monorepo"
  upstream="$BATS_TEST_TMPDIR/upstream.git"
}

@test "push: publishes the rebuilt commits and updates the private ref" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  local rebuilt
  rebuilt="$(splice rebuild vendor/a)"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a: pushed ${rebuilt:0:7} to main"* ]]
  [ "$(git -C "$upstream" rev-parse main)" = "$rebuilt" ]
  [ "$(git rev-parse "$(upstream_refs "$upstream")main")" = "$rebuilt" ]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "local change" ]
  ! git -C "$upstream" cat-file -e main:.splice 2>/dev/null
}

@test "push: writes nothing to the monorepo and creates no Git remote" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  local before
  before="$(git rev-parse HEAD)"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [ "$(git rev-parse HEAD)" = "$before" ]
  [ -z "$(git status --porcelain)" ]
  [ -z "$(git remote)" ]
}

@test "push: a plain git push has nowhere to send the monorepo" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  git config push.autoSetupRemote true
  git checkout -q -b topic
  run git push
  [ "$status" -ne 0 ]
  ! git -C "$upstream" rev-parse --verify --quiet topic
}

@test "push: then pushing again has nothing to do" {
  scenario_pushed_then_changed "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  run splice push vendor/a
  [[ "$output" == *"vendor/a: nothing to push"* ]]
}

@test "push: after pulling a divergence, sends the local commit and a merge" {
  scenario_diverged_then_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" rev-list --count --merges main)" -eq 1 ]
  git -C "$upstream" log --format=%s main | grep -qx "local change"
}

@test "push: refuses when upstream has commits this branch lacks" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   vendor/a: upstream has commits this branch lacks" ]
}

@test "push: after 'git rebase main', states only that upstream has commits this branch lacks: whether they're copies to replace or work to pull in is the user's call" {
  scenario_feature_branch_behind_default_branch "$monorepo" "$upstream"
  git -C "$monorepo" rebase -q main
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [ "$output" = "!!   vendor/a: upstream has commits this branch lacks
!!   Failed: vendor/a" ]
}

@test "push: --force has nothing to push when upstream rewrote its history to the folder's files, and doesn't undo the rewrite" {
  scenario_upstream_rewritten_equal_tree "$monorepo" "$upstream"
  cd "$monorepo"
  local rewritten
  rewritten="$(git -C "$upstream" rev-parse main)"
  run splice push --force vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: nothing to push" ]
  [ "$(git -C "$upstream" rev-parse main)" = "$rewritten" ]
}

@test "push: nothing to push when upstream is ahead" {
  scenario_pull_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"upstream is ahead"* ]]
}

@test "push: --force discards commits only upstream has" {
  scenario_pull_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push --force vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "seed" ]
  [ "$(splice_state vendor/a)" = up-to-date ]
}

@test "push: --force works after upstream lost the synced commit" {
  scenario_push_ahead "$monorepo" "$upstream"
  # Upstream is rebuilt from scratch, so the synced commit is gone for good,
  # as in a fresh clone of the monorepo.
  rm -rf "$upstream"
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "brand new unrelated history"
  cd "$monorepo"
  git for-each-ref --format='delete %(refname)' refs/splices/ | git update-ref --stdin
  git reflog expire --expire=now --all && git gc -q --prune=now
  fetch_splice "$monorepo" "$upstream" vendor/a
  ! git cat-file -e "$(splice_config vendor/a commit)^{commit}" 2>/dev/null
  [ "$(splice_state vendor/a)" = missing-synced ]
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"synced commit $(splice_config vendor/a commit | cut -c1-7) isn't here
     fetch it, or check that upstream has it:
     git splice fetch vendor/a"* ]]
  run splice push --force vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "local change" ]
}

@test "push: refuses unrelated history, --force overwrites it" {
  scenario_diverged_unrelated_history "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"pick a side"* ]]
  run splice push --force vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "local change" ]
}

@test "push --force: without the synced commit here, the rebuild starts from nothing, and push says to record what it pushed with pull --bump" {
  scenario_push_ahead "$monorepo" "$upstream"
  rm -rf "$upstream"
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "brand new unrelated history"
  cd "$monorepo"
  git for-each-ref --format='delete %(refname)' refs/splices/ | git update-ref --stdin
  git reflog expire --expire=now --all && git gc -q --prune=now
  fetch_splice "$monorepo" "$upstream" vendor/a
  local synced head pushed
  synced="$(splice_config vendor/a commit)"
  head="$(git rev-parse HEAD)"
  [ "$(splice_state vendor/a)" = missing-synced ]
  run splice push --force vendor/a
  [ "$status" -eq 0 ]
  pushed="$(git -C "$upstream" rev-parse main)"
  [ "$output" = "$(printf '%s\n' "ok   vendor/a: pushed ${pushed:0:7} to main" "??   vendor/a: record ${pushed:0:7} as the synced commit before the next change to it
     git splice pull --bump vendor/a")" ]
  [ "$(git rev-parse HEAD)" = "$head" ]
  [ "$(splice_config vendor/a commit)" = "$synced" ]
  run splice pull --bump vendor/a
  [ "$status" -eq 0 ]
  [ "$(splice_config vendor/a commit)" = "$pushed" ]
  commit_local "$monorepo" vendor/a "next change"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" rev-parse main^)" = "$pushed" ]
}

@test "push --force: quotes shell metacharacters in the recovery hint" {
  scenario_push_ahead "$monorepo" "$upstream"
  rm -rf "$upstream"
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "brand new unrelated history"
  cd "$monorepo"
  git mv vendor/a "vendor/a;b"
  git commit -qm "move splice"
  git for-each-ref --format='delete %(refname)' refs/splices/ | git update-ref --stdin
  git reflog expire --expire=now --all && git gc -q --prune=now
  fetch_splice "$monorepo" "$upstream" "vendor/a;b"
  local synced head pushed
  synced="$(splice_config "vendor/a;b" commit)"
  head="$(git rev-parse HEAD)"
  [ "$(splice_state "vendor/a;b")" = missing-synced ]
  run splice push --force "vendor/a;b"
  [ "$status" -eq 0 ]
  pushed="$(git -C "$upstream" rev-parse main)"
  [ "$output" = "$(printf '%s\n' "ok   vendor/a;b: pushed ${pushed:0:7} to main" "??   vendor/a;b: record ${pushed:0:7} as the synced commit before the next change to it
     git splice pull --bump 'vendor/a;b'")" ]
  [ "$(git rev-parse HEAD)" = "$head" ]
  [ "$(splice_config "vendor/a;b" commit)" = "$synced" ]
  run splice pull --bump "vendor/a;b"
  [ "$status" -eq 0 ]
  [ "$(splice_config "vendor/a;b" commit)" = "$pushed" ]
  commit_local "$monorepo" "vendor/a;b" "next change"
  run splice push "vendor/a;b"
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" rev-parse main^)" = "$pushed" ]
}

@test "push --force: says again to record the pushed commit with pull --bump when a retry finds it upstream already" {
  scenario_push_ahead "$monorepo" "$upstream"
  lose_synced_commit vendor/a
  run splice push --force vendor/a
  [ "$status" -eq 0 ]
  local pushed
  pushed="$(git -C "$upstream" rev-parse main)"
  run splice push --force vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "$(printf '%s\n' "ok   vendor/a: nothing to push" "??   vendor/a: record ${pushed:0:7} as the synced commit before the next change to it
     git splice pull --bump vendor/a")" ]
}

@test "push --force: puts -- before a splice path that starts with a dash in the pull --bump hint" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  git mv vendor/a -- -a
  git commit -qm "move splice"
  lose_synced_commit -a
  run splice push --force -- -a
  [ "$status" -eq 0 ]
  local pushed
  pushed="$(git -C "$upstream" rev-parse main)"
  [ "${lines[1]}" = "??   -a: record ${pushed:0:7} as the synced commit before the next change to it" ]
  [ "${lines[2]}" = "     git splice pull --bump -- -a" ]
  run splice pull --bump -- -a
  [ "$status" -eq 0 ]
  [ "$(splice_config -a commit)" = "$pushed" ]
}

@test "push --force: says nothing about pull --bump when the rebuild builds on the synced commit, which the monorepo's record still names" {
  scenario_diverged_unrelated_history "$monorepo" "$upstream"
  cd "$monorepo"
  local synced pushed
  synced="$(splice_config vendor/a commit)"
  run splice push --force vendor/a
  [ "$status" -eq 0 ]
  pushed="$(git -C "$upstream" rev-parse main)"
  git merge-base --is-ancestor "$synced" "$pushed"
  [ "$output" = "ok   vendor/a: pushed ${pushed:0:7} to main" ]
}

@test "push: --branch to a branch with unrelated history suggests the --force push with the same --branch" {
  scenario_diverged_unrelated_history "$monorepo" "$upstream"
  cd "$monorepo"
  git switch -q -c feature
  run splice push --branch main vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"git splice push --branch main --force -- vendor/a"* ]]
}

@test "push: asks for a fetch only when the rebuild needs a missing commit" {
  scenario_never_fetched "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "local change"
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"synced commit"*"isn't here"* ]]
  run splice push --force vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"synced commit"*"isn't here"* ]]
  splice fetch vendor/a >/dev/null
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "local change" ]
}

@test "push: an omitted branch value cannot publish a branch named after the next option" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push --branch --all vendor/a
  [ "$status" -ne 0 ]
  [[ "$output" == *"--branch"* ]]
  ! git -C "$upstream" show-ref --verify --quiet refs/heads/--all
}

@test "push: local clone pushes available commits without fetching the upstream first" {
  scenario_push_ahead "$monorepo" "$upstream"
  local clone="$BATS_TEST_TMPDIR/clone"
  git clone -q "$monorepo" "$clone"
  cd "$clone"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"attempting push"* ]]
  [[ "$output" != *"creates it"* ]]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "local change" ]
  [ "$(splice_state vendor/a)" = up-to-date ]
}

@test "push: remote rejects an unseen divergence without a prior splice fetch" {
  scenario_push_ahead "$monorepo" "$upstream"
  local clone="$BATS_TEST_TMPDIR/clone" before
  git clone -q "$monorepo" "$clone"
  seed_bare_repo "$upstream" "unseen upstream change"
  before="$(git -C "$upstream" rev-parse main)"
  cd "$clone"
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"push failed"* ]]
  [[ "$output" != *"creates it"* ]]
  [ "$(git -C "$upstream" rev-parse main)" = "$before" ]
  git config --local --get-regexp '^splice\..*\.url$'
}

@test "push: --force can replace an unseen upstream tip without fetching first" {
  scenario_push_ahead "$monorepo" "$upstream"
  local clone="$BATS_TEST_TMPDIR/clone"
  git clone -q "$monorepo" "$clone"
  seed_bare_repo "$upstream" "unseen upstream change"
  cd "$clone"
  run splice push --force vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "local change" ]
}

@test "push: second URL sharing available commits needs no separate fetch" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  git config url."$upstream".insteadOf https://mirror.example.com/a.git
  git config --file vendor/a/.splice upstream.origin.url https://mirror.example.com/a.git
  git commit -qam "use another URL"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "local change" ]
}

@test "push: plain Git fetch supplies missing objects without a splice fetch" {
  scenario_never_fetched "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "local change"
  cd "$monorepo"
  git fetch -q "$upstream" main
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "local change" ]
}

@test "push: init allocates no key until publishing its first branch" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null
  ! git config --local --get-regexp '^splice\..*\.url$'
  run splice push lib/a
  [ "$status" -eq 0 ]
  git config --local --get-regexp '^splice\..*\.url$'
  [ -n "$(git for-each-ref refs/splices/)" ]
  [ -z "$(git for-each-ref 'refs/splices/*/fetched')" ]
}

@test "push: creates a missing upstream branch only if it has commits upstream's default branch lacks" {
  scenario_feature_branch_unchanged "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push vendor/a
  [[ "$output" == *"nothing to push (upstream has no 'feature' branch, and a PR to 'main' would show no changes)"* ]]
  ! git -C "$upstream" rev-parse --verify --quiet feature
  commit_local "$monorepo" "vendor/a" "local change"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"no local record of upstream's 'feature' branch
     attempting push"* ]]
  [ "$(git -C "$upstream" log -1 --format=%s feature)" = "local change" ]
  [ "$(git -C "$upstream" rev-parse feature^)" = "$(git -C "$upstream" rev-parse main)" ]
}

@test "push: doesn't create a missing upstream branch a PR from which would show no changes, though its commits are new" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  git -C "$monorepo" revert --no-edit HEAD >/dev/null
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"nothing to push (upstream has no 'feature' branch, and a PR to 'main' would show no changes)"* ]]
  ! git -C "$upstream" rev-parse --verify --quiet feature
}

@test "push: --branch pushes to the named upstream branch, not the one named like the current branch" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push --branch main vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"ok   vendor/a: pushed "*" to main"* ]]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "local change" ]
  ! git -C "$upstream" rev-parse --verify --quiet feature
}

@test "push: --branch creates the named upstream branch, as a push creates the one named like the current branch" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push --branch development vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"no local record of upstream's 'development' branch
     attempting push"* ]]
  [ "$(git -C "$upstream" log -1 --format=%s development)" = "local change" ]
  ! git -C "$upstream" rev-parse --verify --quiet feature
}

@test "push: --branch to a branch upstream is ahead on suggests the pull with the same --branch" {
  scenario_pull_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  git switch -q -c feature
  run splice push --branch main vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: nothing to push (upstream is ahead)
     to bring it in:
     git splice pull --branch main vendor/a" ]
}

@test "push: --branch needs a branch's name" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push vendor/a --branch
  [ "$status" -ne 0 ]
  [[ "$output" == *"a value is required for '--branch"* ]]
}

@test "push: creates a missing upstream branch for commits from the branch it was cut from that upstream lacks" {
  load '../09-scenarios/03-branches-and-teamwork/02-feature-branch-from-main/setup'
  scenario_feature_branch_from_main "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"no local record of upstream's 'feature' branch
     attempting push"* ]]
  [ "$(git -C "$upstream" log -1 --format=%s feature)" = "local change" ]
  [ "$(git -C "$upstream" rev-parse feature^)" = "$(git -C "$upstream" rev-parse main)" ]
}

@test "push: connects with the repository's core.sshCommand, as git push does" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  # Stands in for ssh: records how git called it, then runs the command it
  # was asked to run on the "host", here the local upstream's receive-pack.
  cat >"$BATS_TEST_TMPDIR/fake-ssh" <<'SH'
#!/usr/bin/env bash
printf '%s\n' "GIT_SSH_COMMAND=${GIT_SSH_COMMAND-unset}" "$@" >>"$BATS_TEST_TMPDIR/ssh.log"
exec sh -c "${@: -1}"
SH
  chmod +x "$BATS_TEST_TMPDIR/fake-ssh"
  git config core.sshCommand "$BATS_TEST_TMPDIR/fake-ssh"
  git config "url.ssh://git.example.com$upstream.pushInsteadOf" "$upstream"
  BATS_TEST_TMPDIR="$BATS_TEST_TMPDIR" run splice push vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: pushed $(git rev-parse --short=7 "$(upstream_refs "$upstream")main") to main" ]
  grep -qx "GIT_SSH_COMMAND=unset" "$BATS_TEST_TMPDIR/ssh.log"
  grep -qx "git.example.com" "$BATS_TEST_TMPDIR/ssh.log"
  ! grep -q "ControlMaster" "$BATS_TEST_TMPDIR/ssh.log"
}

@test "push: on the default branch, pushes to upstream's default branch" {
  scenario_default_branch "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"to master"* ]]
  [ "$(git -C "$upstream" log -1 --format=%s master)" = "local change" ]
  ! git -C "$upstream" rev-parse --verify --quiet main
}

@test "push: needs paths or --all, and pushes every changed splice with --all" {
  scenario_shared_remote_url "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push
  [ "$status" -eq 1 ]
  commit_local "$monorepo" "vendor/b" "change in b"
  run splice push --all
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a: nothing to push"* ]]
  [[ "$output" == *"vendor/b: pushed"* ]]
}

@test "push: warns about uncommitted changes and pushes only committed ones" {
  scenario_uncommitted_changes "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"??   vendor/a: uncommitted changes aren't pushed
     commit them first"* ]]
  [[ "$output" == *"vendor/a: pushed"* ]]
  [ "$(git -C "$upstream" show main:file.txt)" = "$(git show HEAD:vendor/a/file.txt)" ]
}

@test "push: says so when it can't check for uncommitted changes" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  # An invalid value that only git status reads makes it fail.
  git config status.relativePaths bogus
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"??   vendor/a: could not check for uncommitted changes (git status failed)
     only committed ones are pushed"* ]]
  [[ "$output" == *"vendor/a: pushed"* ]]
}

# Prints the rebuild of vendor/a with its last commit's message replaced
# by <message>, as an edit in a separate worktree would make it.
reworded_rebuild() {
  local rebuilt
  rebuilt="$(splice rebuild vendor/a)"
  git commit-tree --no-gpg-sign "$rebuilt^{tree}" -p "$rebuilt^" -m "$1"
}

@test "push --rebuilt-commit: pushes the given commit instead of the rebuild, e.g. with a reworded message, and asks for a pull before the next change" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  local edited
  edited="$(reworded_rebuild "fix the parser")"
  run splice push --rebuilt-commit "$edited" vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "$(printf '%s\n' "ok   vendor/a: pushed ${edited:0:7} to main" "??   vendor/a: record ${edited:0:7} as the synced commit before the next change to it
     git splice pull --bump vendor/a")" ]
  [ "$(git -C "$upstream" rev-parse main)" = "$edited" ]
  [ "$(git rev-parse "$(upstream_refs "$upstream")main")" = "$edited" ]
}

@test "push --rebuilt-commit: asks for the pull again when a retry finds the commit upstream already" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  local edited
  edited="$(reworded_rebuild "fix the parser")"
  run splice push --rebuilt-commit "$edited" vendor/a
  [ "$status" -eq 0 ]
  run splice push --rebuilt-commit "$edited" vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "$(printf '%s\n' "ok   vendor/a: nothing to push" "??   vendor/a: record ${edited:0:7} as the synced commit before the next change to it
     git splice pull --bump vendor/a")" ]
}

@test "push --rebuilt-commit: doesn't ask for a pull for the unchanged rebuild, which the monorepo builds on already" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  local rebuilt
  rebuilt="$(splice rebuild vendor/a)"
  run splice push --rebuilt-commit "$rebuilt" vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: pushed ${rebuilt:0:7} to main" ]
  run splice pull vendor/a
  [ "$output" = "$(printf '%s\n' "ok   vendor/a fetched" "ok   vendor/a: nothing to pull")" ]
}

@test "push --rebuilt-commit: asks for pull --bump for an ancestor of the rebuild with its files, e.g. without a commit and its revert" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  commit_local "$monorepo" vendor/a "temporary" tmp.txt
  git rm -q vendor/a/tmp.txt && git commit -q -m "revert temporary"
  local edited
  edited="$(splice rebuild vendor/a)~2"
  edited="$(git rev-parse "$edited")"
  run splice push --rebuilt-commit "$edited" vendor/a
  [ "$status" -eq 0 ]
  [ "${lines[1]}" = "??   vendor/a: record ${edited:0:7} as the synced commit before the next change to it" ]
  [ "${lines[2]}" = "     git splice pull --bump vendor/a" ]
  run splice pull --bump vendor/a
  [ "$status" -eq 0 ]
  [ "$(splice_config vendor/a commit)" = "$edited" ]
  commit_local "$monorepo" vendor/a "next change"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log --format=%s main)" = "$(printf '%s\n' "next change" "local change" "seed")" ]
}

# A splice whose synced commit the upstream lost: the upstream has only
# unrelated history, and the monorepo has neither the synced commit nor a
# fetch marker for it.
lose_synced_commit() {
  local path="$1"
  rm -rf "$upstream"
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "brand new unrelated history"
  cd "$monorepo"
  git for-each-ref --format='delete %(refname)' refs/splices/ | git update-ref --stdin
  git reflog expire --expire=now --all && git gc -q --prune=now
  fetch_splice "$monorepo" "$upstream" "$path"
}

@test "push: quotes shell metacharacters in the fetch hint for a synced commit that isn't here" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  git mv vendor/a "vendor/a;b"
  git commit -qm "move splice"
  lose_synced_commit "vendor/a;b"
  local synced
  synced="$(splice_config "vendor/a;b" commit)"
  run splice push "vendor/a;b"
  [ "$status" -eq 1 ]
  [[ "$output" == *"synced commit ${synced:0:7} isn't here
     fetch it, or check that upstream has it:
     git splice fetch 'vendor/a;b'"* ]]
}

@test "push --force --rebuilt-commit: refuses a commit older than the synced commit, which nothing could record" {
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "seed"
  seed_bare_repo "$upstream" "second"
  init_monorepo "$monorepo"
  add_splice "$monorepo" "$upstream" vendor/a
  cd "$monorepo"
  echo seed >vendor/a/file.txt && git commit -q -am "revert second"
  local synced
  synced="$(splice_config vendor/a commit)"
  run splice push --force --rebuilt-commit "$synced^" vendor/a
  [ "$status" -eq 1 ]
  [ "$output" = "!!   vendor/a: pull can't record $(git rev-parse --short=7 "$synced^") as the synced commit
     it isn't newer than ${synced:0:7}, so the next push would publish the
     rebuild's commits after it again" ]
  [ "$(git -C "$upstream" rev-parse main)" = "$synced" ]
}

@test "push --rebuilt-commit: refuses the synced commit itself, e.g. without commits that cancel each other out" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  commit_local "$monorepo" vendor/a "temporary" tmp.txt
  git rm -q vendor/a/tmp.txt && git commit -q -m "revert temporary"
  local synced
  synced="$(splice_config vendor/a commit)"
  run splice push --rebuilt-commit "$synced" vendor/a
  [ "$status" -eq 1 ]
  [ "$output" = "!!   vendor/a: pull can't record ${synced:0:7} as the synced commit
     it isn't newer than ${synced:0:7}, so the next push would publish the
     rebuild's commits after it again" ]
}

@test "push --force --rebuilt-commit: asks for a pull while the synced commit isn't here, even for the rebuild" {
  scenario_push_ahead "$monorepo" "$upstream"
  rm -rf "$upstream"
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "brand new unrelated history"
  cd "$monorepo"
  git for-each-ref --format='delete %(refname)' refs/splices/ | git update-ref --stdin
  git reflog expire --expire=now --all && git gc -q --prune=now
  fetch_splice "$monorepo" "$upstream" vendor/a
  local rebuilt
  local before
  before="$(git -C "$upstream" rev-parse main)"
  splice push --force vendor/a >/dev/null
  rebuilt="$(git -C "$upstream" rev-parse main)"
  git -C "$upstream" update-ref refs/heads/main "$before"
  fetch_splice "$monorepo" "$upstream" vendor/a
  run splice push --force --rebuilt-commit "$rebuilt" vendor/a
  [ "$status" -eq 0 ]
  [ "${lines[1]}" = "??   vendor/a: record ${rebuilt:0:7} as the synced commit before the next change to it" ]
  [ "${lines[2]}" = "     git splice pull --bump vendor/a" ]
}

@test "push --rebuilt-commit: replaces a published commit with a reworded one, with --force" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  local published edited
  published="$(git -C "$upstream" rev-parse main)"
  edited="$(reworded_rebuild "fix the parser")"
  run splice push --rebuilt-commit "$edited" vendor/a
  [ "$status" -eq 1 ]
  [ "$(git -C "$upstream" rev-parse main)" = "$published" ]
  run splice push --force --rebuilt-commit "$edited" vendor/a
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = "ok   vendor/a: pushed ${edited:0:7} to main" ]
  [ "$(git -C "$upstream" rev-parse main)" = "$edited" ]
  run splice push --rebuilt-commit "$edited" vendor/a
  [ "${lines[0]}" = "ok   vendor/a: nothing to push" ]
}

@test "push --rebuilt-commit: creates a missing upstream branch with the given commit" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  local edited
  edited="$(reworded_rebuild "fix the parser")"
  run splice push --rebuilt-commit="$edited" vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" rev-parse feature)" = "$edited" ]
}

@test "push --rebuilt-commit: creates a missing upstream branch with the given commit, even one upstream's default branch has, and asks for a pull" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  local edited
  edited="$(reworded_rebuild "fix the parser")"
  git push -q "$upstream" "$edited:refs/heads/main"
  fetch_splice "$monorepo" "$upstream" vendor/a
  run splice push --rebuilt-commit "$edited" vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" rev-parse feature)" = "$edited" ]
  [[ "$output" == *"as the synced commit before the next change to it
     git splice pull --bump vendor/a"* ]]
}

@test "push --rebuilt-commit: refuses a commit with other files than the folder, which only a monorepo commit may change" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  local rebuilt other
  rebuilt="$(splice rebuild vendor/a)"
  other="$(git commit-tree --no-gpg-sign "$(git rev-parse "$rebuilt^^{tree}")" -p "$rebuilt" -m "undo")"
  run splice push --rebuilt-commit "$other" vendor/a
  [ "$status" -eq 1 ]
  [ "$output" = "!!   vendor/a: ${other:0:7} has other files than the folder
     --rebuilt-commit only takes edits to the history; commit changes to
     files in the monorepo" ]
  [ "$(git -C "$upstream" rev-parse main)" = "$(splice_config vendor/a commit)" ]
}

@test "push --rebuilt-commit: refuses a commit that doesn't contain the synced commit, even where the upstream would take it" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  local root synced
  root="$(git commit-tree --no-gpg-sign "$(splice rebuild vendor/a)^{tree}" -m "squashed")"
  synced="$(splice_config vendor/a commit)"
  run splice push --rebuilt-commit "$root" vendor/a
  [ "$status" -eq 1 ]
  [ "$output" = "!!   vendor/a: ${root:0:7} doesn't contain the synced commit ${synced:0:7}
     edit only the commits after it, or replace published ones with
     --force" ]
  ! git -C "$upstream" rev-parse --verify --quiet feature
}

# Like scenario_push_ahead, but the synced commit U(H) ("second") has a
# parent ("seed"), so a commit before U(H) can be edited.
scenario_push_ahead_after_two() {
  make_bare_repo "$2"
  seed_bare_repo "$2" "seed"
  seed_bare_repo "$2" "second"
  init_monorepo "$1"
  add_splice "$1" "$2" "vendor/a"
  commit_local "$1" "vendor/a" "local change"
}

# Prints the rebuild of vendor/a with the synced commit's message replaced
# by <message>: an edit to history the upstream already has.
reworded_synced() {
  local synced rebuilt second
  synced="$(splice_config vendor/a commit)"
  rebuilt="$(splice rebuild vendor/a)"
  second="$(git commit-tree --no-gpg-sign "$synced^{tree}" -p "$synced^" -m "$1")"
  git commit-tree --no-gpg-sign "$rebuilt^{tree}" -p "$second" -m "local change"
}

@test "push --rebuilt-commit: refuses to edit the synced commit without --force" {
  scenario_push_ahead_after_two "$monorepo" "$upstream"
  cd "$monorepo"
  local edited synced
  edited="$(reworded_synced "second, reworded")"
  synced="$(splice_config vendor/a commit)"
  run splice push --rebuilt-commit "$edited" vendor/a
  [ "$status" -eq 1 ]
  [ "$output" = "!!   vendor/a: ${edited:0:7} doesn't contain the synced commit ${synced:0:7}
     edit only the commits after it, or replace published ones with
     --force" ]
  [ "$(git -C "$upstream" rev-parse main)" = "$synced" ]
}

@test "push --force --rebuilt-commit: edits history before the synced commit, and the next pull records it" {
  scenario_push_ahead_after_two "$monorepo" "$upstream"
  cd "$monorepo"
  local edited
  edited="$(reworded_synced "second, reworded")"
  run splice push --force --rebuilt-commit "$edited" vendor/a
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = "ok   vendor/a: pushed ${edited:0:7} to main" ]
  [ "$(git -C "$upstream" log --format=%s main)" = "$(printf '%s\n' "local change" "second, reworded" "seed")" ]
  run splice pull vendor/a
  [ "$status" -eq 0 ]
  [ "$(splice_config vendor/a commit)" = "$edited" ]
  run splice push vendor/a
  [ "$output" = "ok   vendor/a: nothing to push" ]
}

@test "push --force --rebuilt-commit: takes a commit without shared history too, as push --force does" {
  scenario_push_ahead_after_two "$monorepo" "$upstream"
  cd "$monorepo"
  local root
  root="$(git commit-tree --no-gpg-sign "$(splice rebuild vendor/a)^{tree}" -m "squashed")"
  run splice push --force --rebuilt-commit "$root" vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" rev-parse main)" = "$root" ]
  run splice pull vendor/a
  [ "$status" -eq 0 ]
  [ "$(splice_config vendor/a commit)" = "$root" ]
}

# Builds a monorepo at $1 and upstream at $2 for history shape $3, with
# the synced commit U(H) "second" on top of "seed", and prints the commit to
# give --rebuilt-commit.
rebuilt_commit_shape() {
  local monorepo="$1" upstream="$2" shape="$3" synced rebuilt
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "seed"
  seed_bare_repo "$upstream" "second"
  init_monorepo "$monorepo"
  add_splice "$monorepo" "$upstream" vendor/a
  cd "$monorepo"
  synced="$(splice_config vendor/a commit)"
  case "$shape" in
    reworded-after-U | reworded-U | rebuild | root)
      commit_local "$monorepo" vendor/a "local change"
      ;;
    without-cancelling-commits)
      commit_local "$monorepo" vendor/a "local change"
      commit_local "$monorepo" vendor/a "temporary" tmp.txt
      git rm -q vendor/a/tmp.txt && git commit -q -m "revert temporary"
      ;;
    U)
      commit_local "$monorepo" vendor/a "temporary" tmp.txt
      git rm -q vendor/a/tmp.txt && git commit -q -m "revert temporary"
      ;;
    older-than-U)
      echo seed >vendor/a/file.txt && git commit -q -am "revert second"
      ;;
    unchanged-since-U)
      seed_bare_repo "$upstream" "upstream change"
      fetch_splice "$monorepo" "$upstream" vendor/a
      ;;
  esac
  rebuilt="$(splice rebuild vendor/a)"
  case "$shape" in
    reworded-after-U) git commit-tree --no-gpg-sign "$rebuilt^{tree}" -p "$rebuilt^" -m "reworded" ;;
    reworded-U) reworded_synced "second, reworded" ;;
    rebuild | unchanged-since-U) echo "$rebuilt" ;;
    root) git commit-tree --no-gpg-sign "$rebuilt^{tree}" -m "squashed" ;;
    without-cancelling-commits) git rev-parse "$rebuilt~2" ;;
    U) echo "$synced" ;;
    older-than-U) git rev-parse "$synced^" ;;
  esac
}

@test "push --rebuilt-commit: accepts exactly the commits the monorepo rebuilds after pull --bump, so the next push sends nothing else" {
  local shape given accepted rebuilds
  for shape in reworded-after-U reworded-U rebuild root without-cancelling-commits unchanged-since-U U older-than-U; do
    given="$(rebuilt_commit_shape "$BATS_TEST_TMPDIR/$shape/m" "$BATS_TEST_TMPDIR/$shape/u.git" "$shape")"
    cd "$BATS_TEST_TMPDIR/$shape/m"
    run splice push --force --rebuilt-commit "$given" vendor/a
    accepted=$([ "$status" -eq 0 ] && echo yes || echo no)

    given="$(rebuilt_commit_shape "$BATS_TEST_TMPDIR/$shape/m2" "$BATS_TEST_TMPDIR/$shape/u2.git" "$shape")"
    cd "$BATS_TEST_TMPDIR/$shape/m2"
    git push -q --force "$BATS_TEST_TMPDIR/$shape/u2.git" "$given:refs/heads/main"
    run splice pull --bump vendor/a
    rebuilds=$([ "$(splice rebuild vendor/a)" = "$given" ] && echo yes || echo no)

    echo "$shape: push accepts: $accepted, rebuilt after pull --bump: $rebuilds"
    [ "$accepted" = "$rebuilds" ]
  done
}

@test "push --rebuilt-commit: refuses while the synced commit isn't here, since the given commit can't contain it" {
  scenario_never_fetched "$monorepo" "$upstream"
  cd "$monorepo"
  local root synced
  content_tree HEAD vendor/a
  root="$(git commit-tree --no-gpg-sign "$CONTENT_TREE" -m "squashed")"
  synced="$(splice_config vendor/a commit)"
  run splice push --rebuilt-commit "$root" vendor/a
  [ "$status" -eq 1 ]
  [ "$output" = "!!   vendor/a: synced commit ${synced:0:7} isn't available locally
     to fetch it:
     git splice fetch vendor/a" ]
  [ "$(git -C "$upstream" rev-parse main)" = "$synced" ]
}

@test "push --rebuilt-commit: takes a commit and exactly one splice" {
  scenario_shared_remote_url "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push --rebuilt-commit nope vendor/a
  [ "$output" = "!!   --rebuilt-commit: unknown commit: nope" ]
  run splice push --rebuilt-commit HEAD vendor/a vendor/b
  [ "$output" = "!!   --rebuilt-commit takes exactly one splice" ]
  run splice push --rebuilt-commit HEAD --all
  [ "$output" = "!!   --rebuilt-commit takes exactly one splice" ]
  run splice push vendor/a --rebuilt-commit
  [[ "$output" == *"a value is required for '--rebuilt-commit"* ]]
  run splice status --rebuilt-commit HEAD
  [ "$status" -ne 0 ]
  [[ "$output" == *"unexpected argument '--rebuilt-commit'"* ]]
}

@test "push: refuses in a shallow clone that cuts off the last sync, instead of squashing the unpushed commits" {
  scenario_push_ahead "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "second local change"
  git clone -q --depth 1 "file://$monorepo" "$BATS_TEST_TMPDIR/shallow"
  cd "$BATS_TEST_TMPDIR/shallow"
  splice fetch vendor/a >/dev/null
  local before
  before="$(git -C "$upstream" rev-parse main)"
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   vendor/a: this shallow clone may cut off where its rebuild starts, at $(git rev-parse --short=7 HEAD)" ]
  [ "${lines[1]}" = "     fetch the whole history:" ]
  [ "${lines[2]}" = "     git fetch --unshallow" ]
  [ "${lines[3]}" = "!!   Failed: vendor/a" ]
  [ "${#lines[@]}" -eq 4 ]
  run splice push --force vendor/a
  [ "$status" -eq 1 ]
  [ "${#lines[@]}" -eq 4 ]
  [ "$(git -C "$upstream" rev-parse main)" = "$before" ]
}

@test "push --rebuilt-commit: in a shallow clone that cuts off the last sync, refuses before pushing" {
  scenario_push_ahead "$monorepo" "$upstream"
  git clone -q --depth 1 "file://$monorepo" "$BATS_TEST_TMPDIR/shallow"
  cd "$BATS_TEST_TMPDIR/shallow"
  splice fetch vendor/a >/dev/null
  local before given
  before="$(git -C "$upstream" rev-parse main)"
  content_tree HEAD vendor/a
  given="$(git -c user.name=Test -c user.email=test@example.com commit-tree --no-gpg-sign "$CONTENT_TREE" -p "$before" -m "reworded")"
  run splice push --rebuilt-commit "$given" vendor/a
  [ "$status" -eq 1 ]
  [ "$output" = "!!   vendor/a: this shallow clone may cut off where its rebuild starts, at $(git rev-parse --short=7 HEAD)
     fetch the whole history:
     git fetch --unshallow" ]
  [ "$(git -C "$upstream" rev-parse main)" = "$before" ]
}

@test "push: the splice ref's reflog names the monorepo commit each push came from" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  splice push vendor/a >/dev/null
  local key
  key="$(splice key vendor/a)"
  [ "$(git reflog show -1 --format=%gs "refs/splices/$key/heads/main")" = "git splice push from $(git rev-parse HEAD)" ]
}

@test "push --force-if-includes: replaces commits this clone pushed, after a rebase rewrote them" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  splice push vendor/a >/dev/null
  git commit -q --amend -m "local change, reworded"
  echo "second" >>vendor/a/file.txt
  git commit -q -am "second change"
  run splice push vendor/a
  [ "$status" -eq 1 ]
  local rebuilt
  rebuilt="$(splice rebuild vendor/a)"
  run splice push --force-if-includes vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: pushed ${rebuilt:0:7} to main" ]
  [ "$(git -C "$upstream" log --format=%s main)" = "second change
local change, reworded
seed" ]
}

@test "push --force-if-includes: refuses an upstream tip that was fetched but never pushed from here" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  cd "$monorepo"
  local tip
  tip="$(git -C "$upstream" rev-parse main)"
  run splice push --force-if-includes vendor/a
  [ "$status" -eq 1 ]
  [ "$output" = "!!   vendor/a: upstream's ${tip:0:7} wasn't pushed from here
     pull it first, or discard it with --force
!!   Failed: vendor/a" ]
  [ "$(git -C "$upstream" rev-parse main)" = "$tip" ]
}

@test "push --force-if-includes: refuses when the upstream branch moved since the last fetch" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  splice push vendor/a >/dev/null
  git commit -q --amend -m "local change, reworded"
  echo "second" >>vendor/a/file.txt
  git commit -q -am "second change"
  seed_bare_repo "$upstream" "someone else's change"
  local theirs
  theirs="$(git -C "$upstream" rev-parse main)"
  run splice push --force-if-includes vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"(stale info)"* ]]
  [[ "$output" == *"vendor/a: push failed"* ]]
  [ "$(git -C "$upstream" rev-parse main)" = "$theirs" ]
}

@test "push --force-if-includes: a push the upstream refuses for another reason fails with Git's reason" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  splice push vendor/a >/dev/null
  git commit -q --amend -m "local change, reworded"
  echo "second" >>vendor/a/file.txt
  git commit -q -am "second change"
  printf '#!/usr/bin/env bash\necho "no pushes today" >&2\nexit 1\n' >"$upstream/hooks/pre-receive"
  chmod +x "$upstream/hooks/pre-receive"
  local tip
  tip="$(git -C "$upstream" rev-parse main)"
  run splice push --force-if-includes vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"no pushes today"* ]]
  [[ "$output" == *"[remote rejected]"*"(pre-receive hook declined)"* ]]
  [[ "$output" == *"vendor/a: push failed"* ]]
  [[ "$output" != *"(stale info)"* ]]
  [ "$(git -C "$upstream" rev-parse main)" = "$tip" ]
}

@test "push --force-if-includes: refuses unrelated history, which only --force overwrites" {
  scenario_diverged_unrelated_history "$monorepo" "$upstream"
  cd "$monorepo"
  local tip
  tip="$(git -C "$upstream" rev-parse main)"
  run splice push --force-if-includes vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"pick a side"* ]]
  [ "$(git -C "$upstream" rev-parse main)" = "$tip" ]
}

@test "push --force-if-includes: pushes like a plain push when nothing is overwritten" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push --force-if-includes vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" rev-parse main)" = "$(splice rebuild vendor/a)" ]
}

@test "push: --force and --force-if-includes exclude each other" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  run splice push --force --force-if-includes vendor/a
  [ "$status" -ne 0 ]
  [[ "$output" == *"--force and --force-if-includes exclude each other"* ]]
}

@test "push --force-if-includes: refuses a tip pushed from another monorepo branch whose work this branch lacks" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  git switch -q -c feat-1
  echo "feat-1" >>vendor/a/file.txt
  git commit -q -am "feat-1 change"
  splice push --branch main vendor/a >/dev/null
  local tip
  tip="$(git -C "$upstream" rev-parse main)"
  git switch -q main
  echo "main" >vendor/a/other.txt
  git add vendor/a/other.txt
  git commit -q -m "main change"
  run splice push --force-if-includes vendor/a
  [ "$status" -eq 1 ]
  [ "$output" = "!!   vendor/a: upstream's ${tip:0:7} was pushed from work this branch lacks
     merge that branch first, or discard it with --force
!!   Failed: vendor/a" ]
  [ "$(git -C "$upstream" rev-parse main)" = "$tip" ]
}

@test "push --force-if-includes: replaces a tip pushed from work this branch merged and then dropped, as Git asks the branch's whole reflog" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  git switch -q -c feat-1
  echo "feat-1" >>vendor/a/file.txt
  git commit -q -am "feat-1 change"
  splice push --branch main vendor/a >/dev/null
  git switch -q main
  git merge -q --no-ff --no-edit feat-1
  git reset -q --hard HEAD~1
  echo "main" >vendor/a/other.txt
  git add vendor/a/other.txt
  git commit -q -m "main change"
  local rebuilt
  rebuilt="$(splice rebuild vendor/a)"
  run splice push --force-if-includes vendor/a
  [ "$status" -eq 0 ]
  [ "$output" = "ok   vendor/a: pushed ${rebuilt:0:7} to main" ]
  [ "$(git -C "$upstream" rev-parse main)" = "$rebuilt" ]
}

@test "push --force-if-includes: replaces a tip pushed from the branch this one started from" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  git switch -q -c feat-1
  splice push --branch main vendor/a >/dev/null
  git switch -q -c feat-2
  git commit -q --amend -m "local change, reworded"
  echo "second" >>vendor/a/file.txt
  git commit -q -am "second change"
  run splice push --branch main --force-if-includes vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log --format=%s main)" = "second change
local change, reworded
seed" ]
}

@test "push --force-if-includes: pushes like a plain push when the splice was never fetched" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  git for-each-ref --format='delete %(refname)' refs/splices/ | git update-ref --stdin
  run splice push --force-if-includes vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "local change" ]
}

@test "push --force-if-includes: refuses a tip pushed with --rebuilt-commit, whose reflog entry names no monorepo commit, and says --force overwrites it" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  local edited
  edited="$(reworded_rebuild "fix the parser")"
  splice push --rebuilt-commit "$edited" vendor/a >/dev/null
  echo "second" >>vendor/a/file.txt
  git commit -q -am "second change"
  run splice push --force-if-includes vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"vendor/a: upstream's ${edited:0:7} was pushed with --rebuilt-commit, which names no monorepo commit to check
     discard it with --force"* ]]
  [ "$(git -C "$upstream" rev-parse main)" = "$edited" ]
}

@test "push --force-if-includes: refuses to publish when a fetch in --exec moved the splice ref" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  splice push vendor/a >/dev/null
  git commit -q --amend -m "local change, reworded"
  echo "second" >>vendor/a/file.txt
  git commit -q -am "second change"
  seed_bare_repo "$upstream" "someone else's change"
  local theirs
  theirs="$(git -C "$upstream" rev-parse main)"
  run splice push --force-if-includes --exec "'$ENTRYPOINT' fetch vendor/a >/dev/null" vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"repository state changed at a push checkpoint
     start a new push"* ]]
  [ "$(git -C "$upstream" rev-parse main)" = "$theirs" ]
}

@test "push --rebuilt-commit: the splice ref's reflog names no monorepo commit, as the given commit wasn't rebuilt from one" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  local edited key
  edited="$(reworded_rebuild "fix the parser")"
  splice push --rebuilt-commit "$edited" vendor/a >/dev/null
  key="$(splice key vendor/a)"
  [ "$(git reflog show -1 --format=%gs "refs/splices/$key/heads/main")" = "git splice push" ]
}

@test "push: a fetch's entry in the splice ref's reflog doesn't read as a push" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  splice push vendor/a >/dev/null
  seed_bare_repo "$upstream" "upstream change"
  splice fetch vendor/a >/dev/null
  local key
  key="$(splice key vendor/a)"
  [ "$(git rev-parse "refs/splices/$key/heads/main")" = "$(git -C "$upstream" rev-parse main)" ]
  [[ "$(git reflog show -1 --format=%gs "refs/splices/$key/heads/main")" != "git splice push"* ]]
}
