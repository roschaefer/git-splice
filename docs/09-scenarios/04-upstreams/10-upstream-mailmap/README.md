# Scenario: upstream-mailmap

> **Limitation.** This page shows behaviour `git-splice` keeps on purpose, and the way out. See [known bugs and limitations](../../99-known-bugs.md#limitations).

Upstream's `.mailmap` maps an author's old address to their name. Git
reads a `.mailmap` only at the top of a repository: upstream's sits there
in its own repository, but in a folder in the monorepo. The monorepo's
history holds only its own commits, so the `.mailmap` would only matter
for upstream's commits, which the monorepo reaches under `refs/splices/`.
There, `git log` shows the old address, and `mailmap.blob` names
upstream's `.mailmap` for one `git log`. `git splice log` shows the old
address too, and takes no `.mailmap`.

- **Monorepo, on `main`**: one commit.
- **Upstream** (`$UPSTREAM`, reached as `https://git.example.com/a.git`):
  a commit by `ann <ann@old.example.com>`, then a `.mailmap` that maps
  that address to `Ann Lee <ann@example.com>`.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh" && export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0="url.$UPSTREAM.insteadOf" GIT_CONFIG_VALUE_0=https://git.example.com/a.git
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_upstream_mailmap
```

In a clone of upstream, `git log` reads its `.mailmap`:

```scrut
$ git -C .. clone -q https://git.example.com/a.git a-dev &&
>   git -C ../a-dev log --format='%aN <%aE>  %s'
Ann Lee <ann@example.com>  add .mailmap
Ann Lee <ann@example.com>  one
```

The monorepo splices it in, and the `.mailmap` comes along in the
folder:

```scrut
$ git splice clone https://git.example.com/a.git vendor/a
===  vendor/a: fetching https://git.example.com/a.git
ok   vendor/a: cloned 28a491d from main
```

```scrut
$ cat vendor/a/.mailmap
Ann Lee <ann@example.com> <ann@old.example.com>
```

The monorepo's history holds its own commits, not upstream's:

```scrut
$ git log --format='%aN <%aE>  %s'
Test <test@example.com>  splice: clone vendor/a from main at 28a491d
Test <test@example.com>  initial commit
```

It reaches upstream's commits under `refs/splices/`:

```scrut
$ git for-each-ref --format='%(refname)' refs/splices/
refs/splices/a/heads/main
```

There, `git log` shows the old address:

```scrut
$ git log --format='%aN <%aE>  %s' refs/splices/a/heads/main
Ann Lee <ann@example.com>  add .mailmap
ann <ann@old.example.com>  one
```

`mailmap.blob` names the `.mailmap` in upstream's commit:

```scrut
$ git -c mailmap.blob=refs/splices/a/heads/main:.mailmap log --format='%aN <%aE>  %s' refs/splices/a/heads/main
Ann Lee <ann@example.com>  add .mailmap
Ann Lee <ann@example.com>  one
```

Ann commits upstream again from the old address:

```scrut
$ echo two >>../a-dev/file.txt &&
>   git -C ../a-dev -c user.name=ann -c user.email=ann@old.example.com commit -q -am two &&
>   git -C ../a-dev push -q origin main
```

```scrut
$ git splice fetch vendor/a
ok   vendor/a fetched (main moved 28a491d..4462bfc)
```

`git splice log` shows that commit with the old address:

```scrut
$ git splice log
===  vendor/a (main)
> 4462bfc two  (ann <ann@old.example.com>)
```
