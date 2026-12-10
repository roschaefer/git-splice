# See README.md in this directory.

scenario_bisect_into_a_pull() {
  local monorepo="$1" upstream="$2" lib
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "k: seed"
  init_monorepo "$monorepo"
  add_splice "$monorepo" "$upstream" "vendor/a" main "a: add vendor/a"
  (
    cd "$monorepo"
    printf '#!/usr/bin/env bash\n# Production forbids debug logging.\n! grep -q "level = debug" vendor/a/config.txt 2>/dev/null\n' >check.sh
    chmod +x check.sh
    git add check.sh
    git commit -q -m "b: add check.sh"
  )
  lib="$(mktemp -d)"
  git clone -q "$upstream" "$lib" 2>/dev/null
  (
    cd "$lib"
    git config user.name "Upstream"
    git config user.email "upstream@example.com"
    echo "level = info" >config.txt
    git add config.txt
    git commit -q -m "l: add config.txt"
    echo "level = debug" >config.txt
    git commit -q -am "m: log at debug level"
    echo "seed, fixed" >file.txt
    git commit -q -am "n: fix a typo"
    git push -q origin main
  )
  (
    cd "$monorepo"
    splice pull vendor/a
    echo "notes" >notes.txt
    git add notes.txt
    git commit -q -m "d: add notes"
  )
}
