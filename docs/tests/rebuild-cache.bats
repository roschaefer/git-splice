# Where the rebuilds of earlier runs ended, in .git/splice-rebuilds:
# they save time and change no answer.

setup() {
  load 'helpers/fixtures'
  hermetic_git_config
  load '../09-scenarios/01-everyday-sync/02-up-to-date/setup'
  load '../09-scenarios/05-nested-splices/01-nested-splices/setup'
  monorepo="$BATS_TEST_TMPDIR/monorepo"
  upstream="$BATS_TEST_TMPDIR/upstream.git"
}

# A splice with three unpushed commits.
three_unpushed() {
  scenario_up_to_date "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "one"
  commit_local "$monorepo" . "outside" outside.txt
  commit_local "$monorepo" vendor/a "two"
  commit_local "$monorepo" vendor/a "three" other.txt
  cd "$monorepo"
}

# Runs git-splice with arguments $@, and prints how many commits it wrote
# with git commit-tree.
commits_written() {
  local trace="$BATS_TEST_TMPDIR/trace"
  rm -f "$trace"
  GIT_TRACE="$trace" splice "$@" >/dev/null 2>&1
  grep -c 'built-in: git commit-tree' "$trace" || true
}

@test "rebuild cache: a second run writes no commit and gives the same rebuild and status" {
  three_unpushed
  local first status
  first="$(splice rebuild vendor/a)"
  status="$(splice status)"
  [ -s .git/splice-rebuilds ]
  [ "$(commits_written rebuild vendor/a)" -eq 0 ]
  [ "$(splice rebuild vendor/a)" = "$first" ]
  [ "$(splice status)" = "$status" ]
  rm .git/splice-rebuilds
  [ "$(splice rebuild vendor/a)" = "$first" ]
}

@test "rebuild cache: a new commit is the only one rebuilt" {
  three_unpushed
  splice rebuild vendor/a >/dev/null
  commit_local "$monorepo" vendor/a "four"
  [ "$(commits_written rebuild vendor/a)" -eq 1 ]
  local cached
  cached="$(splice rebuild vendor/a)"
  rm .git/splice-rebuilds
  [ "$(splice rebuild vendor/a)" = "$cached" ]
}

@test "rebuild cache: a remembered commit that gc pruned is rebuilt, without an error" {
  three_unpushed
  local rebuilt object
  rebuilt="$(splice rebuild vendor/a)"
  object=".git/objects/${rebuilt:0:2}/${rebuilt:2}"
  [ -f "$object" ]
  rm "$object"
  [ "$(splice rebuild vendor/a 2>"$BATS_TEST_TMPDIR/stderr")" = "$rebuilt" ]
  [ ! -s "$BATS_TEST_TMPDIR/stderr" ]
  [ -f "$object" ]
}

@test "rebuild cache: a file that isn't one is ignored and started over" {
  three_unpushed
  local rebuilt
  rebuilt="$(splice rebuild vendor/a)"
  printf 'something else\n' >.git/splice-rebuilds
  [ "$(splice rebuild vendor/a)" = "$rebuilt" ]
  grep -q '^{"version":4,' .git/splice-rebuilds
  [ "$(commits_written rebuild vendor/a)" -eq 0 ]
}

@test "rebuild cache: worktrees share it" {
  three_unpushed
  splice rebuild vendor/a >/dev/null
  git worktree add -q ../worktree
  cd ../worktree
  [ "$(commits_written rebuild vendor/a)" -eq 0 ]
}

@test "rebuild cache: a splice with a splice inside isn't remembered" {
  scenario_nested_splices "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "a change"
  commit_local "$monorepo" vendor/a/b "b change"
  cd "$monorepo"
  local rebuilt
  rebuilt="$(splice rebuild vendor/a)"
  [ "$(commits_written rebuild vendor/a)" -gt 0 ]
  [ "$(splice rebuild vendor/a)" = "$rebuilt" ]
  [ "$(grep -o '"path":"vendor/a"' .git/splice-rebuilds | wc -l)" -eq 0 ]
}

