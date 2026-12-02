setup() {
  load 'helpers/fixtures'
  hermetic_git_config
  load '../09-scenarios/05-nested-splices/01-nested-splices/setup'
  load '../09-scenarios/05-nested-splices/01-nested-splices/02-three-levels/setup'
  monorepo="$BATS_TEST_TMPDIR/monorepo"
  upstream="$BATS_TEST_TMPDIR/upstream.git"
  upstream_b="$BATS_TEST_TMPDIR/upstream-b.git"
}

track_parent() {
  git switch -q -c feature
  splice fetch --branch "${1:-main}" --track vendor/a
}

@test "nested tracking: a parent tracking its default selects the child's recorded default" {
  scenario_nested_splices "$monorepo" "$upstream"
  cd "$monorepo"
  git config --file vendor/a/b/.splice upstream.origin.default-branch child-main
  git add vendor/a/b/.splice
  git commit -qm 'record child default'
  git -C "$upstream_b" branch child-main main
  fetch_splice "$monorepo" "$upstream_b"
  track_parent
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"up to date"*"vendor/a/b -> child-main"*"branch inherited from vendor/a"* ]]
  seed_bare_repo "$upstream_b" 'child update' child-main
  run splice pull vendor/a/b
  [ "$status" -eq 0 ]
  [ "$(tail -1 vendor/a/b/file.txt)" = 'child update' ]
  [ "$(splice_config vendor/a/b commit)" = "$(git -C "$upstream_b" rev-parse child-main)" ]
}

@test "nested tracking: a renamed parent feature selects the same feature in its child" {
  scenario_nested_splices "$monorepo" "$upstream"
  seed_bare_repo "$upstream" 'parent feature' development
  seed_bare_repo "$upstream_b" 'child feature' development
  cd "$monorepo"
  track_parent development
  run splice pull vendor/a/b
  [ "$status" -eq 0 ]
  [ "$(tail -1 vendor/a/b/file.txt)" = 'child feature' ]
  commit_local "$monorepo" vendor/a/b 'publish child'
  run splice push vendor/a/b
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream_b" log -1 --format=%s development)" = 'publish child' ]
  ! git -C "$upstream_b" rev-parse --verify --quiet feature
}

@test "nested tracking: child tracking on the root branch overrides inheritance and no-track restores it" {
  scenario_nested_splices "$monorepo" "$upstream"
  seed_bare_repo "$upstream_b" 'child review' review
  cd "$monorepo"
  track_parent
  splice fetch --branch review --track vendor/a/b
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a/b -> review"*"tracked on feature, local"* ]]
  splice fetch --no-track vendor/a/b
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"up to date"*"vendor/a/b -> main"* ]]
}

@test "nested tracking: defaults propagate through three levels and a middle override redirects descendants" {
  scenario_three_levels "$monorepo" "$upstream"
  local upstream_c="$BATS_TEST_TMPDIR/upstream-c.git"
  seed_bare_repo "$upstream_b" 'middle feature' development
  seed_bare_repo "$upstream_c" 'deep feature' development
  cd "$monorepo"
  track_parent
  run splice status vendor/a/b/c
  [ "$status" -eq 0 ]
  [[ "$output" == *"up to date"*"vendor/a/b/c -> main"* ]]
  splice fetch --branch development --track vendor/a/b
  run splice pull vendor/a/b/c
  [ "$status" -eq 0 ]
  [ "$(tail -1 vendor/a/b/c/file.txt)" = 'deep feature' ]
}

@test "nested tracking: a missing inherited feature does not fall back to the default branch" {
  scenario_nested_splices "$monorepo" "$upstream"
  git -C "$upstream" branch development main
  cd "$monorepo"
  track_parent development
  local before
  before="$(git rev-parse HEAD)"
  seed_bare_repo "$upstream_b" 'default must stay out'
  run splice pull vendor/a/b
  [ "$(git rev-parse HEAD)" = "$before" ]
  [ "$(tail -1 vendor/a/b/file.txt)" = 'b seed' ]
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"unchanged, behind 1 on main"*"vendor/a/b -> development"* ]]
}

@test "nested tracking: clone inside a tracked parent starts from the child's default" {
  scenario_nested_splices "$monorepo" "$upstream"
  local other="$BATS_TEST_TMPDIR/other.git"
  make_bare_repo "$other" trunk
  seed_bare_repo "$other" 'other default' trunk
  seed_bare_repo "$other" 'root feature' feature
  cd "$monorepo"
  track_parent
  run splice clone "$other" vendor/a/other
  [ "$status" -eq 0 ]
  [ "$(tail -1 vendor/a/other/file.txt)" = 'other default' ]
  [ "$(splice_config vendor/a/other commit)" = "$(git -C "$other" rev-parse trunk)" ]
}

