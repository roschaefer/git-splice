# Scenario: feature-branch-from-main

The monorepo's `feature` branch has a commit that its `main` lacks. Upstream
protects its `main`, say, so changes only go in through a PR from another
branch.

The splice didn't change on `feature`, but `feature` has *b*, which
upstream's `main` lacks. That's what counts, as for a PR: `push` creates
`feature` upstream with it, ready for one (#150).

## Output

<!--
```scrut {fail_fast: true, output_stream: combined}
$ source "$TESTDIR/../../readme-setup.sh"
```
-->

[`setup.bash`](setup.bash) builds this state:

```scrut
$ build_scenario scenario_feature_branch_from_main
```

<!--
```scrut
$ changed="$(git rev-parse feature)" &&
>   git switch -q main &&
>   git branch -D feature >/dev/null
```

```scrut
$ check_drawing "$TESTDIR/feature-branch-before-switch.drawio.svg" \
>   a=HEAD k=refs/splices/upstream/heads/main
ok   feature-branch-before-switch.drawio.svg: 2 commits, 2 arrows, 2 boxes, 1 lanes
```
-->

`feature` came about as in the
[feature branches guide](../../../02-using-git-splice/README.md). It
started on `main`, with no `feature` branch upstream:

<div align="center">

![The monorepo and the splice upstream each have only a main branch](feature-branch-before-switch.drawio.svg)

</div>

<!--
```scrut
$ git switch -q -c feature
```

```scrut
$ check_drawing "$TESTDIR/feature-branch-before-change.drawio.svg" \
>   a=HEAD k=refs/splices/upstream/heads/main
ok   feature-branch-before-change.drawio.svg: 2 commits, 2 arrows, 2 boxes, 1 lanes
```
-->

It was created at `main`:

<div align="center">

![The monorepo's new feature branch starts at main, while the splice upstream still has only main](feature-branch-before-change.drawio.svg)

</div>

<!--
```scrut
$ git reset -q --hard "$changed"
```

```scrut
$ check_drawing "$TESTDIR/feature-branch-from-main.drawio.svg" \
>   a=HEAD~1 b=HEAD k=refs/splices/upstream/heads/main
ok   feature-branch-from-main.drawio.svg: 4 commits, 5 arrows, 3 boxes, 1 lanes
```
-->

Then it got *b*:

<div align="center">

![The monorepo's main branch at a and feature branch at b, and the upstream's main at k with b prime ready for a feature branch](feature-branch-from-main.drawio.svg)

</div>

```scrut
$ git splice status
On branch feature

  new, ahead 1  vendor/a  push attempts to publish the branch
```

```scrut
$ git splice log
===  vendor/a (upstream has no 'feature' branch)
     compared with 'main'
< e859a6b local change  (Test <test@example.com>)
```

```scrut
$ git splice diff --stat
===  vendor/a
 file.txt | 1 +
 1 file changed, 1 insertion(+)
```

```scrut
$ git splice push vendor/a
??   vendor/a: no local record of upstream's 'feature' branch
     attempting push
ok   vendor/a: pushed e859a6b to feature
```

<div align="center">

![The monorepo's main branch at a and feature branch at b, and the upstream's main at k and new feature branch at b prime](feature-branch-after-push.drawio.svg)

</div>

<!--
```scrut
$ check_drawing "$TESTDIR/feature-branch-after-push.drawio.svg" \
>   a=HEAD~1 b=HEAD k=refs/splices/upstream/heads/main
ok   feature-branch-after-push.drawio.svg: 4 commits, 6 arrows, 4 boxes, 1 lanes
```
-->

```scrut
$ git splice status
On branch feature

  up to date  vendor/a
```
