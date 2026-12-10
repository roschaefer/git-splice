setup() {
  load 'helpers/fixtures'
  hermetic_git_config
  load '../09-scenarios/02-starting-a-splice/04-init-new-upstream/setup'
  load '../09-scenarios/02-starting-a-splice/05-init-then-cloned/setup'
  load '../09-scenarios/01-everyday-sync/02-up-to-date/setup'
  monorepo="$BATS_TEST_TMPDIR/monorepo"
  upstream="$BATS_TEST_TMPDIR/upstream.git"
}

@test "init: commits only the .splice file" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  echo "staged, not committed" >other.txt
  git add other.txt
  run splice init lib/a "$upstream"
  [ "$status" -eq 0 ]
  [ "$(git show --name-only --format= HEAD)" = "lib/a/.splice" ]
  [ "$(git status --porcelain)" = "A  other.txt" ]
  [ "$(git config --file lib/a/.splice upstream.origin.url)" = "$upstream" ]
  [ -z "$(splice_config lib/a commit)" ]
}

@test "init -m: the commit gets the message, and the first push sends it" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  run splice init -m "a: publish lib/a" lib/a "$upstream"
  [ "$status" -eq 0 ]
  [ "$(git log -1 --format=%s)" = "a: publish lib/a" ]
  splice push lib/a
  [ "$(git -C "$upstream" log --format=%s main)" = "a: publish lib/a" ]
}

@test "init: gives the splice an id" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream"
  [[ "$(splice_config lib/a id)" =~ ^[0-9a-f]{16}$ ]]
}

@test "init: the first push sends the folder as it was at init, as one commit" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream"
  run splice push lib/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log --format=%s main)" = "splice: init lib/a" ]
  [ "$(splice_state lib/a)" = up-to-date ]
}

@test "init: on a feature branch, the first push creates that branch, though the folder is the same as on main" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  git checkout -q -b feature
  splice init lib/a "$upstream" >/dev/null
  run splice push lib/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log --format=%s feature)" = "splice: init lib/a" ]
}

@test "init: after the first push from main, an unchanged feature branch creates no branch upstream, though .splice records no synced commit" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null
  splice push lib/a >/dev/null
  git checkout -q -b feature
  [ -z "$(splice_config lib/a commit)" ]
  run splice push lib/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"nothing to push"* ]]
  ! git -C "$upstream" rev-parse --verify --quiet feature
}

@test "pull: initialized empty upstream is a successful no-op after its fetch" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null
  local before
  before="$(git rev-parse HEAD)"
  run splice pull lib/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"lib/a fetched"* ]]
  [[ "$output" == *"nothing to pull"* ]]
  [[ "$output" != *"run 'git splice fetch"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
  [ -z "$(git -C "$upstream" for-each-ref)" ]
}

@test "pull --all: empty upstream does not block another splice's update" {
  scenario_up_to_date "$monorepo" "$upstream"
  make_bare_repo "$upstream-empty"
  commit_local "$monorepo" lib/empty "local content"
  cd "$monorepo"
  splice init lib/empty "$upstream-empty" >/dev/null
  seed_bare_repo "$upstream" "new upstream content"
  run splice pull --all
  [ "$status" -eq 0 ]
  [[ "$output" == *"lib/empty: upstream has no 'main' branch
     nothing to pull"* ]]
  [[ "$(cat vendor/a/file.txt)" == *"new upstream content"* ]]
}

@test "pull: empty upstream still refuses an explicitly requested missing branch" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null
  run splice pull --branch feature lib/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"upstream has no 'feature' branch, which --branch names"* ]]
}

@test "pull: failed fetch of an empty upstream remains an error" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null
  run env GIT_ALLOW_PROTOCOL=none "$ENTRYPOINT" pull lib/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"fetch failed"* ]]
  [[ "$output" != *"nothing to pull"* ]]
}

@test "pull: deleting the last upstream branch leaves a successful no-op" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  git -C "$upstream" update-ref -d refs/heads/main
  run splice pull vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"nothing to pull"* ]]
}

@test "init: leaves key allocation until the first publication" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null
  ! git config --local --get-regexp '^splice\..*\.url$'
}

