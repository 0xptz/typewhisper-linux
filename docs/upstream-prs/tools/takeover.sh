#!/bin/bash
# takeover.sh : replay the other session's commits (takeover-list.txt, by line number order in ORDER)
# onto pr/10-settings as branch pr/takeover, without generated files and with docs split off.
S=/home/free/typewhisper-linux-pr-notes/tools
cd /home/free/typewhisper-linux-pr || exit 1
GEN="po Cargo.lock packaging/flatpak/cargo-sources.json packaging/licenses"
ORDER="26 1 2 3 4 5 28 6 7 10 11 27 8 9 12 13 14 15 16 17 18 19 20 21 22 23 24 25 29"
start=${1:-}
if [ -z "$start" ]; then git checkout -q -B pr/takeover pr/10-settings; fi
skip=$start
for n in $ORDER; do
  if [ -n "$skip" ]; then [ "$n" = "$skip" ] && skip= ; continue; fi
  C=$(sed -n "${n}p" $S/takeover-list.txt)
  git cherry-pick -n $C > /dev/null 2>&1
  git reset -q
  git checkout -q HEAD -- $GEN; git clean -q -fd -- $GEN
  left=$(git diff --name-only --diff-filter=U; grep -rl '^<<<<<<< ' --include='*' $(git status --short | awk '{print $2}') 2>/dev/null)
  if [ -n "$left" ]; then echo "STOPPED at #$n $(git log -1 --format='%h %s' $C)"; echo "$left" | sort -u; exit 1; fi
  for d in docs/x11-2026-11.md docs/spike-2026-11.md; do git add -A -- $d 2>/dev/null; done
  git diff --cached --quiet || git commit -q -C $C && git diff --cached --quiet && [ -n "$(git log -1 --format=%s | grep -c .)" ] && true
  [ "$(git log -1 --format=%H --grep='\[docs\]$' -1 HEAD 2>/dev/null)" ] ; 
  if [ "$(git diff --name-only HEAD~1 HEAD | grep -vc '^docs/')" = 0 ] && [ "$(git log -1 --format=%ct)" ]; then git commit -q --amend -m "$(git log -1 --format=%s $C) [docs]" 2>/dev/null; fi
  git add -A
  git diff --cached --quiet || git commit -q -C $C
done
echo DONE; git log --reverse --format='%h %s' pr/10-settings..HEAD | cat -n
