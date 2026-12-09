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
    03-branches-and-teamwork/01-feature-branch-unchanged \
    03-branches-and-teamwork/01-feature-branch-unchanged/01-feature-branch-changed \
    03-branches-and-teamwork/01-feature-branch-unchanged/03-default-branch-moved \
    01-everyday-sync/02-up-to-date/03-diverged-then-pulled \
    01-everyday-sync/02-up-to-date/02-push-ahead/01-pushed-then-pulled/01-pushed-then-changed \
    03-branches-and-teamwork/03-squash-merged-pull \
    03-branches-and-teamwork/01-feature-branch-unchanged/02-merge-in-monorepo \
    04-upstreams/01-default-branch \
    04-upstreams/03-shared-remote-url \
    02-starting-a-splice/04-init-new-upstream \
    02-starting-a-splice/05-init-then-cloned \
    01-everyday-sync/02-up-to-date/02-push-ahead/02-uncommitted-changes \
    05-nested-splices/01-nested-splices \
    03-branches-and-teamwork/06-teammate-pulled; do
    load "../09-scenarios/$scenario/setup"
  done
  monorepo="$BATS_TEST_TMPDIR/monorepo"
  upstream="$BATS_TEST_TMPDIR/upstream.git"
}

# Runs scenario $1, then checks that vendor/a classifies as state $2.
assert_state() {
  "scenario_${1//-/_}" "$monorepo" "$upstream"
  cd "$monorepo"
  local state
  state="$(splice_state vendor/a)"
  echo "state: $state" >&2
  [ "$state" = "$2" ]
}

@test "status: finds the splices without /dev/null, which Windows lacks" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  stub_git 'for arg; do [[ "$arg" != /dev/null ]] || exit 128; done'
  run splice status
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a"* ]]
}

@test "state: up-to-date" { assert_state up-to-date up-to-date; }
@test "state: push" { assert_state push-ahead push; }
@test "state: pull" { assert_state pull-ahead pull; }
@test "state: diverged" { assert_state diverged-common-ancestor diverged; }
@test "state: unrelated-history" { assert_state diverged-unrelated-history unrelated-history; }
@test "state: no local branches" { assert_state never-fetched no-local-branches; }
@test "state: missing-synced after a teammate's pull that wasn't fetched" { assert_state teammate-pulled missing-synced; }

@test "state: up-to-date once a teammate's pull is fetched" {
  scenario_teammate_pulled "$monorepo" "$upstream"
  cd "$monorepo"
  splice fetch vendor/a >/dev/null 2>&1
  [ "$(splice_state vendor/a)" = up-to-date ]
}
@test "status: an up-to-date splice whose synced commit is gone names it, and the commit to record" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  git config --file vendor/a/.splice splice.commit 1234567890123456789012345678901234567890
  git commit -q -am "record a commit nobody has"
  local head
  head="$(git -C "$upstream" rev-parse --short=7 main)"
  run splice status
  [ "$status" -eq 0 ]
  [ "$output" = "$(printf "On branch main\n\n  up to date, synced commit 1234567 isn't here  vendor/a  run 'git splice pull --bump vendor/a' to record $head before the next change")" ]
}

@test "status: pull --bump records the upstream's commit for a splice whose synced commit is gone" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  git config --file vendor/a/.splice splice.commit 1234567890123456789012345678901234567890
  git commit -q -am "record a commit nobody has"
  splice pull --bump vendor/a >/dev/null 2>&1
  [ "$(splice_config vendor/a commit)" = "$(git -C "$upstream" rev-parse main)" ]
  run splice status
  [ "$output" = "$(printf "On branch main\n\n  up to date  vendor/a")" ]
}

@test "state: missing-branch" { assert_state feature-branch-unchanged missing-branch; }
@test "state: push after pulling a divergence" { assert_state diverged-then-pulled push; }
@test "state: push after our own push and another local change" { assert_state pushed-then-changed push; }
@test "state: push after a pull on a squash-merged branch" { assert_state squash-merged-pull push; }
@test "state: missing-branch after a merge in the monorepo" { assert_state merge-in-monorepo missing-branch; }
@test "state: push on the default branch, synced with upstream's master" { assert_state default-branch push; }

