#!/bin/bash
# restack.sh : rebase the stack pr/01..pr/11 onto origin/main, one branch after the other,
# regenerating the generated files and checking each branch. Old tips are kept as old/<branch>.
S=/home/free/typewhisper-linux-pr-notes/tools
cd /home/free/typewhisper-linux-pr || exit 1
newprev=origin/main; oldprev=$(git merge-base origin/main pr/01-dbus-proxy)
for b in $(cut -d'|' -f1 $S/groups.txt); do
  br=pr/$b
  # RESUME=<name>: the branches before it are done, and its own rebase was finished by hand.
  if [ -n "$RESUME" ] && [ "$b" != "$RESUME" ]; then oldprev=old/$b; newprev=$br; continue; fi
  echo "### $br"
  if [ -n "$RESUME" ]; then RESUME=; git checkout -q $br; true
  else git branch -f old/$b $br; git rebase --onto $newprev $oldprev $br > /dev/null 2>&1; fi; $S/cont.sh > /tmp/restack-cont.log 2>&1 || { cat /tmp/restack-cont.log; echo "STOP: conflict in $br"; exit 1; }
  git checkout -q origin/main -- Cargo.lock packaging/flatpak/cargo-sources.json packaging/licenses
  $S/po.sh > /dev/null 2>&1; echo "po=$?"
  $S/sdk.sh '
cargo metadata --format-version 1 > /dev/null || exit 1
tools/flatpak/update-cargo-sources.sh > /dev/null 2>&1; tools/licenses/update-crate-licenses.sh > /dev/null 2>&1
tools/flatpak/update-cargo-sources.sh --check > /dev/null 2>&1; echo "cargo-sources=$?"
tools/licenses/update-crate-licenses.sh --check > /dev/null 2>&1; echo "licenses=$?"
cargo fmt --all --check > /dev/null 2>&1; echo "fmt=$?"
cargo clippy -p tw-platform -p typewhisper --all-targets --locked -- -D warnings 2>&1 | grep -E "^(error|warning)" -A12 | head -40; echo "clippy=${PIPESTATUS[0]}"
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test -p tw-platform -p typewhisper --locked 2>&1 | grep -E "^test result: (ok|FAILED)\. [1-9]|FAILED|panicked|^error" ; echo "test=${PIPESTATUS[0]}"
' 2>&1
  git add -A; git diff --cached --quiet || git commit -q --amend --no-edit
  git diff --check $newprev $br > /dev/null; echo "whitespace=$?"
  git log -1 --format='%h %s' | cut -c1-90; git diff --shortstat $newprev $br
  oldprev=old/$b; newprev=$br
done
