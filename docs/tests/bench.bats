# bench/run.sh times commands on the fixture bench/setup.sh builds; these
# tests pin down the fixture's shape, which the timings depend on.

setup() {
  load 'helpers/fixtures'
  # A space and a "%" in the path must survive the ext:: upstream URLs.
  fixture="$BATS_TEST_TMPDIR/bench dir 100%"
  BENCH_SPLICES=2 BENCH_COMMITS=4 BENCH_NESTED=2 BENCH_LATENCY=0 \
    "$BATS_TEST_DIRNAME/../../bench/setup.sh" "$fixture"
  cd "$fixture/monorepo"
  export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
}

@test "bench fixture: one splice per upstream, reached through the delayed ext:: transport" {
  [ "$(git ls-files '*/.splice' | tr '\n' ' ')" = "packages/sub1/.splice packages/sub1/nested1/.splice packages/sub1/nested1/nested2/.splice packages/sub2/.splice " ]
  [[ "$(git config --file packages/sub1/.splice upstream.origin.url)" == "ext::sh -c sleep% 0;% exec% %S% "* ]]
  [ -z "$(git remote)" ]
  run "$ENTRYPOINT" fetch
  [ "$status" -eq 0 ]
}

@test "bench fixture: each upstream holds the monorepo's push from halfway, and the monorepo changed since" {
  local folder name
  for folder in packages/sub1 packages/sub1/nested1 packages/sub1/nested1/nested2 packages/sub2; do
    name="$(basename "$folder")"
    run git log --format=%s "refs/splices/$(splice key "$folder")/heads/main"
    [[ "$output" == *"$name: round 2"* ]]
    [[ "$output" != *"$name: round 3"* ]]
  done
  run git log --format=%s -- packages/sub1
  [[ "$output" == *"sub1: round 4"* ]]
  run "$ENTRYPOINT" status
  [[ "${lines[1]}" == "  ahead "* ]]
}

@test "bench fixture: no background maintenance, whose repack loses objects in a commit right after it" {
  [ "$(git config maintenance.auto)" = false ]
  [ "$(git -C ../upstream/sub1.git config maintenance.auto)" = false ]
  git fsck --connectivity-only
}

@test "bench fixture: marked complete only once setup has finished" {
  [ -e "$fixture/complete" ]

  # A setup that fails after the monorepo exists must leave no marker, so
  # bench/run.sh rebuilds it instead of timing a half-built fixture.
  local broken="$BATS_TEST_TMPDIR/broken"
  BENCH_SPLICES=1 BENCH_COMMITS=not-a-number BENCH_LATENCY=0 \
    run "$BATS_TEST_DIRNAME/../../bench/setup.sh" "$broken"
  [ "$status" -ne 0 ]
  [ -d "$broken/monorepo" ]
  [ ! -e "$broken/complete" ]
}

@test "bench count: counts a git splice command on the fixture" {
  run "$BATS_TEST_DIRNAME/../../bench/count.sh" "$ENTRYPOINT" status
  [ "$status" -eq 0 ]
  [[ "$output" =~ ^[1-9][0-9]*\ [0-9]+$ ]]
}
