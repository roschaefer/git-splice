setup() {
  load 'helpers/fixtures'
  export GIT_CONFIG_GLOBAL="$BATS_TEST_TMPDIR/.gitconfig" GIT_CONFIG_NOSYSTEM=1
  export GIT_CONFIG_COUNT=1 GIT_CONFIG_VALUE_0=https://git.example.com/monorepo.git
  export GIT_CONFIG_KEY_0="url.file://$BATS_TEST_TMPDIR/monorepo.git.insteadOf"
  git lfs install --skip-repo >/dev/null
  export GIT_AUTHOR_NAME=Test GIT_AUTHOR_EMAIL=test@example.com
  export GIT_COMMITTER_NAME=Test GIT_COMMITTER_EMAIL=test@example.com
  monorepo="$BATS_TEST_TMPDIR/monorepo"
  upstream="$BATS_TEST_TMPDIR/upstream"
}

# The monorepo of the cloned-by-hand scenario, with a new file in Git LFS.
lfs_splice_with_a_new_file() {
  load '../09-scenarios/04-upstreams/08-lfs-upstream/01-cloned-by-hand/setup'
  scenario_cloned_by_hand "$monorepo" "$upstream"
  cd "$monorepo"
  echo "rules, version 1" >vendor/a/rules.bin
  git add vendor/a/rules.bin
  git commit -q -m "add the rules"
}

# Whether the LFS store <lfs> has the content of file <file> in <rev>.
has_lfs_content() {
  local oid
  oid="$(git show "$2:$3" | sed -n 's/^oid sha256://p')"
  [ -f "$1/objects/${oid:0:2}/${oid:2:2}/$oid" ]
}

@test "push: refuses where the monorepo's .lfsconfig names its own LFS server" {
  lfs_splice_with_a_new_file
  git config --file .lfsconfig lfs.url https://lfs.example.invalid/monorepo
  git add .lfsconfig
  git commit -q -m "keep the LFS content on a server of its own"
  local before
  before="$(git -C "$upstream" rev-parse main)"
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"vendor/a: Git LFS would upload the content of "*"'s files to the LFS server that lfs.url in .lfsconfig names"* ]]
  [ "$(git -C "$upstream" rev-parse main)" = "$before" ]
}

@test "push: refuses where only the monorepo's last commit has the .lfsconfig that names its own LFS server" {
  lfs_splice_with_a_new_file
  git config --file .lfsconfig lfs.url https://lfs.example.invalid/monorepo
  git add .lfsconfig
  git commit -q -m "keep the LFS content on a server of its own"
  git rm -q .lfsconfig
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"the LFS server that lfs.url in HEAD:.lfsconfig names"* ]]
}

@test "push: refuses where a file the monorepo's .lfsconfig includes names its own LFS server" {
  lfs_splice_with_a_new_file
  git config --file lfs-server.cfg lfs.url https://lfs.example.invalid/monorepo
  git config --file .lfsconfig include.path lfs-server.cfg
  git add lfs-server.cfg .lfsconfig
  git commit -q -m "keep the LFS content on a server of its own"
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"the LFS server that lfs.url in lfs-server.cfg names"* ]]
}

@test "push: refuses where the monorepo's Git config names its own LFS push server" {
  lfs_splice_with_a_new_file
  git config lfs.pushurl https://lfs.example.invalid/monorepo
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"the LFS server that lfs.pushurl in .git/config names"* ]]
}

@test "push: names the monorepo's own LFS server, though Git LFS verifies locks on it" {
  lfs_splice_with_a_new_file
  git config lfs.url https://lfs.example.invalid/monorepo
  git config lfs.https://lfs.example.invalid/monorepo.locksverify true
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"the LFS server that lfs.url in .git/config names"* ]]
}

@test "push: names the setting Git LFS uploads to: Git config's lfs.pushurl before its lfs.url, local before global" {
  lfs_splice_with_a_new_file
  git config --global lfs.url https://lfs.example.invalid/company
  git config lfs.url https://lfs.example.invalid/monorepo
  run splice push vendor/a
  [[ "$output" == *"the LFS server that lfs.url in .git/config names"* ]]
  git config --global lfs.pushurl https://push.example.invalid/company
  run splice push vendor/a
  [[ "$output" == *"the LFS server that lfs.pushurl in $GIT_CONFIG_GLOBAL names"* ]]
}

