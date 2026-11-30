#!/bin/bash
# assemble.sh N : build stack branch number N (line N of groups.txt) on top of the previous one, and verify it.
S=/home/free/typewhisper-linux-pr-notes/tools
cd /home/free/typewhisper-linux-pr || exit 1
n=$1
IFS='|' read -r name snap bodies title < <(sed -n "${n}p" $S/groups.txt)
if [ "$n" = 1 ]; then base=origin/main; else base=pr/$(sed -n "$((n-1))p" $S/groups.txt | cut -d'|' -f1); fi
echo "### $name on $base (snapshot $snap)"
git checkout -q -B "pr/$name" "$base" || exit 1
git restore --source="$snap" --staged --worktree -- . || exit 1
[ "$n" -ge 7 ] && { git apply $S/readme-appimage.patch || exit 1; }
[ "$n" -ge 11 ] && { git apply $S/readme-docs.patch || exit 1; }
git checkout -q origin/main -- Cargo.lock packaging/flatpak/cargo-sources.json packaging/licenses
$S/po.sh > $S/log-$name.txt 2>&1; echo "po=$?" | tee -a $S/log-$name.txt
$S/sdk.sh '
cargo metadata --format-version 1 > /dev/null || exit 1
tools/flatpak/update-cargo-sources.sh > /dev/null 2>&1; tools/licenses/update-crate-licenses.sh > /dev/null 2>&1
tools/flatpak/update-cargo-sources.sh --check > /dev/null 2>&1; echo "cargo-sources=$?"
tools/licenses/update-crate-licenses.sh --check > /dev/null 2>&1; echo "licenses=$?"
cargo fmt --all --check > /dev/null 2>&1; echo "fmt=$?"
cargo clippy -p tw-platform -p typewhisper --all-targets --locked -- -D warnings 2>&1 | tail -40; echo "clippy=${PIPESTATUS[0]}"
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test -p tw-platform -p typewhisper --locked 2>&1 | grep -E "^test result|FAILED|panicked|^error" ; echo "test=${PIPESTATUS[0]}"
ruff check --isolated --select E9,F tools > /dev/null 2>&1; echo "ruff=$?"
python3 -m unittest discover -s tools/ci -p "test_*.py" > /dev/null 2>&1; echo "ci-tests=$?"
python3 -m unittest discover -s tools/i18n -p "test_*.py" > /dev/null 2>&1; echo "i18n-tests=$?"
' 2>&1 | tee -a $S/log-$name.txt | grep -E "^[a-z0-9-]+=[0-9]+$|^test result|FAILED|panicked|^error|^warning" 
git add -A
git diff --cached --check "$base" > /dev/null 2>&1; echo "whitespace=$?"
{ echo "$title"; for c in $bodies; do echo; git log -1 --format=%b "$c"; done; } | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}' > $S/msg-$name.txt
git -c user.name="$(git log -1 --format=%an backup/pre-rebase-2026-11-30)" -c user.email="$(git log -1 --format=%ae backup/pre-rebase-2026-11-30)" commit -q -F $S/msg-$name.txt && git log -1 --format='%h %s' && git diff --shortstat HEAD~1 HEAD