@test "state: up-to-date after our own push" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  splice push vendor/a >/dev/null 2>&1
  [ "$(splice_state vendor/a)" = up-to-date ]
}

@test "state: push after our own push and its revert" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  splice push vendor/a >/dev/null 2>&1
  git revert --no-edit HEAD >/dev/null
  [ "$(splice_state vendor/a)" = push ]
}

@test "state: diverged when someone else committed on top of our push" {
  scenario_pushed_then_changed "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "someone else"
  fetch_splice "$monorepo" "$upstream" vendor/a
  cd "$monorepo"
  [ "$(splice_state vendor/a)" = diverged ]
}

@test "state: someone else's commit with our content isn't taken for our push" {
  scenario_push_ahead "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "local change"
  fetch_splice "$monorepo" "$upstream" vendor/a
  cd "$monorepo"
  # Equal content: nothing to push or pull.
  [ "$(splice_state vendor/a)" = up-to-date ]
}

@test "state: no local branches for an initialized empty upstream" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null
  [ "$(splice_state lib/a)" = no-local-branches ]
}

@test "state: no local branches, in a fresh clone of the monorepo after init and push, though .splice records no synced commit" {
  scenario_init_then_cloned "$monorepo" "$upstream"
  cd "$monorepo"
  [ -z "$(splice_config lib/a commit)" ]
  git -C "$upstream" rev-parse --verify --quiet main
  [ "$(splice_state lib/a)" = no-local-branches ]
}

@test "state: no local branches in a fresh clone of the monorepo, though it could make the synced commit of a splice made by init again" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null
  splice push lib/a >/dev/null
  splice pull --bump lib/a >/dev/null
  local clone="$BATS_TEST_TMPDIR/clone"
  git clone -q --no-local "$monorepo" "$clone"
  cd "$clone"
  [ "$(splice_state lib/a)" = no-local-branches ]
}

@test "state: no local branches, in a local clone of the monorepo, which hard-links the upstream's commits along with its own" {
  scenario_up_to_date "$monorepo" "$upstream"
  local clone="$BATS_TEST_TMPDIR/clone"
  git clone -q "$monorepo" "$clone"
  cd "$clone"
  git cat-file -e "$(splice_config vendor/a commit)^{commit}"
  [ -z "$(git for-each-ref refs/splices/)" ]
  [ "$(splice_state vendor/a)" = no-local-branches ]
}

@test "state: no local branches, after a plain git fetch brought the upstream's commits but no fetch of the splice" {
  scenario_never_fetched "$monorepo" "$upstream"
  cd "$monorepo"
  git fetch -q "$upstream" main
  git cat-file -e "$(splice_config vendor/a commit)^{commit}"
  [ "$(splice_state vendor/a)" = no-local-branches ]
  splice fetch vendor/a >/dev/null
  [ "$(splice_state vendor/a)" = up-to-date ]
}

@test "state: no local branches, for an upstream under a second URL, though its key is recorded and the first URL's fetch brought the synced commit" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  git config url."$upstream".insteadOf https://mirror.example.com/a.git
  cp -r vendor/a vendor/b
  git config --file vendor/b/.splice upstream.origin.url https://mirror.example.com/a.git
  git add vendor/b
  git commit -q -m "add vendor/b from the mirror"
  [ "$(splice_state vendor/b)" = no-local-branches ]
  git config --local splice.mirror.url https://mirror.example.com/a.git
  [ "$(splice_state vendor/b)" = no-local-branches ]
  splice fetch vendor/b >/dev/null
  [ "$(splice_state vendor/b)" = up-to-date ]
}

