# cloned-by-hand: the monorepo's own LFS server

A team may keep the monorepo's Git LFS content on a server of its own,
named by `lfs.url` in the monorepo's `.lfsconfig`. Git LFS's `pre-push`
hook would then upload a splice's content there, not to the upstream's
LFS server, and the upstream would get commits whose content nobody can
download. `push` hands Git LFS the upstream's LFS server instead.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../../readme-setup.sh" && export GIT_CONFIG_GLOBAL="$PWD/.gitconfig" GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0="url.file://$PWD/monorepo.git.insteadOf" GIT_CONFIG_VALUE_0=https://git.example.com/monorepo.git && git lfs install --skip-repo >/dev/null
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_cloned_by_hand
```

The monorepo names its own LFS server:

```scrut
$ git config --file .lfsconfig lfs.url https://lfs.example.com/monorepo && git add .lfsconfig && git commit -q -m "keep the LFS content on a server of its own"
```

```scrut
$ cat .lfsconfig
[lfs]
\turl = https://lfs.example.com/monorepo (escaped)
```

A new `.bin` file in the splice is stored in Git LFS:

```scrut
$ echo "rules, version 1" >vendor/a/rules.bin && git add vendor/a/rules.bin && git commit -q -m "add the rules"
```

`push` uploads its content to the upstream's LFS server, not to
`lfs.example.com`:

```scrut
$ git splice push vendor/a
ok   vendor/a: pushed 59a22e3 to main
```

and a clone of the upstream gets the file:

```scrut
$ git clone -q "file://$UPSTREAM" ../upstream-clone && cat ../upstream-clone/rules.bin
rules, version 1
```
