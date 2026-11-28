# mirrors: mirrors that swap paths after one pulled

> **Known bug, [#193](https://github.com/roschaefer/git-splice/issues/193).** This page shows what `git-splice` does today, bug included. See [known bugs and limitations](../../99-known-bugs.md#known-bugs).

As in [mirrors that swap paths](swapped-paths.md), each path keeps its
own history after the swap. Here only `vendor/a/` pulled an upstream
commit before, so the `.splice` files differ, and the swap changes both.
The rebuild still follows each path:

- **A push undoes an upstream commit**: `vendor/a/` now has the files of
  the mirror that never pulled *u*, so the swap's copy takes *u*'s change
  out again, and the push is a fast-forward.
- **A warning, not a stop**: `status` and `push` say that the mirrors'
  files and `.splice` differ, and the push still goes through.
- **The change stays lost**: once the other mirror pulled and pushed
  too, the upstream's files still lack it, and nothing says so.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_mirrors
```

`vendor/a/` and its mirror `vendor/a-copy/`:

```scrut
$ git splice clone https://git.example.com/a.git vendor/a
===  vendor/a: fetching https://git.example.com/a.git
ok   vendor/a: cloned bde4164 from main
```

```scrut
$ cp -r vendor/a vendor/a-copy &&
>   git add vendor/a-copy &&
>   git commit -q -m "copy vendor/a"
```

The upstream gets *u*, and only `vendor/a/` pulls it:

```scrut
$ seed_bare_repo "$UPSTREAM" "u: upstream change"
```

```scrut
$ git splice pull vendor/a
ok   vendor/a fetched (main moved bde4164..20ab5e2)
ok   vendor/a: pulled 20ab5e2
```

```scrut
$ git grep 'commit = ' -- '*/.splice' | tr '\t' ' '
vendor/a-copy/.splice: commit = bde416459fbcc09c9b585f3b65a94cab3f68bfcd
vendor/a/.splice: commit = 20ab5e2c4571a3b368cc223ca123017be0cac120
```

![The tree: the monorepo at p; vendor/a/ at u; vendor/a-copy/ at seed](swapped-after-a-pull-initial.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/swapped-after-a-pull-initial.drawio.svg" p=HEAD
ok   swapped-after-a-pull-initial.drawio.svg: a tree of 3 rows
```
-->

A commit in each mirror, not pushed yet:

```scrut
$ echo "not for upstream" >vendor/a/secret.txt &&
>   git add vendor/a &&
>   git commit -q --author "Alice <alice@example.com>" -m "s: a secret"
```

```scrut
$ echo "copy change" >vendor/a-copy/copy.txt &&
>   git add vendor/a-copy &&
>   git commit -q --author "Bob <bob@example.com>" -m "c: copy change"
```

`vendor/a-copy/` hasn't pulled *u*:

```scrut
$ git splice status
On branch main

  ahead 1, behind 1  vendor/a-copy  files and .splice differ from mirror vendor/a
  ahead 1            vendor/a       files and .splice differ from mirror vendor/a-copy
```

![The tree: the monorepo at c; vendor/a/ at u, then dashed s'; vendor/a-copy/ at seed, then dashed c'](swapped-after-a-pull-before.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/swapped-after-a-pull-before.drawio.svg" s=HEAD~1 c=HEAD
ok   swapped-after-a-pull-before.drawio.svg: a tree of 3 rows
```
-->

### The swap

```scrut
$ git mv vendor/a tmp &&
>   git mv vendor/a-copy vendor/a &&
>   git mv tmp vendor/a-copy &&
>   git commit -q -m "w: swap the mirrors"
```

This time the swap changes both `.splice` files too:

```scrut
$ git diff --name-status HEAD^ HEAD | tr '\t' ' '
M vendor/a-copy/.splice
M vendor/a-copy/file.txt
R100 vendor/a/secret.txt vendor/a-copy/secret.txt
M vendor/a/.splice
R100 vendor/a-copy/copy.txt vendor/a/copy.txt
M vendor/a/file.txt
```

`vendor/a/` has the files that never had *u*, and still continues the
path's history, which has it:

```scrut
$ git splice status
On branch main

  ahead 2  vendor/a-copy  files and .splice differ from mirror vendor/a
  ahead 2  vendor/a       files and .splice differ from mirror vendor/a-copy
```

```scrut
$ git splice log vendor/a
===  vendor/a (main)
< bb65449 w: swap the mirrors  (Test <test@example.com>)
< 3fc1971 s: a secret  (Alice <alice@example.com>)
```

After the swap, the recorded sync points have traded places: `vendor/a/`
records *seed*, and `vendor/a-copy/` records *u*. Each path still rebuilds
its own earlier commit followed by the swap; both rebuilt tips are dashed.

![After the swap: vendor/a/ records seed and vendor/a-copy/ records u; both rebuilt w' tips are dashed](swapped-after-a-pull-swapped.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/swapped-after-a-pull-swapped.drawio.svg"
ok   swapped-after-a-pull-swapped.drawio.svg: a tree of 3 rows
```
-->

### The push of `vendor/a/`

```scrut
$ git splice push vendor/a
??   vendor/a: files and .splice differ from mirror vendor/a-copy
ok   vendor/a: pushed bb65449 to main
```

The swap's copy takes out *u*'s line:

```scrut
$ git -C "$UPSTREAM" diff main^ main -- file.txt
diff --git a/file.txt b/file.txt
index 61110d6..e31de1f 100644
--- a/file.txt
+++ b/file.txt
@@ -1,2 +1 @@
 seed
-u: upstream change
```

```scrut
$ git -C "$UPSTREAM" show main:file.txt
seed
```

The first push makes `vendor/a/`'s rebuilt tip solid: it is now upstream.
`vendor/a-copy/` still has its own unpushed rebuild and the files with
*u*'s line.

![After pushing vendor/a/: its w' is solid; vendor/a-copy/ still has a dashed w'](swapped-after-a-pull-pushed-a.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/swapped-after-a-pull-pushed-a.drawio.svg"
ok   swapped-after-a-pull-pushed-a.drawio.svg: a tree of 3 rows
```
-->

### The other mirror

`vendor/a-copy/` has *u*'s line, and is refused, then pulled and pushed
as in [mirrors that swap paths](swapped-paths.md):

```scrut
$ git splice push vendor/a-copy
??   vendor/a-copy: files and .splice differ from mirror vendor/a
!!   vendor/a-copy: upstream has commits this branch lacks
!!   Failed: vendor/a-copy
[1]
```

```scrut
$ git splice pull -m "p: pull the swapped mirror" vendor/a-copy
ok   vendor/a-copy fetched
ok   vendor/a-copy: pulled bb65449
```

The pull brings the first mirror's pushed swap into `vendor/a-copy/`.
Its files now lack *u*'s line too. The new pull commit is still dashed
until the next push.

![After pulling vendor/a-copy/: it records the pushed w' and has a dashed p'; vendor/a/ stays at its solid w'](swapped-after-a-pull-pulled-copy.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/swapped-after-a-pull-pulled-copy.drawio.svg"
ok   swapped-after-a-pull-pulled-copy.drawio.svg: a tree of 3 rows
```
-->

```scrut
$ git splice push vendor/a-copy
??   vendor/a-copy: files and .splice differ from mirror vendor/a
ok   vendor/a-copy: pushed b8e03f6 to main
```

The pull took the line out of `vendor/a-copy/` too, so neither mirror
nor the upstream has it now, though *u* is in the upstream's history:

```scrut
$ cat vendor/a/file.txt vendor/a-copy/file.txt
seed
seed
```

```scrut
$ git -C "$UPSTREAM" show main:file.txt
seed
```

```scrut
$ git -C "$UPSTREAM" log --format=%s main
p: pull the swapped mirror
w: swap the mirrors
w: swap the mirrors
c: copy change
u: upstream change
s: a secret
seed
```

![The tree: the monorepo at p; vendor/a/ at seed, then w', solid; vendor/a-copy/ at w', then p', solid](swapped-after-a-pull-end.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/swapped-after-a-pull-end.drawio.svg" p=HEAD
ok   swapped-after-a-pull-end.drawio.svg: a tree of 3 rows
```
-->