@test "push: runs no --exec hook where it refuses to upload to the monorepo's own LFS server" {
  lfs_splice_with_a_new_file
  git config lfs.url https://lfs.example.invalid/monorepo
  run splice push --exec "touch '$BATS_TEST_TMPDIR/hook-ran'" vendor/a
  [ "$status" -eq 1 ]
  [ ! -e "$BATS_TEST_TMPDIR/hook-ran" ]
}

@test "push: a monorepo's own LFS server doesn't matter to a splice without Git LFS" {
  load '../09-scenarios/01-everyday-sync/02-up-to-date/setup'
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  git config lfs.url https://lfs.example.invalid/monorepo
  echo change >vendor/a/new.txt
  git add vendor/a/new.txt
  git commit -q -m "change below"
  run splice push vendor/a
  [ "$status" -eq 0 ]
}

@test "push: uploads to the upstream's LFS server where nothing names another" {
  lfs_splice_with_a_new_file
  run splice push vendor/a
  [ "$status" -eq 0 ]
  has_lfs_content "$upstream/lfs" HEAD vendor/a/rules.bin
}

@test "push: refuses where only the monorepo's .gitattributes stores the splice's file in Git LFS" {
  load '../09-scenarios/01-everyday-sync/02-up-to-date/setup'
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  git config lfs.url https://lfs.example.invalid/monorepo
  echo '*.bin filter=lfs diff=lfs merge=lfs -text' >.gitattributes
  git add .gitattributes
  git commit -q -m "store .bin files in Git LFS"
  echo "rules, version 1" >vendor/a/rules.bin
  git add vendor/a/rules.bin
  git commit -q -m "add the rules"
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"the LFS server that lfs.url in .git/config names"* ]]
}

@test "push: refuses where an earlier pushed commit stores a file in Git LFS, though the last one no longer says so" {
  lfs_splice_with_a_new_file
  git rm -q vendor/a/.gitattributes
  git commit -q -m "stop storing .bin files in Git LFS"
  git config lfs.url https://lfs.example.invalid/monorepo
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"the LFS server that lfs.url in .git/config names"* ]]
}

@test "push: names the global Git config where it sets the LFS server" {
  lfs_splice_with_a_new_file
  git config --global lfs.url https://lfs.example.invalid/company
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"the LFS server that lfs.url in $GIT_CONFIG_GLOBAL names"* ]]
}

@test "push: refuses where Git LFS can't tell which files the push would upload" {
  lfs_splice_with_a_new_file
  git config lfs.url https://lfs.example.invalid/monorepo
  mkdir "$BATS_TEST_TMPDIR/bin"
  printf '#!/usr/bin/env bash\n[ "$1" = pre-push ] && exit 2\nexec %q "$@"\n' "$(command -v git-lfs)" >"$BATS_TEST_TMPDIR/bin/git-lfs"
  chmod +x "$BATS_TEST_TMPDIR/bin/git-lfs"
  local before
  before="$(git -C "$upstream" rev-parse main)"
  PATH="$BATS_TEST_TMPDIR/bin:$PATH" run splice push vendor/a
  [ "$status" -eq 1 ]
  [ "$(git -C "$upstream" rev-parse main)" = "$before" ]
  [[ "$output" == *"vendor/a: Git LFS can't tell which files a push of "*" would upload to the LFS server that the monorepo's lfs.url names"* ]]
}

@test "push: a monorepo's own LFS server doesn't matter where Git LFS isn't installed" {
  load '../09-scenarios/01-everyday-sync/02-up-to-date/setup'
  scenario_up_to_date "$monorepo" "$upstream"
  cd "$monorepo"
  git config lfs.url https://lfs.example.invalid/monorepo
  echo change >vendor/a/new.txt
  git add vendor/a/new.txt
  git commit -q -m "change below"
  mkdir "$BATS_TEST_TMPDIR/bin"
  printf '#!/usr/bin/env bash\nexit 1\n' >"$BATS_TEST_TMPDIR/bin/git-lfs"
  chmod +x "$BATS_TEST_TMPDIR/bin/git-lfs"
  PATH="$BATS_TEST_TMPDIR/bin:$PATH" run splice push vendor/a
  [ "$status" -eq 0 ]
}