@test "state: empty fetch keeps its key without claiming any local branches" {
  scenario_push_ahead "$monorepo" "$upstream"
  git -C "$upstream" symbolic-ref HEAD refs/heads/gone
  git -C "$upstream" branch -D main >/dev/null
  local clone="$BATS_TEST_TMPDIR/clone"
  git clone -q --no-local "$monorepo" "$clone"
  cd "$clone"
  [ "$(splice_state vendor/a)" = no-local-branches ]
  splice fetch vendor/a >/dev/null
  [ -z "$(git for-each-ref --format='%(refname)' refs/splices/ | grep /heads/)" ]
  [ "$(splice_state vendor/a)" = no-local-branches ]
  git config --local --get-regexp '^splice\..*\.url$'
}

@test "status: counts what push would publish and pull would bring in" {
  scenario_push_ahead "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "second local change"
  cd "$monorepo"
  run splice status
  [ "$output" = "$(printf 'On branch main\n\n  ahead 2  vendor/a')" ]

  scenario_pull_ahead "$BATS_TEST_TMPDIR/pull" "$BATS_TEST_TMPDIR/pull.git"
  cd "$BATS_TEST_TMPDIR/pull"
  run splice status
  [ "${lines[1]}" = "  behind 1  vendor/a" ]

  scenario_diverged_common_ancestor "$BATS_TEST_TMPDIR/diverged" "$BATS_TEST_TMPDIR/diverged.git"
  cd "$BATS_TEST_TMPDIR/diverged"
  run splice status
  [ "${lines[1]}" = "  ahead 1, behind 1  vendor/a" ]
}

@test "status: leaves the file summary to diff --stat" {
  scenario_diverged_common_ancestor "$monorepo" "$upstream"
  cd "$monorepo"
  run splice status
  [ "$status" -eq 0 ]
  [ "${#lines[@]}" -eq 2 ]
  [[ "$output" != *"file.txt"* ]]
}

@test "status: names upstream's branch when it differs" {
  scenario_default_branch "$monorepo" "$upstream"
  cd "$monorepo"
  run splice status
  [ "${lines[0]}" = "On branch main" ]
  [ "${lines[1]}" = "  ahead 1  vendor/a -> master" ]
}

@test "status: covers every splice by default and takes paths" {
  scenario_shared_remote_url "$monorepo" "$upstream"
  cd "$monorepo"
  run splice status
  [ "${#lines[@]}" -eq 3 ]
  run splice status vendor/b
  [ "${lines[*]:1}" = "  up to date  vendor/b" ]
}

@test "status: shows the paths it is given in the order given" {
  scenario_shared_remote_url "$monorepo" "$upstream"
  cd "$monorepo"
  run splice status vendor/b vendor/a
  [ "${lines[*]:1}" = "  up to date  vendor/b   up to date  vendor/a" ]
}

@test "status: missing branch, unchanged and changed" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  run splice status
  [ "$output" = "$(cat <<'EOF'
On branch feature

  new, ahead 1  vendor/a  push attempts to publish the branch
EOF
  )" ]
  git checkout -q -b other main
  run splice status
  [ "$output" = "$(cat <<'EOF'
On branch other

  unchanged, no upstream branch  vendor/a
EOF
  )" ]
}

@test "status: a missing branch is new with commits from the branch it was cut from that upstream lacks" {
  load '../09-scenarios/03-branches-and-teamwork/02-feature-branch-from-main/setup'
  scenario_feature_branch_from_main "$monorepo" "$upstream"
  cd "$monorepo"
  run splice status
  [ "${lines[1]}" = "  new, ahead 1  vendor/a  push attempts to publish the branch" ]
}

@test "status: a missing branch also counts the commits upstream's default branch has and it lacks, as a PR would, behind that branch by name" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  seed_bare_repo "$upstream" "upstream change"
  fetch_splice "$monorepo" "$upstream" vendor/a
  cd "$monorepo"
  run splice status
  [ "${lines[1]}" = "  new, ahead 1, behind 1 on main  vendor/a  push attempts to publish the branch" ]
}

