setup() {
  load 'helpers/fixtures'
  hermetic_git_config
  load '../09-scenarios/01-everyday-sync/02-up-to-date/setup'
  load '../09-scenarios/01-everyday-sync/02-up-to-date/02-push-ahead/03-diverged-common-ancestor/setup'
  load '../09-scenarios/03-branches-and-teamwork/01-feature-branch-unchanged/01-feature-branch-changed/setup'
  load '../09-scenarios/03-branches-and-teamwork/01-feature-branch-unchanged/02-merge-in-monorepo/setup'
  load '../09-scenarios/01-everyday-sync/02-up-to-date/01-pull-ahead/setup'
  monorepo="$BATS_TEST_TMPDIR/monorepo"
  upstream="$BATS_TEST_TMPDIR/upstream.git"
}

@test "log: marks what push publishes and what pull brings in, with the author" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  cd "$monorepo"
  run splice log
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = "===  vendor/a (main)" ]
  [[ "$output" == *"< "*" local change  (Test <test@example.com>)"* ]]
  [[ "$output" == *"> "*" upstream change  (Test <test@example.com>)"* ]]
}

@test "log: marks the same change on both sides with =" {
  scenario_up_to_date "$monorepo" "$upstream"
  # The same new file, committed on both sides independently.
  commit_local "$monorepo" "vendor/a" "same change" same.txt
  seed_bare_repo "$upstream" "upstream change"
  seed_bare_repo "$upstream" "same change" main same.txt
  fetch_splice "$monorepo" "$upstream" vendor/a
  cd "$monorepo"
  run splice log
  [[ "$output" == *"= "*" same change"* ]]
  [[ "$output" == *"> "*" upstream change"* ]]
}

@test "log: a missing upstream branch compares with upstream's default branch, as a PR would" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  run splice log
  [ "${lines[0]}" = "===  vendor/a (upstream has no 'feature' branch)" ]
  [ "${lines[1]}" = "     compared with 'main'" ]
  [[ "${lines[2]}" == "< "*" local change  (Test <test@example.com>)" ]]
  [ "${#lines[@]}" -eq 3 ]
}

@test "log: a merge in the monorepo shows as one commit" {
  scenario_merge_in_monorepo "$monorepo" "$upstream"
  cd "$monorepo"
  run splice log
  [[ "$output" == *"Merge branch 'main' into feature"* ]]
  [[ "$output" != *"main work"* ]]
}

@test "log: prints nothing but the header when up to date" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  run splice log
  [ "$status" -eq 0 ]
  [ -z "$output" ]
}

@test "log --graph: both sides part at the commit they build on, with R and T labeled, the newer tip first" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  cd "$monorepo"
  run splice log --graph
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = "===  vendor/a (main)" ]
  local r_line="${lines[1]}" t_line="${lines[2]#| }"
  if [[ "${lines[1]}" == ">"* ]]; then
    r_line="${lines[2]#| }" t_line="${lines[1]}"
  fi
  [[ "${lines[2]}" == "| "* ]]
  [[ "$r_line" == "< "*" (R) local change  (Test <test@example.com>)" ]]
  [[ "$t_line" == "> "*" (T) upstream change  (Test <test@example.com>)" ]]
  [[ "${lines[3]}" == "|/"* ]]
  [[ "${lines[4]}" == "o "* ]]
  [[ "${lines[4]}" != *"(R)"* && "${lines[4]}" != *"(T)"* ]]
  [ "${#lines[@]}" -eq 5 ]
}

@test "log --graph: when only upstream moved, R is the commit T builds on" {
  scenario_pull_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  run splice log --graph
  [ "$status" -eq 0 ]
  [[ "${lines[1]}" == "> "*" (T) "* ]]
  [[ "${lines[-1]}" == "o "*" (R) "* ]]
}

@test "log --graph: a missing upstream branch draws what push would create on upstream's default branch" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  run splice log --graph
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = "===  vendor/a (upstream has no 'feature' branch)" ]
  [ "${lines[1]}" = "     compared with 'main'" ]
  [[ "${lines[2]}" == "< "*" (R) local change  (Test <test@example.com>)" ]]
  [[ "${lines[3]}" == "o "*" (T) seed  "* ]]
  [ "${#lines[@]}" -eq 4 ]
}

@test "log: labels R and T only with --graph" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  cd "$monorepo"
  run splice log
  [[ "$output" != *"(R)"* && "$output" != *"(T)"* ]]
}

@test "log: in a shallow clone that cuts off the last sync, refuses without calling the history unrelated" {
  scenario_push_ahead "$monorepo" "$upstream"
  git clone -q --depth 1 "file://$monorepo" "$BATS_TEST_TMPDIR/shallow"
  cd "$BATS_TEST_TMPDIR/shallow"
  splice fetch vendor/a >/dev/null
  run splice log vendor/a
  [ "$status" -eq 1 ]
  [ "${lines[0]}" = "!!   vendor/a: this shallow clone may cut off where its rebuild starts, at $(git rev-parse --short=7 HEAD)" ]
  [ "${lines[1]}" = "     fetch the whole history:" ]
  [ "${lines[2]}" = "     git fetch --unshallow" ]
  [ "${lines[3]}" = "!!   Failed: vendor/a" ]
  [ "${#lines[@]}" -eq 4 ]
}

@test "log --graph: stops at a pager that was quit, without going on to the next splice" {
  script --version 2>/dev/null | grep -q util-linux || skip "no util-linux script to run log in a terminal"
  load '../09-scenarios/02-starting-a-splice/04-init-new-upstream/setup'
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null
  mkdir zz
  git config --file zz/.splice splice.id 0123456789abcdef
  git config --file zz/.splice splice.commit 1111111111111111111111111111111111111111
  git config --file zz/.splice upstream.origin.url "$BATS_TEST_TMPDIR/never-fetched.git"
  git add zz
  git commit -q -m "a splice never fetched"
  # Quits after the header. git log waits for that, so the graph's one line
  # always finds the pager gone.
  git config pager.splice 'head -n 1'
  stub_git 'if [[ "$1" == log && "$*" == *--graph* ]]; then sleep 1; fi'
  TERM=xterm run script -qec "'$ENTRYPOINT' log --graph" /dev/null
  [ "$status" -eq 0 ]
  [[ "$output" != *"not fetched"* ]]
}
