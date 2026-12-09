# See README.md in this directory.
scenario_teammate_pushed() {
  local monorepo="$1" upstream="$2" origin="$1-origin.git" alice="$1-alice"
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "k: seed"

  # Alice's monorepo, shared through $origin. A URL that's the same on
  # every run keeps .splice, and the commits that contain it, the same.
  init_monorepo "$alice"
  git -C "$alice" config "url.$upstream.insteadOf" https://git.example.com/a.git
  (cd "$alice" && splice clone -m "a: clone vendor/a" https://git.example.com/a.git vendor/a >/dev/null 2>&1)
  git clone -q --bare "$alice" "$origin"
  git -C "$alice" remote add origin "$origin"

  # Bob clones the monorepo and fetches the splice: this is $monorepo.
  # Git's advice after a rejected push names paths that change per run.
  git clone -q "$origin" "$monorepo"
  git -C "$monorepo" config user.name "Test"
  git -C "$monorepo" config user.email "test@example.com"
  git -C "$monorepo" config "url.$upstream.insteadOf" https://git.example.com/a.git
  git -C "$monorepo" config advice.pushUpdateRejected false
  (cd "$monorepo" && splice fetch vendor/a >/dev/null 2>&1)

  # Alice changes the library, pushes the monorepo, then the splice.
  (
    cd "$alice" &&
      echo "Alice's change" >>vendor/a/file.txt &&
      git commit -q -am "b: Alice's change" &&
      git push -q origin main &&
      splice push vendor/a >/dev/null 2>&1
  )
}