@test "status: an unchanged missing branch shows that it's behind upstream's default branch, by name" {
  scenario_default_branch_moved "$monorepo" "$upstream"
  cd "$monorepo"
  [ -z "$(git ls-remote --heads "$upstream" feature)" ]
  [ "$(git rev-list --count "$(splice_config vendor/a commit)..$(upstream_refs "$upstream")main")" = 1 ]
  run splice status
  [ "$status" -eq 0 ]
  [ "${lines[1]}" = "  unchanged, behind 1 on main  vendor/a" ]
}

@test "status: an up-to-date upstream branch names the commits upstream's default branch has and the splice lacks" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  splice push vendor/a
  seed_bare_repo "$upstream" "upstream change"
  seed_bare_repo "$upstream" "another upstream change"
  fetch_splice "$monorepo" "$upstream" vendor/a
  run splice status
  [ "$status" -eq 0 ]
  [ "$output" = "$(cat <<'EOF'
On branch feature

  up to date  vendor/a  2 commits behind upstream's 'main'
EOF
  )" ]
}

@test "status: an up-to-date upstream branch with every commit of upstream's default branch says nothing about it" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  splice push vendor/a
  run splice status
  [ "$output" = "$(cat <<'EOF'
On branch feature

  up to date  vendor/a
EOF
  )" ]
}

@test "status: says how to start without splices" {
  init_monorepo "$monorepo"
  cd "$monorepo"
  run splice status
  [[ "$output" == *"no splices"* ]]
}

@test "state: no local branches after upstream deleted its last branch" {
  scenario_push_ahead "$monorepo" "$upstream"
  git -C "$upstream" symbolic-ref HEAD refs/heads/gone
  git -C "$upstream" branch -D main >/dev/null
  cd "$monorepo"
  splice fetch vendor/a >/dev/null
  [ -z "$(git for-each-ref --format='%(refname)' refs/splices/ | grep /heads/)" ]
  [ "$(splice_state vendor/a)" = no-local-branches ]
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [ "$(git -C "$upstream" log -1 --format=%s main)" = "local change" ]
}


@test "status: warns about uncommitted changes in a splice's folder" {
  scenario_uncommitted_changes "$monorepo" "$upstream"
  cd "$monorepo"
  run splice status
  [ "$status" -eq 0 ]
  [ "${lines[1]}" = "  ahead 1  vendor/a  uncommitted changes" ]
}

@test "status: counts staged, unstaged and untracked files as uncommitted" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  echo staged >>vendor/a/file.txt
  git add vendor/a/file.txt
  run splice status
  [[ "$output" == *"vendor/a  uncommitted changes"* ]]
  git reset -q --hard
  echo unstaged >>vendor/a/file.txt
  run splice status
  [[ "$output" == *"vendor/a  uncommitted changes"* ]]
  git reset -q --hard
  echo untracked >vendor/a/new.txt
  run splice status
  [[ "$output" == *"vendor/a  uncommitted changes"* ]]
}

@test "status: doesn't count changes outside the splice or ignored files" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  echo outside >outside.txt
  echo 'vendor/a/build/' >.git/info/exclude
  mkdir vendor/a/build
  echo ignored >vendor/a/build/out.txt
  run splice status
  [ "${lines[*]:1}" = "  up to date  vendor/a" ]
}

@test "status: counts uncommitted changes only for the splice they're in" {
  scenario_shared_remote_url "$monorepo" "$upstream"
  cd "$monorepo"
  echo changed >>vendor/b/file.txt
  run splice status
  [[ "$output" == *"vendor/b  uncommitted changes"* ]]
  [[ "$output" != *"vendor/a  uncommitted changes"* ]]
}

@test "status: an untracked folder in a splice below another counts for both" {
  scenario_nested_splices "$monorepo" "$upstream"
  cd "$monorepo"
  mkdir vendor/a/b/new
  echo x >vendor/a/b/new/file.txt
  run splice status
  [[ "$output" == *"vendor/a  "*"uncommitted changes"* ]]
  [[ "$output" == *"vendor/a/b  "*"uncommitted changes"* ]]
}

@test "status: the real command lists uncommitted changes in a splice other than the last one" {
  scenario_shared_remote_url "$monorepo" "$upstream"
  cd "$monorepo"
  echo changed >>vendor/a/file.txt
  run splice status
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a  uncommitted changes"* ]]
}

