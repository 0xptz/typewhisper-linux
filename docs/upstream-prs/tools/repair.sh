#!/bin/bash
# repair.sh FIRST : regenerate and check the stack from branch FIRST on; each later branch is
# moved onto the amended one before it.
S=/home/free/typewhisper-linux-pr-notes/tools
cd /home/free/typewhisper-linux-pr || exit 1
started=; prevold=; newprev=
for b in $(cut -d'|' -f1 $S/groups.txt); do
  br=pr/$b
  if [ -z "$started" ] && [ "$b" != "$1" ]; then newprev=$br; continue; fi
  started=1; echo "### $br"
  before=$(git rev-parse $br)
  if [ -n "$prevold" ]; then git rebase --onto $newprev $prevold $br > /dev/null 2>&1; $S/cont.sh > /tmp/repair.log 2>&1 || { cat /tmp/repair.log; echo STOP; exit 1; }; else git checkout -q $br; fi
  git checkout -q origin/main -- Cargo.lock packaging/flatpak/cargo-sources.json packaging/licenses
  $S/po.sh > /dev/null 2>&1; echo "po=$?"
  out=$($S/sdk.sh '
cargo metadata --format-version 1 > /dev/null 2>&1 || exit 1
tools/flatpak/update-cargo-sources.sh > /dev/null 2>&1; tools/licenses/update-crate-licenses.sh > /dev/null 2>&1
tools/flatpak/update-cargo-sources.sh --check > /dev/null 2>&1; echo "cargo-sources=$?"
tools/licenses/update-crate-licenses.sh --check > /dev/null 2>&1; echo "licenses=$?"
cargo fmt --all --check > /dev/null 2>&1; echo "fmt=$?"
cargo clippy -p tw-platform -p typewhisper --all-targets --locked -- -D warnings 2>&1 | grep -E "^(error|warning)" -A12 | head -40; echo "clippy=${PIPESTATUS[0]}"
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test -p tw-platform -p typewhisper --locked 2>&1 | grep -E "^test result: (ok|FAILED)\. [1-9]|FAILED|panicked|^error" ; echo "test=${PIPESTATUS[0]}"
' 2>&1); echo "$out"
  echo "$out" | grep -q '^test=0$' || { echo "STOP: checks did not finish for $br (nothing amended)"; git checkout -q -- . ; exit 1; }
  git add -A; git diff --cached --quiet || git commit -q --amend --no-edit
  git log -1 --format='%h %s' | cut -c1-90; git diff --shortstat $newprev $br
  prevold=$before; newprev=$br
done
