# See README.md in this directory: the state of the parent scenario, from
# which each document pushes and bumps on its own.
source "$(dirname "${BASH_SOURCE[0]}")/../setup.bash"

scenario_bumped_above() {
  scenario_nested_splices "$@"
}