@test "init: needs no key allocation lock" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  mkdir .git/splice-keys.lock
  run splice init lib/a "$upstream"
  [ "$status" -eq 0 ]
  [ -e lib/a/.splice ]
  ! git config --local --get-regexp '^splice\..*\.url$'
}

@test "init: leaves no key behind when a hook rejects its commit" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  local before
  before="$(git rev-parse HEAD)"
  printf '#!/usr/bin/env bash\nexit 1\n' >.git/hooks/pre-commit
  chmod +x .git/hooks/pre-commit
  run splice init lib/a "$upstream"
  [ "$status" -eq 1 ]
  [[ "$output" == *"lib/a: init failed"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
  [ -z "$(git config --local --get-regexp '^splice\..*\.url$')" ]
}

@test "init: keeps the key recorded before when a hook rejects its commit" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  git config --local splice.mine.url "$upstream"
  printf '#!/usr/bin/env bash\nexit 1\n' >.git/hooks/pre-commit
  chmod +x .git/hooks/pre-commit
  run splice init lib/a "$upstream"
  [ "$status" -eq 1 ]
  [ "$(git config --local splice.mine.url)" = "$upstream" ]
}

@test "init: fresh clone rebuilds and pushes without fetching first" {
  scenario_init_then_cloned "$monorepo" "$upstream"
  cd "$monorepo"
  local tip
  tip="$(git -C "$upstream" rev-parse main)"
  run splice push lib/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"attempting push"* ]]
  [[ "$output" != *"creates it"* ]]
  [ "$(git -C "$upstream" rev-parse main)" = "$tip" ]
  run splice push lib/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"nothing to push"* ]]
}

@test "init: refuses an upstream that has commits" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "seed"
  cd "$monorepo"
  run splice init lib/a "$upstream"
  [ "$status" -eq 1 ]
  [ "$output" = "!!   $upstream has commits already
     to combine them with lib/a, use:
     git splice clone --merge $upstream lib/a" ]
}

@test "init: puts -- before a folder that starts with a dash in its hints, and the commands they name run" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  git mv lib/a -- -a
  git commit -qm "move lib/a"
  run splice init -- -a "$upstream"
  [ "$status" -eq 0 ]
  [[ "$output" == *"-a: initialized
     to publish it:
     git splice push -- -a"* ]]
  run splice push -- -a
  [ "$status" -eq 0 ]
}

@test "init: puts -- before the upstream and a folder that starts with a dash in the clone --merge hint" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "seed"
  cd "$monorepo"
  git mv lib/a -- -a
  git commit -qm "move lib/a"
  run splice init -- -a "$upstream"
  [ "$status" -eq 1 ]
  [ "$output" = "!!   $upstream has commits already
     to combine them with -a, use:
     git splice clone --merge -- $upstream -a" ]
}

@test "init: refuses an upstream whose commits are only reachable through a tag" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "release"
  git -C "$upstream" tag v1 main
  git -C "$upstream" update-ref -d refs/heads/main
  [ -z "$(git ls-remote --heads "$upstream")" ]
  cd "$monorepo"
  before="$(git rev-parse HEAD)"
  run splice init lib/a "$upstream"
  [ "$status" -eq 1 ]
  [[ "$output" == *"$upstream has no branches, but refs/tags/v1
     'git splice init' needs an upstream without any refs"* ]]
  [ "$(git rev-parse HEAD)" = "$before" ]
}

@test "init: refuses a folder that isn't committed, and an existing splice" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  make_bare_repo "$BATS_TEST_TMPDIR/empty.git"
  run splice init nope "$BATS_TEST_TMPDIR/empty.git"
  [ "$output" = "!!   nope: no committed folder here
     to splice in an existing repository, use:
     git splice clone <url> nope" ]
  run splice init vendor/a "$BATS_TEST_TMPDIR/empty.git"
  [[ "$output" == *"vendor/a is a splice already"* ]]
}

@test "init: refuses an unreachable upstream" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  run splice init lib/a "$BATS_TEST_TMPDIR/nowhere.git"
  [ "$status" -eq 1 ]
  [[ "$output" == *"can't reach"* ]]
}

@test "init: records an empty upstream's default branch when it's named differently" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  rm -rf "$upstream"
  make_bare_repo "$upstream" master
  cd "$monorepo"
  splice init lib/a "$upstream"
  [ "$(upstream_config lib/a origin default-branch)" = master ]
  run splice push lib/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log -1 --format=%s master)" = "splice: init lib/a" ]
  ! git -C "$upstream" rev-parse --verify --quiet main
}

