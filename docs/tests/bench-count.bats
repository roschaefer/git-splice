# bench/count.sh counts the git processes of one command; these tests run
# it on a stand-in for git-splice, whose git commands are known.

setup() {
  load 'helpers/fixtures'
  hermetic_git_config
  cd "$BATS_TEST_TMPDIR"
  git init -q -b main
  git -c user.name=Test -c user.email=test@example.com commit -q --allow-empty -m "first"
}

# A stand-in for git-splice that runs the given shell code.
fake_entrypoint() {
  local entrypoint="$BATS_TEST_TMPDIR/fake-git-splice"
  printf '#!/usr/bin/env bash\n%s\n' "$1" >"$entrypoint"
  chmod +x "$entrypoint"
  printf '%s' "$entrypoint"
}

@test "bench count: counts each git process of one run, and those with the same arguments as an earlier one" {
  local entrypoint
  entrypoint="$(fake_entrypoint 'git rev-parse HEAD; git rev-parse HEAD; git rev-parse --git-dir')"
  run "$BATS_TEST_DIRNAME/../../bench/count.sh" "$entrypoint" status
  [ "$status" -eq 0 ]
  [ "$output" = "3 1" ]
}

@test "bench count: fails, and prints no counts, when the command fails" {
  local entrypoint
  entrypoint="$(fake_entrypoint 'git rev-parse HEAD; exit 3')"
  run "$BATS_TEST_DIRNAME/../../bench/count.sh" "$entrypoint" status
  [ "$status" -ne 0 ]
  [ -z "$output" ]
}
