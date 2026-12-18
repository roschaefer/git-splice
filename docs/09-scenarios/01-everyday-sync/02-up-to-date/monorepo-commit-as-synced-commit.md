# A monorepo commit as the synced commit

`.splice` records the synced commit, the upstream commit the next push
builds on. When an edit of `.splice` names a commit of the monorepo's
own history there instead, a push would build on that commit and
publish the monorepo's history with it, files outside the splice
included. `git-splice` refuses such a synced commit, unless a fetched
upstream branch has it: then it's upstream history the monorepo
merged in.

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh" && export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0="url.$UPSTREAM.insteadOf" GIT_CONFIG_VALUE_0=https://git.example.com/a.git
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_up_to_date https://git.example.com/a.git
```

<div align="center">

![The monorepo commit a clones the upstream commit k; T and R both point at k](up-to-date.drawio.svg)

</div>

<!--
```scrut
$ k="$(git config --file vendor/a/.splice splice.commit)" &&
>   check_drawing "$TESTDIR/up-to-date.drawio.svg" k="$k" a=HEAD
ok   up-to-date.drawio.svg: 2 commits, 2 arrows, 2 boxes, 1 lanes
```
-->

A monorepo commit adds a file outside the splice:

```scrut
$ echo "monorepo only" >notes.txt &&
>   git add notes.txt &&
>   git commit -q -m "n: add notes.txt"
```

Then `.splice` names *n* as the synced commit:

```scrut
$ n="$(git rev-parse HEAD)" &&
>   git config --file vendor/a/.splice splice.commit "$n" &&
>   git commit -q -a -m "e: name n in vendor/a/.splice"
```

```scrut
$ cat vendor/a/.splice
[splice]
	commit = 530224f0c1b086d8cfb7f123eb2790f418286460
	id = 224f2c2563d3b6f7
[upstream "origin"]
	url = https://git.example.com/a.git
```

A change in the splice gives the next push something to send:

```scrut
$ echo "b" >>vendor/a/file.txt &&
>   git commit -q -a -m "b: change vendor/a"
```

```scrut
$ git splice push vendor/a
!!   vendor/a: 147cba2 records 530224f as the synced commit, a commit of the monorepo's own history that no fetched upstream branch has
     a push builds on the synced commit, and would publish the
     monorepo's history with it
!!   Failed: vendor/a
[1]
```

The upstream still has only its own commit:

```scrut
$ git -C "$UPSTREAM" log --format=%s main
seed
```

<div align="center">

![The monorepo's a, n, e and b, H at b; U(H) points at n; in vendor/a/, k and T](monorepo-commit-refused.drawio.svg)

</div>

<!--
```scrut
$ k="$(git config --blob HEAD~3:vendor/a/.splice splice.commit)" &&
>   check_drawing "$TESTDIR/monorepo-commit-refused.drawio.svg" a=HEAD~3 k="$k"
ok   monorepo-commit-refused.drawio.svg: 5 commits, 6 arrows, 3 boxes, 1 lanes
```
-->
