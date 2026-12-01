setup() {
  load 'helpers/fixtures'
  hermetic_git_config
  load '../09-scenarios/05-nested-splices/01-nested-splices/setup'
  monorepo="$BATS_TEST_TMPDIR/monorepo"
  upstream="$BATS_TEST_TMPDIR/upstream.git"
  upstream_b="$BATS_TEST_TMPDIR/upstream-b.git"
  scenario_nested_splices "$monorepo" "$upstream"
  cd "$monorepo"
}

set_nested_macros() {
  printf '[attr]line text eol=%s\n' "$1" >.gitattributes
  printf '[attr]line text eol=%s\n' "$2" >vendor/a/.gitattributes
  printf '[attr]line text eol=%s\nfile.txt line\n' "$3" >vendor/a/b/.gitattributes
  git add .gitattributes vendor/a/.gitattributes vendor/a/b/.gitattributes
  git commit -q -m 'define nested macros'
}

@test "attributes: nested status compares the immediate parent even when the outer macro matches the child" {
  set_nested_macros lf crlf lf
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"attributes differ from upstream's: file.txt: eol crlf in parent vendor/a/, lf in upstream"* ]]
}

@test "attributes: parent-only macro change warns for an unchanged nested file" {
  set_nested_macros lf lf lf
  printf '[attr]line text eol=crlf\n' >vendor/a/.gitattributes
  git add vendor/a/.gitattributes
  git commit -q -m 'change only the parent macro'
  run splice status vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"attributes differ from upstream's: file.txt: eol crlf in parent vendor/a/, lf in upstream"* ]]
}

@test "attributes: pushing only the parent checks its child boundary and still pushes" {
  set_nested_macros lf crlf lf
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a/b: attributes differ from upstream's: file.txt: eol crlf in parent vendor/a/, lf in upstream"* ]]
  [[ "$output" == *"vendor/a: pushed"* ]]
}

@test "attributes: matching nested macros produce no warning" {
  set_nested_macros lf lf lf
  run splice status
  [ "$status" -eq 0 ]
  [[ "$output" != *"attributes differ"* ]]
}

@test "attributes: an outer rule warns at the outer boundary" {
  printf 'vendor/a/** text eol=crlf\n' >.gitattributes
  git add .gitattributes
  git commit -q -m 'add an outer rule without editing splice files'
  run splice status vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"attributes differ from upstream's:"* ]]
}

@test "attributes: a parent push checks boundaries three splice levels deep" {
  make_bare_repo "$BATS_TEST_TMPDIR/upstream-c.git"
  seed_bare_repo "$BATS_TEST_TMPDIR/upstream-c.git" 'c seed'
  add_splice "$monorepo" "$BATS_TEST_TMPDIR/upstream-c.git" vendor/a/b/c
  printf '[attr]line text eol=lf\n' >.gitattributes
  printf '[attr]line text eol=lf\n' >vendor/a/.gitattributes
  printf '[attr]line text eol=crlf\n' >vendor/a/b/.gitattributes
  printf '[attr]line text eol=lf\nfile.txt line\n' >vendor/a/b/c/.gitattributes
  git add .gitattributes vendor/a/.gitattributes vendor/a/b/.gitattributes vendor/a/b/c/.gitattributes
  git commit -q -m 'define macros across three splice levels'
  run splice push vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a/b/c: attributes differ from upstream's: file.txt: eol crlf in parent vendor/a/b/, lf in upstream"* ]]
  [[ "$output" == *"vendor/a: pushed"* ]]
}

@test "attributes: a direct child push checks ancestor boundaries even when parent and child agree" {
  set_nested_macros crlf lf lf
  run splice push vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a: attributes differ from upstream's: b/file.txt: eol crlf here, lf in upstream"* ]]
  [[ "$output" == *"vendor/a/b: pushed"* ]]
  [[ "$output" != *"vendor/a/b: attributes differ"* ]]
}

@test "attributes: ancestor checks for a direct child push exclude unrelated files and its unpublished state" {
  set_nested_macros lf lf lf
  printf 'file.txt text eol=crlf\nvendor/a/b/.splice text eol=crlf\n' >>.gitattributes
  git add .gitattributes
  git commit -q -m 'change attributes of parent files only'
  run splice status vendor/a
  [ "$status" -eq 0 ]
  [[ "$output" == *"attributes differ from upstream's:"* ]]
  run splice push vendor/a/b
  [ "$status" -eq 0 ]
  [[ "$output" != *"attributes differ"* ]]
  [[ "$output" == *"vendor/a/b: pushed"* ]]
}

@test "attributes: a deepest-child push checks every ancestor boundary" {
  make_bare_repo "$BATS_TEST_TMPDIR/upstream-c.git"
  seed_bare_repo "$BATS_TEST_TMPDIR/upstream-c.git" 'c seed'
  add_splice "$monorepo" "$BATS_TEST_TMPDIR/upstream-c.git" vendor/a/b/c
  set_nested_macros crlf lf lf
  printf '[attr]line text eol=lf\nfile.txt line\n' >vendor/a/b/c/.gitattributes
  git add vendor/a/b/c/.gitattributes
  git commit -q -m 'use the matching macro in the deepest child'
  run splice push vendor/a/b/c
  [ "$status" -eq 0 ]
  [[ "$output" == *"vendor/a: attributes differ from upstream's: b/c/file.txt: eol crlf here, lf in upstream"* ]]
  [[ "$output" == *"vendor/a/b/c: pushed"* ]]
  [[ "$output" != *"vendor/a/b: attributes differ"* ]]
  [[ "$output" != *"vendor/a/b/c: attributes differ"* ]]
}