@test "init: without a temporary folder, says so once and writes nothing" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  rm -rf "$upstream"
  make_bare_repo "$upstream" master
  cd "$monorepo"
  head="$(git rev-parse HEAD)"
  TMPDIR="$BATS_TEST_TMPDIR/missing" run splice init lib/a "$upstream"
  [ "$status" -eq 1 ]
  [ "${#lines[@]}" -eq 1 ]
  [[ "$output" == "!!   can't create a temporary folder: "* ]]
  [ -z "$(git config --get-regexp '^splice\..*\.url$')" ]
  [ "$(git rev-parse HEAD)" = "$head" ]
  [ ! -e lib/a/.splice ]
}

@test "init: refuses a detached HEAD and a conflict in progress" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  git checkout -q --detach
  run splice init lib/a "$upstream"
  [ "$status" -eq 1 ]
  [[ "$output" == *"detached HEAD"* ]]
  git checkout -q main
  git update-ref CHERRY_PICK_HEAD HEAD
  run splice init lib/a "$upstream"
  [ "$status" -eq 1 ]
  [[ "$output" == *"in progress"* ]]
  [ -z "$(git status --porcelain lib/a)" ]
}


@test "init: commits .splice even when an ignore rule matches it" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  echo ".*" >.git/info/exclude
  splice init lib/a "$upstream"
  [ "$(git config --file lib/a/.splice upstream.origin.url)" = "$upstream" ]
}

@test "init: refuses a .splice that is a dangling symlink, and writes nothing" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  ln -s "$BATS_TEST_TMPDIR/outside" lib/a/.splice
  run splice init lib/a "$upstream"
  [ "$status" -eq 1 ]
  [[ "$output" == *"lib/a/.splice exists, but isn't committed"* ]]
  [ ! -e "$BATS_TEST_TMPDIR/outside" ]
}

@test "init: on a path that had another upstream, the first push publishes everything" {
  scenario_up_to_date "$monorepo" "$upstream"
  local new="$BATS_TEST_TMPDIR/new.git"
  make_bare_repo "$new"
  cd "$monorepo"
  git rm -q vendor/a/.splice && git commit -q -m "unsplice vendor/a"
  splice init vendor/a "$new" >/dev/null
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a: pushed"* ]]
  [ "$(git -C "$new" show main:file.txt)" = "$(git show HEAD:vendor/a/file.txt)" ]
}

@test "init: drops refs fetched before from an upstream that is empty now" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "seed"
  cd "$monorepo"
  git fetch -q "$upstream" "+refs/heads/*:$(upstream_refs "$upstream")*"
  git -C "$upstream" update-ref -d refs/heads/main
  run splice init lib/a "$upstream"
  [ "$status" -eq 0 ]
  [ -z "$(git for-each-ref "$(upstream_refs "$upstream")")" ]
  [ "$(splice_state lib/a)" = no-local-branches ]
}

@test "init: stops, committing nothing, when it can't remove the refs fetched from the upstream before" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  git config --local splice.old.url "$upstream"
  git update-ref refs/splices/old/heads/gone HEAD
  local before
  before="$(git rev-parse HEAD)"
  stub_git 'if [[ "$1 $2" == "update-ref --stdin" ]]; then exit 1; fi'
  run splice init lib/a "$upstream"
  [ "$status" -ne 0 ]
  [ "$(git rev-parse HEAD)" = "$before" ]
  [ ! -e lib/a/.splice ]
}

@test "init: an upstream with a key but no fetched refs left is fine" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  git config --local splice.old.url "$upstream"
  run splice init lib/a "$upstream"
  [ "$status" -eq 0 ]
  [ -e lib/a/.splice ]
}

@test "init: the clone hint preserves a URL with repeated spaces as one argument" {
  upstream="$BATS_TEST_TMPDIR/up  stream.git"
  scenario_init_new_upstream "$monorepo" "$upstream"
  seed_bare_repo "$upstream" seed
  cd "$monorepo"
  run splice init lib/a "$upstream"
  [ "$status" -eq 1 ]
  [[ "$output" == *"'$upstream'"* ]]
  [[ "$output" == *"git splice clone --merge"* ]]
}
