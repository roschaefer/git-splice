# Scenario: swapped-splices

Two folders trade places in one commit: what was `vendor/a/` is now
`vendor/b/`, and the other way around. Each takes its `.splice` along, so
each splice keeps its upstream, and its history, under the other's old
path. A push of either path sends only that splice's history: nothing
from the folder that had the path before.

- **Monorepo**: `vendor/a/`, a splice of `$UPSTREAM`, cloned at `seed`,
  with a commit not pushed yet, `a's unpushed work`. `vendor/b/`, a folder
  that grew in the monorepo.
- **Upstreams**: `$UPSTREAM` has `seed`. `$UPSTREAM-b` is empty, created
  for `vendor/b/`.

A path's history alone can't tell the two splices apart:
`git log -- vendor/a` lists the commits of the splice of `$UPSTREAM`
before the swap and those of the splice of `$UPSTREAM-b` after it. Their
ids can: each splice got its own when it was cloned or initialized, and
it moves with the `.splice`. So the rebuild follows each splice back to
the path where its id was before the swap, and continues there. See
[the design notes](../../../07-design/README.md#principles).

Where only the `.splice` files trade places, and the other files stay,
the splices trade places all the same, and a push sends each upstream
the files now in its splice's folder
([swapped `.splice` files](swapped-splice-files.md)).

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_swapped_splices
```

`vendor/b/` becomes a splice of the empty upstream, and isn't pushed yet:

```scrut
$ git splice init vendor/b "$UPSTREAM-b"
ok   vendor/b: initialized
     to publish it:
     git splice push vendor/b
```

```scrut
$ git splice log
===  vendor/a (main)
< 8da07b1 a's unpushed work  (Test <test@example.com>)
===  vendor/b (no upstream branches recorded)
< 0b18046 splice: init vendor/b  (Test <test@example.com>)
```

![Before the swap: each splice has an unpushed commit](swapped-splice-files-before.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/swapped-splice-files-before.drawio.svg" i=HEAD w="HEAD^{/a's unpushed work}" k="$(git config --file vendor/a/.splice splice.commit)"
ok   swapped-splice-files-before.drawio.svg: a tree of 3 rows
```
-->

The swap: three `git mv`, with a temporary name, in one commit.

```scrut
$ git mv vendor/a tmp &&
>   git mv vendor/b vendor/a &&
>   git mv tmp vendor/b &&
>   git commit -q -m "swap a and b"
```

![After the swap: the folders and their histories have traded places](swapped-folders-swapped.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/swapped-folders-swapped.drawio.svg" s=HEAD i=HEAD^ w="HEAD^{/a's unpushed work}" k="$(git config --file vendor/b/.splice splice.commit)"
ok   swapped-folders-swapped.drawio.svg: a tree of 3 rows
```
-->

`vendor/a/` is now the splice of `$UPSTREAM-b`, with its file and its
upstream:

```scrut
$ ls vendor/a
b.txt
```

```scrut
$ git config --file vendor/a/.splice upstream.origin.url
$UPSTREAM-b
```

Seen from the path `vendor/a/`, the swap didn't add a `.splice`, it
changed the one that was there. Only the id shows that it's another
splice now, which came from `vendor/b/`. The path's own history before
the swap is that of the splice of `$UPSTREAM`, and isn't for
`$UPSTREAM-b` to get.

```scrut
$ git diff --name-status HEAD^ HEAD -- vendor/a | tr '\t' ' '
M vendor/a/.splice
D vendor/a/a.txt
A vendor/a/b.txt
D vendor/a/file.txt
```

The history of the splice of `$UPSTREAM-b` continues from `vendor/b/`,
where it was `init`. The swap changed none of its files, so it adds
nothing:

```scrut
$ git splice log vendor/a
===  vendor/a (no upstream branches recorded)
< 0b18046 splice: init vendor/b  (Test <test@example.com>)
```

```scrut
$ git splice push vendor/a
===  vendor/a: no upstream branches recorded
     attempting push to 'main'
ok   vendor/a: pushed 0b18046 to main
```

![After pushing vendor/a: its init is published; vendor/b still has unpushed work](swapped-folders-first-pushed.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/swapped-folders-first-pushed.drawio.svg" s=HEAD i=HEAD^ w="HEAD^{/a's unpushed work}" k="$(git config --file vendor/b/.splice splice.commit)"
ok   swapped-folders-first-pushed.drawio.svg: a tree of 3 rows
```
-->

```scrut
$ git -C "$UPSTREAM-b" log --format=%s main
splice: init vendor/b
```

```scrut
$ git -C "$UPSTREAM-b" ls-tree --name-only main
b.txt
```

`a's unpushed work` and `a.txt` didn't reach `$UPSTREAM-b`.

The other direction: `vendor/b/` is the splice of `$UPSTREAM` now, and
its history continues from `vendor/a/`, with `a's unpushed work` as a
commit of its own:

```scrut
$ git splice log vendor/b
===  vendor/b (main)
< 8da07b1 a's unpushed work  (Test <test@example.com>)
```

```scrut
$ git splice push vendor/b
ok   vendor/b: pushed 8da07b1 to main
```

```scrut
$ git -C "$UPSTREAM" log --format=%s main
a's unpushed work
seed
```

![After both pushes: both rebuilt heads are published](swapped-folders-pushed.drawio.svg)

<!--
```scrut
$ check_drawing "$TESTDIR/swapped-folders-pushed.drawio.svg" s=HEAD i=HEAD^ w="HEAD^{/a's unpushed work}" k="$(git config --file vendor/b/.splice splice.commit)"
ok   swapped-folders-pushed.drawio.svg: a tree of 3 rows
```
-->