@test "status: asks git status once for all splices" {
  scenario_shared_remote_url "$monorepo" "$upstream"
  cd "$monorepo"
  echo changed >>vendor/b/file.txt
  stub_git '[[ "$1" != status ]] || echo status >>"$BATS_TEST_TMPDIR/calls"'
  run splice status
  [ "$status" -eq 0 ]
  [ "$(grep -c status "$BATS_TEST_TMPDIR/calls")" -eq 1 ]
}

@test "status: says so when it can't check for uncommitted changes" {
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  # An invalid value that only git status reads makes it fail.
  git config status.relativePaths bogus
  run splice status
  [ "$status" -eq 0 ]
  [ "${lines[1]}" = "  up to date  vendor/a  could not check for uncommitted changes (git status failed)" ]
}

@test "status: a missing branch counts every commit the push creating it would publish" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "another change"
  cd "$monorepo"
  run splice status
  [ "${lines[1]}" = "  new, ahead 2  vendor/a  push attempts to publish the branch" ]
}

@test "status: a missing branch is unchanged right after cloning on a feature branch: upstream has every commit" {
  load '../09-scenarios/02-starting-a-splice/03-clone-on-feature-branch/setup'
  scenario_clone_on_feature_branch "$monorepo" "$upstream"
  cd "$monorepo"
  splice clone "$upstream" vendor/a >/dev/null
  run splice status
  [ "${lines[1]}" = "  unchanged, no upstream branch  vendor/a" ]
}

@test "status: a missing branch is unchanged when a PR from it would show no changes, though its commits are new: a change and its revert" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  git -C "$monorepo" revert --no-edit HEAD >/dev/null
  cd "$monorepo"
  run splice status
  [ "${lines[1]}" = "  unchanged, no upstream branch  vendor/a" ]
}

@test "status: a missing branch with a change and its revert stays unchanged after upstream's default branch moves on, behind it" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  git -C "$monorepo" revert --no-edit HEAD >/dev/null
  seed_bare_repo "$upstream" "upstream change"
  fetch_splice "$monorepo" "$upstream" vendor/a
  cd "$monorepo"
  run splice status
  [ "${lines[1]}" = "  unchanged, behind 1 on main  vendor/a" ]
}

@test "status: a missing branch that can't be rebuilt warns, without the rebuild's error" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  stub_git 'if [[ " $* " == *" commit-tree "* ]]; then echo "cannot rebuild" >&2; exit 1; fi'
  run splice status
  [ "$status" -eq 0 ]
  [ "${lines[*]:1}" = "  ?? no upstream branch  vendor/a  could not compare with upstream's 'main'" ]
}

@test "status: shows the state without counts if they can't be counted" {
  scenario_uncommitted_changes "$monorepo" "$upstream"
  cd "$monorepo"
  stub_git '[[ "$1 $2" != "rev-list --left-right" ]] || exit 1'
  run splice status
  [ "$status" -eq 0 ]
  [ "${lines[1]}" = "  ahead  vendor/a  uncommitted changes" ]
}

@test "status: initialized upstream with no key has never been fetched" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null
  run splice status
  [ "$output" = "$(printf "On branch main\n\n  ?? never fetched  lib/a  run 'git splice fetch lib/a'")" ]
}

@test "status: successful empty fetch no longer asks for another fetch" {
  scenario_init_new_upstream "$monorepo" "$upstream"
  cd "$monorepo"
  splice init lib/a "$upstream" >/dev/null
  splice fetch lib/a >/dev/null
  run splice status
  [ "$status" -eq 0 ]
  [ "$output" = "$(printf "On branch main\n\n  ?? no upstream branches recorded  lib/a  push can attempt publication from available commits")" ]
  splice fetch lib/a >/dev/null
  run splice status
  [[ "$output" != *"never fetched"* ]]
  [[ "$output" != *"run 'git splice fetch"* ]]
}