@test "nested tracking: a pinned parent permits a child's explicit default and refuses an inherited one" {
  scenario_nested_splices "$monorepo" "$upstream"
  cd "$monorepo"
  git config --file vendor/a/.splice upstream.origin.default-pin "$(git -C "$upstream" rev-parse main)"
  git add vendor/a/.splice
  git commit -qm 'pin parent'
  run splice status vendor/a/b
  [ "$status" -ne 0 ]
  [[ "$output" == *"pins"*"record one for vendor/a/b"* ]]
  git config --file vendor/a/b/.splice upstream.origin.default-branch main
  git add vendor/a/b/.splice
  git commit -qm 'record child default'
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"up to date"*"vendor/a/b"* ]]
  seed_bare_repo "$upstream_b" "child review" review
  splice fetch --branch review --track vendor/a/b
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a/b -> review"*"tracked on main, local"* ]]
}

@test "nested tracking: the child's default upstream selects its own default branch" {
  scenario_nested_splices "$monorepo" "$upstream"
  local fork="$BATS_TEST_TMPDIR/fork.git"
  make_bare_repo "$fork" fork-main
  seed_bare_repo "$fork" 'fork default' fork-main
  cd "$monorepo"
  git config --file vendor/a/b/.splice upstream.fork.url "$fork"
  git config --file vendor/a/b/.splice upstream.fork.default-branch fork-main
  git config --file vendor/a/b/.splice splice.default-upstream fork
  git add vendor/a/b/.splice
  git commit -qm 'select fork'
  track_parent
  splice fetch vendor/a/b
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a/b -> fork/fork-main"*"branch inherited from vendor/a"* ]]
}

@test "nested tracking: a one-off child branch wins without changing its inherited target" {
  scenario_nested_splices "$monorepo" "$upstream"
  seed_bare_repo "$upstream_b" 'child review' review
  cd "$monorepo"
  track_parent
  run splice pull --branch review vendor/a/b
  [ "$status" -eq 0 ]
  [ "$(tail -1 vendor/a/b/file.txt)" = 'child review' ]
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a/b -> main"*"branch inherited from vendor/a"* ]]
  [[ "$output" != *"tracked on feature, local"* ]]
}

@test "nested tracking: a parent's inherited default selects a middle pin on a root feature" {
  scenario_three_levels "$monorepo" "$upstream"
  cd "$monorepo"
  local pin
  pin="$(git -C "$upstream_b" rev-parse main)"
  git config --file vendor/a/b/.splice upstream.origin.default-pin "$pin"
  git config --file vendor/a/b/c/.splice upstream.origin.default-branch main
  git add vendor/a/b/.splice vendor/a/b/c/.splice
  git commit -qm 'pin middle and record child default'
  track_parent
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a/b -> ${pin:0:7}"* ]]
  run splice status vendor/a/b/c
  [ "$status" -eq 0 ]
  [[ "$output" == *"up to date"*"vendor/a/b/c -> main"* ]]
}

@test "nested tracking: a middle feature propagates below a pinned ancestor without an inherited default" {
  scenario_three_levels "$monorepo" "$upstream"
  local upstream_c="$BATS_TEST_TMPDIR/upstream-c.git"
  seed_bare_repo "$upstream_b" 'middle feature' development
  seed_bare_repo "$upstream_c" 'deep feature' development
  cd "$monorepo"
  git config --file vendor/a/.splice upstream.origin.default-pin "$(git -C "$upstream" rev-parse main)"
  git config --file vendor/a/b/c/.splice upstream.origin.default-branch main
  git add vendor/a/.splice vendor/a/b/c/.splice
  git commit -qm 'pin ancestor and record deepest default'
  splice fetch --branch development --track vendor/a/b
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a/b -> development"* ]]
  run splice pull vendor/a/b/c
  [ "$status" -eq 0 ]
  [ "$(tail -1 vendor/a/b/c/file.txt)" = 'deep feature' ]
  [ "$(splice_config vendor/a/b/c commit)" = "$(git -C "$upstream_c" rev-parse development)" ]
  run splice status vendor/a/b/c
  [ "$status" -eq 0 ]
  [[ "$output" == *"up to date"*"vendor/a/b/c -> development"*"branch inherited from vendor/a/b"* ]]
}
