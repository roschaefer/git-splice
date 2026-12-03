# See README.md in this directory.
scenario_upstream_mailmap() {
  local monorepo="$1" upstream="$2" tmp
  make_bare_repo "$upstream"
  tmp="$(mktemp -d)"
  git clone -q "$upstream" "$tmp" 2>/dev/null
  (
    cd "$tmp" || exit
    echo "one" >file.txt
    git add file.txt
    git -c user.name=ann -c user.email=ann@old.example.com commit -q -m "one"
    printf 'Ann Lee <ann@example.com> <ann@old.example.com>\n' >.mailmap
    git add .mailmap
    git -c user.name="Ann Lee" -c user.email=ann@example.com commit -q -m "add .mailmap"
    git push -q origin HEAD:main
  )
  rm -rf "$tmp"
  init_monorepo "$monorepo"
}