@test "status: failed first fetch does not claim its allocated key means success" {
  scenario_never_fetched "$monorepo" "$upstream"
  cd "$monorepo"
  run env GIT_ALLOW_PROTOCOL=none "$ENTRYPOINT" fetch vendor/a
  [ "$status" -eq 1 ]
  git config --local --get-regexp '^splice\..*\.url$'
  run splice status
  [ "$status" -eq 0 ]
  [[ "$output" == *"?? no upstream branches recorded"* ]]
  [[ "$output" != *"never fetched"* ]]
  [[ "$output" != *"run 'git splice fetch"* ]]
}

@test "status: a local clone has never fetched despite having upstream commits" {
  scenario_up_to_date "$monorepo" "$upstream"
  local clone="$BATS_TEST_TMPDIR/clone"
  git clone -q "$monorepo" "$clone"
  cd "$clone"
  git cat-file -e "$(splice_config vendor/a commit)^{commit}"
  run splice status
  [ "$status" -eq 0 ]
  [[ "$output" == *"?? never fetched"* ]]
}

@test "status: a splice moved with git mv still finds its fetched refs" {
  scenario_push_ahead "$monorepo" "$upstream"
  cd "$monorepo"
  mkdir libs && git mv vendor/a libs/a && git commit -q -m "move a"
  run splice status
  [ "${lines[1]}" = "  ahead 1  libs/a" ]
}

@test "status: splices at one path with different upstreams on two branches keep their own refs" {
  scenario_up_to_date "$monorepo" "$upstream"
  local other="$BATS_TEST_TMPDIR/other.git"
  make_bare_repo "$other"
  seed_bare_repo "$other" "other seed" release
  cd "$monorepo"
  git checkout -q -b release
  git rm -q -r vendor/a && git commit -q -m "remove vendor/a"
  add_splice "$monorepo" "$other" vendor/a release
  seed_bare_repo "$other" "colleague's change" release

  splice fetch >/dev/null
  run splice status
  [ "${lines[1]}" = "  behind 1  vendor/a" ]

  git checkout -q main
  splice fetch >/dev/null
  git checkout -q release
  run splice status
  [ "${lines[1]}" = "  behind 1  vendor/a" ]
}

@test "status: lists independent splices in stable path order across different states" {
  load '../09-scenarios/01-everyday-sync/03-many-splices/setup'
  scenario_many_splices "$monorepo" "$upstream"
  cd "$monorepo"
  run splice status
  [ "$output" = "$(cat <<'EOF2'
On branch main

  up to date         libs/cli
  behind 2           libs/http
  ahead 1            libs/parser
  ahead 1, behind 1  libs/store
  up to date         libs/theme -> master
EOF2
  )" ]
}

@test "status: uncommitted changes keep a splice in its existing tree position" {
  load '../09-scenarios/01-everyday-sync/03-many-splices/setup'
  scenario_many_splices "$monorepo" "$upstream"
  cd "$monorepo"
  echo "work in progress" >>libs/cli/file.txt
  run splice status
  [ "${lines[1]}" = "  up to date         libs/cli  uncommitted changes" ]
  [ "${lines[5]}" = "  up to date         libs/theme -> master" ]
}

@test "status: dims the quiet splices where git status would be colored" {
  scenario_shared_remote_url "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "local change"
  cd "$monorepo"
  run splice status
  [[ "$output" != *$'\e['* ]]
  git config color.status always
  run splice status
  [ "${lines[1]}" = "  ahead 1     vendor/a" ]
  [ "${lines[2]}" = $'\e[2m  up to date  vendor/b\e[m' ]
}

@test "status: dims the quiet splices in a terminal, with Git's default color.ui=auto" {
  script --version 2>/dev/null | grep -q util-linux || skip "no util-linux script to run status in a terminal"
  scenario_shared_remote_url "$monorepo" "$upstream"
  commit_local "$monorepo" vendor/a "local change"
  cd "$monorepo"
  # Git colors no terminal without a TERM, or with TERM=dumb, and CI has none.
  TERM=xterm run script -qec "$ENTRYPOINT status" /dev/null
  [ "$status" -eq 0 ]
  [[ "$output" == *$'\e[2m  up to date  vendor/b\e[m'* ]]
}

