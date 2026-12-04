setup() {
  load 'helpers/fixtures'
  export GIT_CONFIG_GLOBAL="$BATS_TEST_TMPDIR/.gitconfig" GIT_CONFIG_NOSYSTEM=1
  export GIT_CONFIG_COUNT=1 GIT_CONFIG_VALUE_0=https://git.example.com/monorepo.git
  export GIT_CONFIG_KEY_0="url.file://$BATS_TEST_TMPDIR/monorepo.git.insteadOf"
  git lfs install --skip-repo >/dev/null
  export GIT_AUTHOR_NAME=Test GIT_AUTHOR_EMAIL=test@example.com
  export GIT_COMMITTER_NAME=Test GIT_COMMITTER_EMAIL=test@example.com
  load '../09-scenarios/04-upstreams/08-lfs-upstream/01-cloned-by-hand/setup'
  monorepo="$BATS_TEST_TMPDIR/monorepo"
  upstream="$BATS_TEST_TMPDIR/upstream"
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

@test "push: uploads to the upstream's LFS server, not the one the monorepo's lfs.url names" {
  git config --file .lfsconfig lfs.url https://lfs.example.invalid/monorepo
  git add .lfsconfig
  git commit -q -m "keep the LFS content on a server of its own"
  run splice push vendor/a
  [ "$status" -eq 0 ]
  has_lfs_content "$upstream/lfs" HEAD vendor/a/rules.bin
}

@test "push: uploads to the LFS server the upstream's .lfsconfig names" {
  git config --file vendor/a/.lfsconfig lfs.url https://lfs.example.invalid/upstream
  git add vendor/a/.lfsconfig
  git commit -q -m "keep the upstream's LFS content on a server of its own"
  run splice push vendor/a
  [ "$status" -eq 1 ]
  [[ "$output" == *"https://lfs.example.invalid/upstream/objects/batch"* ]]
  ! has_lfs_content "$upstream/lfs" HEAD vendor/a/rules.bin
}
