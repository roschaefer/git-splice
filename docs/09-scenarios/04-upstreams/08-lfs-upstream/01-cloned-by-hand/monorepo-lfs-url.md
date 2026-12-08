# cloned-by-hand: the monorepo's own LFS server

> **Limitation.** This page shows behaviour `git-splice` keeps on purpose, and the way out. See [known bugs and limitations](../../../99-known-bugs.md#limitations).

A team may keep the monorepo's Git LFS content on a server of its own,
named by `lfs.url` or `lfs.pushurl` in the monorepo's `.lfsconfig` or Git
config. Git LFS picks its server in the repository it runs in, so on the
`git push` that `git splice push` runs it would upload a splice's content
to the monorepo's server. The upstream would get commits whose content
nobody can download. `push` refuses such a splice instead.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../../readme-setup.sh" &&
>   export GIT_CONFIG_GLOBAL="$PWD/.gitconfig" \
>     GIT_CONFIG_COUNT=1 \
>     GIT_CONFIG_KEY_0="url.file://$PWD/monorepo.git.insteadOf" \
>     GIT_CONFIG_VALUE_0=https://git.example.com/monorepo.git &&
>   git lfs install --skip-repo >/dev/null
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_cloned_by_hand
```

The monorepo names its own LFS server:

```scrut
$ git config --file .lfsconfig lfs.url https://lfs.example.com/monorepo &&
>   git add .lfsconfig &&
>   git commit -q -m "keep the LFS content on a server of its own"
```

```scrut
$ cat .lfsconfig
[lfs]
\turl = https://lfs.example.com/monorepo (escaped)
```

A new `.bin` file in the splice is stored in Git LFS:

```scrut
$ echo "rules, version 1" >vendor/a/rules.bin &&
>   git add vendor/a/rules.bin &&
>   git commit -q -m "add the rules"
```

`push` refuses:

```scrut
$ git splice push vendor/a
!!   vendor/a: Git LFS would upload the content of 59a22e3's files to the LFS server that the monorepo's lfs.url names, not to the upstream's
!!   Failed: vendor/a
[1]
```

## Way out

Without `lfs.url` in the working tree's `.lfsconfig`, Git LFS uploads to
the server it derives from the upstream's URL. Take it out for the push,
and put it back:

```scrut
$ git config --file .lfsconfig --unset lfs.url
```

```scrut
$ git splice push vendor/a
ok   vendor/a: pushed 59a22e3 to main
```

```scrut
$ git checkout -- .lfsconfig
```

A clone of the upstream gets the file:

```scrut
$ git clone -q "file://$UPSTREAM" ../upstream-clone &&
>   cat ../upstream-clone/rules.bin
rules, version 1
```

## In Git config

Git config may name the server instead of `.lfsconfig`, in any of its
files:

```scrut
$ git rm -q .lfsconfig &&
>   git commit -q -m "drop the .lfsconfig" &&
>   git config lfs.pushurl https://lfs.example.com/monorepo
```

```scrut
$ echo "rules, version 2" >vendor/a/rules.bin &&
>   git commit -q -a -m "update the rules"
```

```scrut
$ git splice push vendor/a
!!   vendor/a: Git LFS would upload the content of 0e3e7f1's files to the LFS server that the monorepo's lfs.pushurl names, not to the upstream's
!!   Failed: vendor/a
[1]
```

`git config --show-origin` names the file that sets it:

```scrut
$ git config --show-origin lfs.pushurl
file:.git/config\thttps://lfs.example.com/monorepo (escaped)
```

Take it out there for the push, and put it back:

```scrut
$ git config --unset lfs.pushurl
```

```scrut
$ git splice push vendor/a
ok   vendor/a: pushed 0e3e7f1 to main
```

```scrut
$ git config lfs.pushurl https://lfs.example.com/monorepo
```
