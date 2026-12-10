# Git LFS only in the monorepo

> **Known bug, [#311](https://github.com/roschaefer/git-splice/issues/311).** This page shows what `git-splice` does today, bug included. See [known bugs and limitations](../../99-known-bugs.md#known-bugs).

The upstream doesn't use Git LFS. The monorepo stores its `.bin` files
in Git LFS, on an LFS server of its own, with a rule added after the
splice. Such a rule reaches into the splice, a known bug
([#311](https://github.com/roschaefer/git-splice/issues/311)), so a new
`.bin` file in the splice is stored in Git LFS too. On the `git push`
that `git splice push` runs, Git LFS uploads the content of every LFS
file in the pushed commits, whatever the splice's own `.gitattributes`
says, so `push` refuses. Where nothing stops it, the upstream gets the
file as an LFS pointer, without a rule that says so.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh" &&
>   export GIT_CONFIG_GLOBAL="$PWD/.gitconfig" &&
>   git lfs install --skip-repo >/dev/null
```
-->

[`setup.bash`](setup.bash) builds this state, a splice whose upstream
doesn't use Git LFS:

```scrut
$ build_scenario scenario_up_to_date "file://$UPSTREAM"
```

The monorepo stores `.bin` files in Git LFS, on a server of its
own. No command checks the new rule against the splice:

```scrut
$ echo '*.bin filter=lfs diff=lfs merge=lfs -text' >.gitattributes &&
>   git config --file .lfsconfig lfs.url https://lfs.example.com/monorepo &&
>   git add .gitattributes .lfsconfig &&
>   git commit -q -m "store .bin files in Git LFS, on a server of our own"
```

A new `.bin` file in the splice is stored as an LFS pointer:

```scrut
$ echo "rules, version 1" >vendor/a/rules.bin &&
>   git add vendor/a/rules.bin &&
>   git commit -q -m "add the rules" &&
>   git show HEAD:vendor/a/rules.bin
version https://git-lfs.github.com/spec/v1
oid sha256:a3f7781bfe7ed96e5c83f8e43b302f7a1721dd5873ae08837248f16f34b7f463
size 17
```

`push` refuses:

```scrut
$ git splice push vendor/a
!!   vendor/a: Git LFS would upload the content of 9b897be's files to the LFS server that the monorepo's lfs.url names, not to the upstream's
!!   Failed: vendor/a
[1]
```

## Without the monorepo's LFS server

Without `lfs.url`, Git LFS uploads the content to the upstream's LFS
server. Take it out for the push, and put it back:

```scrut
$ git config --file .lfsconfig --unset lfs.url
```

```scrut
$ git splice push vendor/a
ok   vendor/a: pushed 9b897be to main
```

```scrut
$ git checkout -- .lfsconfig
```

But no `.gitattributes` in the upstream stores `.bin` files in Git LFS,
so a clone of it has the pointer, not the file:

```scrut
$ git clone -q "file://$UPSTREAM" ../upstream-clone &&
>   cat ../upstream-clone/rules.bin
version https://git-lfs.github.com/spec/v1
oid sha256:a3f7781bfe7ed96e5c83f8e43b302f7a1721dd5873ae08837248f16f34b7f463
size 17
```
