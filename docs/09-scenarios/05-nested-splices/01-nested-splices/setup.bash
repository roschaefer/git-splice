# See README.md in this directory. b's upstream is the bare
# repository <upstream>-b.git (without .git), reached as $3 if given, e.g.
# a URL that url.<path>.insteadOf maps to it; the monorepo reaches a's
# upstream as $4 if given, the same way.
scenario_nested_splices() {
  local monorepo="$1" upstream="$2"
  local b_url="${3:-${2%.git}-b.git}" a_url="${4:-$upstream}"
  nested_splices_upstreams "$upstream" "$b_url"
  init_monorepo "$monorepo"
  add_splice "$monorepo" "$a_url" vendor/a
  fetch_splice "$monorepo" "$b_url" vendor/a/b
}

# The upstreams alone, before the monorepo clones a's: b's upstream is
# <upstream>-b.git, which a's reaches as $2 if given.
nested_splices_upstreams() {
  local upstream="$1" upstream_b="${1%.git}-b.git" work
  local b_url="${2:-$upstream_b}"
  make_bare_repo "$upstream_b"
  seed_bare_repo "$upstream_b" "b seed"
  make_bare_repo "$upstream"
  seed_bare_repo "$upstream" "a seed"
  # a's upstream uses git splice itself: b is spliced in at b/.
  work="$(mktemp -d)"
  git clone -q "$upstream" "$work"
  git -C "$work" config user.name "Test"
  git -C "$work" config user.email "test@example.com"
  add_splice "$work" "$b_url" b
  git -C "$work" push -q origin HEAD:main
  rm -rf "$work"
}
