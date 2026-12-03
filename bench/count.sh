#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
usage: bench/count.sh <git-splice> <command>

Runs <git-splice> <command> once in the current directory and prints two
numbers: the git processes the run started, and how many of them had the
same arguments as an earlier one.

Every git process counts, including those git starts itself, e.g. the
upload-pack that serves a fetch from a local upstream. A process with the
same arguments isn't always redundant: write-tree, read-tree and others
answer from the index, which can change in between.
EOF
}

[[ "${1:-}" == -h || "${1:-}" == --help ]] && {
  usage
  exit 0
}
[[ $# -eq 2 ]] || {
  usage >&2
  exit 1
}

trace="$(mktemp)"
trap 'rm -f "$trace"' EXIT
GIT_TRACE2_EVENT="$trace" "$1" "$2" >/dev/null
jq -rs '
  [.[] | select(.event == "start") | .argv[1:]]
  | "\(length) \(length - (unique | length))"
' "$trace"
