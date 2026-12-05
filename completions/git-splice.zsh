#compdef git-splice
# Zsh completion for git-splice.
#
# Install into a directory on your $fpath as `_git-splice` (the leading
# underscore and hyphen are the convention zsh's own `_git` uses to find
# completions for third-party "git-<name>" subcommands, and are also what
# lets this file complete the standalone git-splice executable via
# #compdef above):
#
#   ln -s /path/to/git-splice.zsh /usr/local/share/zsh/site-functions/_git-splice
#
# Then start a new shell (or run `compinit`).

# Splice paths: folders with a .splice committed in HEAD. Mirrors
# discover_splices() in lib/common.sh.
__git_splice_paths() {
  local -a paths
  paths=(${(0)"$(git diff-tree -r --name-only -z "$(git hash-object -t tree /dev/null)" HEAD -- ':(top,glob)*/**/.splice' 2>/dev/null)"})
  paths=("${(@)paths%/.splice}")
  _describe -t paths 'splice' paths
}

# Branches usable as --rebuilt-commit: local and remote-tracking. Listed
# here rather than through zsh's own branch completion, which only exists
# once `_git` has been loaded -- not guaranteed when completing the
# standalone command.
__git_splice_branches() {
  local -a branches
  branches=("${(@f)$(git for-each-ref --format='%(refname:short)' refs/heads refs/remotes 2>/dev/null)}")
  _describe -t branches branch branches
}

_git-splice() {
  local curcontext="$curcontext" state line
  local -a commands options

  commands=(
    'clone:splice an existing repository in'
    'init:make a folder a splice of an empty repository'
    'merge:splice in already-fetched upstream changes'
    'pull:fetch, then merge'
    'push:publish local changes upstream'
    'status:show each splice'\''s sync state'
    'diff:show the file changes push would send'
    'log:show the commits push and pull would move'
    'boundary:print the commit the rebuild of a splice starts from'
    'rebuild:print the commit push would send'
    'fetch:fetch the upstreams'
    'key:print or rename the key of a splice'\''s fetched refs'
  )

  options=(
    '-h:show usage'
    '--help:show usage'
    '--version:show version'
  )

  if ((CURRENT == 2)); then
    if [[ $PREFIX == -* ]]; then
      _describe -t options 'option' options
    else
      _describe -t commands 'git splice command' commands
    fi
    return
  fi

  # _arguments counts positionals from words[2]; drop "git-splice" so the
  # command is the command name and its first argument is argument 1.
  local cmd=${words[2]}
  shift words
  ((CURRENT--))
  case $cmd in
    fetch)
      _arguments '--upstream=[upstream named in .splice]:upstream name:' '--branch=[upstream branch to track]:upstream branch:' '(--no-track)--track[track --branch on the current branch]' '(--track)--no-track[stop tracking an upstream branch on the current branch]' '(-h --help)-h[show the options]' '(-h --help)--help[show the full reference]' '*:splice:__git_splice_paths'
      ;;
    log)
      _arguments '--upstream=[upstream named in .splice]:upstream name:' '--graph[draw both sides as a graph]' '(-h --help)-h[show the options]' '(-h --help)--help[show the full reference]' '*:splice:__git_splice_paths'
      ;;
    merge)
      _arguments '--upstream=[upstream named in .splice]:upstream name:' '--branch=[upstream branch, for this command only]:upstream branch:' '--track[track --branch on the current branch]' '--all[every splice]' '(--rebase)--bump[move the synced commit up to the upstream branch]' '(--bump)--rebase[rebase onto the upstream branch instead of merging]' '--no-fork-point[merge a rewritten upstream branch from the merge base]' '--rebuilt-commit=[merge this commit, made on top of the rebuild]:commit:__git_splice_branches' '(--message-template)*'{-m+,--message=}'[commit message, instead of the default one]:message:' '(-m --message)--message-template=[commit message with placeholders, for each commit]:template:' '--shortlog=[commit limit in {shortlog}, or all]:number of commits:' '(-h --help)-h[show the options]' '(-h --help)--help[show the full reference]' '*:splice:__git_splice_paths'
      ;;
    pull)
      _arguments '--exec=[run a command at each execution checkpoint]:command:' '--upstream=[upstream named in .splice]:upstream name:' '--branch=[upstream branch, for this command only]:upstream branch:' '--track[track --branch on the current branch]' '--all[every splice]' '(--rebase)--bump[move the synced commit up to the upstream branch]' '(--bump)--rebase[rebase onto the upstream branch instead of merging]' '--no-fork-point[merge a rewritten upstream branch from the merge base]' '--recursive[also pull every splice below, in one commit]' '(--message-template)*'{-m+,--message=}'[commit message, instead of the default one]:message:' '(-m --message)--message-template=[commit message with placeholders, for each commit]:template:' '--shortlog=[commit limit in {shortlog}, or all]:number of commits:' '(-h --help)-h[show the options]' '(-h --help)--help[show the full reference]' '*:splice:__git_splice_paths'
      ;;
    status | diff)
      _arguments \
        '--upstream=[upstream named in .splice]:upstream name:' \
        '(-h --help)-h[show the options]' '(-h --help)--help[show the full reference]' \
        '*:splice:__git_splice_paths'
      ;;
    push)
      _arguments \
        '--exec=[run a command at each execution checkpoint]:command:' \
        '--upstream=[upstream named in .splice]:upstream name:' \
        '--branch=[upstream branch, for this command only]:upstream branch:' \
        '--track[track --branch on the current branch]' \
        '--all[every splice]' \
        '(--force-if-includes)--force[overwrite upstream'\''s branch]' \
        '(--force)--force-if-includes[overwrite only pushes this branch includes]' \
        '--rebuilt-commit=[push this commit instead of the rebuild]:commit:__git_splice_branches' \
        '(-h --help)-h[show the options]' '(-h --help)--help[show the full reference]' \
        '*:splice:__git_splice_paths'
      ;;
    clone)
      _arguments \
        '(--from-submodule --recursive)--merge[merge with an existing folder]' \
        '(--merge :)--from-submodule[turn a submodule into a splice]:submodule:_files -/' \
        '(--merge -m --message)--recursive[with --from-submodule, convert its submodules too]' \
        '(--recursive --message-template)*'{-m+,--message=}'[commit message, instead of the default one]:message:' \
        '(-m --message)--message-template=[commit message with placeholders, for each commit]:template:' \
        '(-h --help)-h[show the options]' '(-h --help)--help[show the full reference]' \
        '1:url:' \
        '2:path:_files -/'
      ;;
    init)
      _arguments \
        '(--message-template)*'{-m+,--message=}'[commit message, instead of the default one]:message:' \
        '(-m --message)--message-template=[commit message with placeholders, for each commit]:template:' \
        '(-h --help)-h[show the options]' '(-h --help)--help[show the full reference]' \
        '1:path:_files -/' \
        '2:url:'
      ;;
    boundary | rebuild)
      _arguments '(-h --help)-h[show the options]' '(-h --help)--help[show the full reference]' '1:splice:__git_splice_paths'
      ;;
    key)
      _arguments \
        '--upstream=[upstream named in .splice]:upstream name:' \
        '(-h --help)-h[show the options]' '(-h --help)--help[show the full reference]' \
        '1:splice:__git_splice_paths' \
        '2:new key:'
      ;;
  esac
}

_git-splice "$@"
