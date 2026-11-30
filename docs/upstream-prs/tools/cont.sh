#!/bin/bash
# Continue the rebase, resolving generated files with the upstream side; stop at real conflicts.
cd /home/free/typewhisper-linux-pr
while [ -d "$(git rev-parse --git-path rebase-merge)" ]; do
  for f in $(git diff --name-only --diff-filter=U); do
    case "$f" in
      po/*|Cargo.lock|packaging/flatpak/cargo-sources.json|packaging/licenses/*)
        git checkout --ours -- "$f" 2>/dev/null && git add "$f" ;;
    esac
  done
  left=$(git diff --name-only --diff-filter=U)
  if [ -n "$left" ]; then
    echo "STOPPED at: $(git log -1 --format='%h %s' REBASE_HEAD)"; echo "$left"; exit 1
  fi
  GIT_EDITOR=true git rebase --continue >/dev/null 2>&1 || true
done
echo DONE; git log --oneline -3