@test "status: a default-pin that names a branch says why it stops, on a branch upstream lacks" {
  scenario_feature_branch_changed "$monorepo" "$upstream"
  cd "$monorepo"
  git -C "$upstream" branch rel main
  fetch_splice "$monorepo" "$upstream" vendor/a
  git config --file vendor/a/.splice upstream.origin.default-pin rel
  git commit -q -am "pin a branch by mistake"
  run splice status
  [ "$status" -eq 1 ]
  [[ "$output" == *"vendor/a: default-pin names 'rel', a branch upstream, not a tag"* ]]
}

@test "status: refuses a repository whose folder's name isn't valid UTF-8" {
  monorepo="$BATS_TEST_TMPDIR/"$'repo-\xff'/monorepo
  mkdir -p "$(dirname "$monorepo")"
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  run splice status
  [ "$status" -eq 1 ]
  [ "$output" = "!!   '$BATS_TEST_TMPDIR/repo-"$'\xef\xbf\xbd'"/monorepo' isn't supported as the repository's path
     rename the folder: its name isn't valid UTF-8" ]
}

@test "status: keeps the same tree order when an independent splice becomes more urgent" {
  load '../09-scenarios/05-nested-splices/01-nested-splices/02-three-levels/setup'
  scenario_three_levels "$monorepo" "$upstream"
  local upstream_c="$BATS_TEST_TMPDIR/upstream-c.git" other="$BATS_TEST_TMPDIR/other.git"
  make_bare_repo "$other"
  seed_bare_repo "$other" 'other seed'
  add_splice "$monorepo" "$other" vendor/z
  commit_local "$monorepo" vendor/z 'other local'
  commit_local "$monorepo" vendor/a 'parent local'
  seed_bare_repo "$upstream_c" 'deep upstream'
  fetch_splice "$monorepo" "$upstream_c" vendor/a/b/c
  cd "$monorepo"
  run splice status
  [ "$status" -eq 0 ]
  [[ "${lines[1]}" == *"ahead 1"*"vendor/a" ]]
  [[ "${lines[2]}" == *"up to date"*"vendor/a/b" ]]
  [[ "${lines[3]}" == *"behind 1"*"vendor/a/b/c" ]]
  [[ "${lines[4]}" == *"ahead 1"*"vendor/z" ]]
  seed_bare_repo "$other" 'other upstream' main other.txt
  fetch_splice "$monorepo" "$other" vendor/z
  run splice status
  [ "$status" -eq 0 ]
  [[ "${lines[1]}" == *"vendor/a" ]]
  [[ "${lines[2]}" == *"vendor/a/b" ]]
  [[ "${lines[3]}" == *"vendor/a/b/c" ]]
  [[ "${lines[4]}" == *"ahead 1, behind 1"*"vendor/z" ]]
  run splice status vendor/z vendor/a/b/c vendor/a/b vendor/a
  [ "$status" -eq 0 ]
  [[ "${lines[1]}" == *"vendor/z" ]]
  [[ "${lines[2]}" == *"vendor/a" ]]
  [[ "${lines[3]}" == *"vendor/a/b" ]]
  [[ "${lines[4]}" == *"vendor/a/b/c" ]]
}

@test "status: dims a quiet parent beside an urgent child without splitting their subtree" {
  scenario_nested_splices "$monorepo" "$upstream"
  local upstream_b="$BATS_TEST_TMPDIR/upstream-b.git"
  seed_bare_repo "$upstream_b" 'child upstream'
  fetch_splice "$monorepo" "$upstream_b" vendor/a/b
  cd "$monorepo"
  git config color.status always
  run splice status
  [ "$status" -eq 0 ]
  [ "${lines[1]}" = $'\e[2m  up to date  vendor/a\e[m' ]
  [ "${lines[2]}" = '  behind 1    vendor/a/b' ]
  [[ "$output" != *$'vendor/a\e[m\n\n'* ]]
}