# Prints the id of a commit like HEAD, with vendor/a/other.txt changed.
head_with_other_contents() {
  local index="$BATS_TEST_TMPDIR/index" blob
  blob="$(printf 'replaced\n' | git hash-object -w --stdin)"
  GIT_INDEX_FILE="$index" git read-tree HEAD
  GIT_INDEX_FILE="$index" git update-index --cacheinfo "100644,$blob,vendor/a/other.txt"
  git commit-tree "$(GIT_INDEX_FILE="$index" git write-tree)" -p HEAD^1 -m three
}

@test "rebuild cache: with replace refs, Git reads other commits under the same ids, so nothing is remembered" {
  three_unpushed
  local before replaced
  before="$(splice rebuild vendor/a)"
  git replace HEAD "$(head_with_other_contents)"
  replaced="$(splice rebuild vendor/a)"
  [ "$replaced" != "$before" ]
  [ "$(git show "$replaced:other.txt")" = replaced ]
  [ "$(commits_written rebuild vendor/a)" -gt 0 ]
}

@test "rebuild cache: with grafts, Git reads other parents under the same ids, so nothing is remembered" {
  three_unpushed
  local before grafted
  before="$(splice rebuild vendor/a)"
  git config advice.graftFileDeprecated false
  echo "$(git rev-parse HEAD) $(git rev-parse HEAD~3)" >.git/info/grafts
  grafted="$(splice rebuild vendor/a)"
  [ "$grafted" != "$before" ]
  [ "$(commits_written rebuild vendor/a)" -gt 0 ]
}

@test "rebuild cache: replace refs under GIT_REPLACE_REF_BASE count too" {
  three_unpushed
  local before replaced
  before="$(splice rebuild vendor/a)"
  export GIT_REPLACE_REF_BASE=refs/elsewhere/
  git replace HEAD "$(head_with_other_contents)"
  replaced="$(splice rebuild vendor/a)"
  [ "$replaced" != "$before" ]
  [ "$(git show "$replaced:other.txt")" = replaced ]
}

@test "rebuild cache: grafts in GIT_GRAFT_FILE count too" {
  three_unpushed
  local before grafted
  before="$(splice rebuild vendor/a)"
  git config advice.graftFileDeprecated false
  export GIT_GRAFT_FILE="$BATS_TEST_TMPDIR/grafts"
  echo "$(git rev-parse HEAD) $(git rev-parse HEAD~3)" >"$GIT_GRAFT_FILE"
  grafted="$(splice rebuild vendor/a)"
  [ "$grafted" != "$before" ]
}

@test "rebuild cache: the walks of a splice inside, one per commit of the splice around it, aren't remembered" {
  scenario_nested_splices "$monorepo" "$upstream"
  local n
  for n in 1 2 3 4; do
    commit_local "$monorepo" vendor/a/b "b change $n" "b$n.txt"
  done
  cd "$monorepo"
  splice rebuild vendor/a >/dev/null
  [ "$(grep -o '"path":"vendor/a/b"' .git/splice-rebuilds | wc -l)" -le 1 ]
}

@test "rebuild cache: in a shallow clone, which hides parents until a deeper fetch, nothing is remembered" {
  three_unpushed
  local rebuilt
  rebuilt="$(splice rebuild vendor/a)"
  git clone -q --depth 6 "file://$monorepo" "$BATS_TEST_TMPDIR/shallow"
  cd "$BATS_TEST_TMPDIR/shallow"
  [ "$(git rev-parse --is-shallow-repository)" = true ]
  git fetch -q "$monorepo" 'refs/splices/*:refs/splices/*'
  [ "$(splice rebuild vendor/a)" = "$rebuilt" ]
  [ ! -e .git/splice-rebuilds ]
}

# Runs git-splice with arguments $@ and GIT_SPLICE_TRACE=1, and prints the
# trace's lines.
traced() {
  GIT_SPLICE_TRACE=1 splice "$@" 2>&1 >/dev/null | sed -n 's/^splice: //p'
}

@test "rebuild cache: GIT_SPLICE_TRACE shows a second status going on from the first one's last step" {
  three_unpushed
  local first second
  first="$(traced status)"
  second="$(traced status)"
  [ "$(grep -c '^step vendor/a at .*: computed$' <<<"$first")" -eq 3 ]
  grep -qx "step vendor/a at $(git rev-parse --short=7 HEAD): reused" <<<"$second"
  [ "$(grep -c '^step .*: computed$' <<<"$second")" -eq 0 ]
  grep -qx 'rebuild vendor/a at HEAD: computed, not kept: HEAD can move' <<<"$second"
}

@test "rebuild cache: GIT_SPLICE_TRACE shows a command reusing a splice inside another's published tree" {
  scenario_nested_splices "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "a change"
  commit_local "$monorepo" vendor/a/b "b change"
  cd "$monorepo"
  local trace head
  trace="$(traced status)"
  head="$(git rev-parse --short=7 HEAD)"
  grep -qx "published tree vendor/a/b at $head: computed" <<<"$trace"
  grep -qx "published tree vendor/a/b at $head: reused" <<<"$trace"
}

@test "rebuild cache: GIT_SPLICE_TRACE shows a push forgetting the rebuilds it kept" {
  scenario_nested_splices "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "a change"
  commit_local "$monorepo" vendor/a/b "b change"
  cd "$monorepo"
  local trace
  trace="$(traced push --all)"
  grep -qx 'forgot 1 rebuild and 1 published tree: pushed' <<<"$trace"
  grep -qx 'forgot 3 rebuilds and 3 published trees: pushed' <<<"$trace"
}

@test "rebuild cache: GIT_SPLICE_TRACE shows a kept step forgotten when gc pruned its commit" {
  three_unpushed
  local rebuilt
  rebuilt="$(splice rebuild vendor/a)"
  rm ".git/objects/${rebuilt:0:2}/${rebuilt:2}"
  grep -qx "step vendor/a at $(git rev-parse --short=7 HEAD): forgotten: its rebuilt commit is gone" \
    <<<"$(traced rebuild vendor/a)"
}

@test "rebuild cache: GIT_SPLICE_TRACE writes where GIT_TRACE would: stderr, a file descriptor, an absolute path" {
  three_unpushed
  local stderr="$BATS_TEST_TMPDIR/stderr" file="$BATS_TEST_TMPDIR/trace"
  local value
  for value in 0 false ""; do
    GIT_SPLICE_TRACE="$value" splice status >/dev/null 2>"$stderr"
    [ ! -s "$stderr" ]
  done
  for value in 1 2 true; do
    GIT_SPLICE_TRACE="$value" splice status >/dev/null 2>"$stderr"
    grep -q '^splice: rebuild vendor/a' "$stderr"
  done
  GIT_SPLICE_TRACE=3 splice status 3>"$file" >/dev/null 2>"$stderr"
  [ ! -s "$stderr" ]
  grep -q '^splice: rebuild vendor/a' "$file"
  printf 'before\n' >"$file"
  GIT_SPLICE_TRACE="$file" splice status >/dev/null 2>"$stderr"
  [ ! -s "$stderr" ]
  [ "$(head -1 "$file")" = before ]
  grep -q '^splice: rebuild vendor/a' "$file"
}

@test "rebuild cache: GIT_SPLICE_TRACE warns about a relative path or a closed file descriptor, and traces nothing" {
  three_unpushed
  local stderr="$BATS_TEST_TMPDIR/stderr"
  GIT_SPLICE_TRACE=trace.log splice status >/dev/null 2>"$stderr"
  [ "$(head -1 "$stderr")" = "??   unknown trace value for 'GIT_SPLICE_TRACE': trace.log" ]
  [ ! -e trace.log ]
  GIT_SPLICE_TRACE=7 splice status >/dev/null 2>"$stderr"
  [ "$(cat "$stderr")" = "??   could not trace into file descriptor 7: not open" ]
}
