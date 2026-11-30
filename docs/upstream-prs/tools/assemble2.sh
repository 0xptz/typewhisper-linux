#!/bin/bash
# assemble2.sh : build the pull request branches for the taken-over series (groups2.txt) on pr/10-settings,
# after folding the settings follow-up (first commit of pr/takeover-ordered) into pr/10-settings.
S=/home/free/typewhisper-linux-pr-notes/tools
cd /home/free/typewhisper-linux-pr || exit 1
A="$(git log -1 --format=%an pr/01-dbus-proxy)"; E="$(git log -1 --format=%ae pr/01-dbus-proxy)"
check() { # regenerate, verify; prints results; returns 0 when the tests finished and passed
  git checkout -q origin/main -- Cargo.lock packaging/flatpak/cargo-sources.json packaging/licenses
  $S/po.sh > /dev/null 2>&1; echo "po=$?"
  out=$($S/sdk.sh '
export WHISPER_DONT_GENERATE_BINDINGS=1 GGML_NATIVE=OFF GGML_CCACHE=OFF
cargo metadata --format-version 1 > /dev/null 2>&1 || exit 1
tools/flatpak/update-cargo-sources.sh > /dev/null 2>&1; tools/licenses/update-crate-licenses.sh > /dev/null 2>&1
tools/flatpak/update-cargo-sources.sh --check > /dev/null 2>&1; echo "cargo-sources=$?"
tools/licenses/update-crate-licenses.sh --check > /dev/null 2>&1; echo "licenses=$?"
cargo fmt --all --check > /dev/null 2>&1; echo "fmt=$?"
cargo clippy --workspace --all-targets --locked -- -D warnings 2>&1 | grep -E "^(error|warning)" -A12 | head -40; echo "clippy=${PIPESTATUS[0]}"
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --workspace --locked 2>&1 | grep -E "^test result: FAILED|FAILED|panicked|^error" ; echo "test=${PIPESTATUS[0]}"
ruff check --isolated --select E9,F tools > /dev/null 2>&1; echo "ruff=$?"
python3 -m unittest discover -s tools/ci -p "test_*.py" > /dev/null 2>&1; echo "ci-tests=$?"
' 2>&1); echo "$out" | tr '\n' ' '; echo
  echo "$out" | grep -q '^test=0$' && echo "$out" | grep -q '^clippy=0$'
}
if [ "$1" = fold ]; then
  first=$(sed -n 1p $S/tk-ordered.txt)
  git checkout -q pr/10-settings
  git restore --source=$first --staged --worktree -- . || exit 1
  echo "### pr/10-settings + $(git log -1 --format=%s $first)"
  check || { echo "STOP: checks failed"; exit 1; }
  { git log -1 --format=%B pr/10-settings; echo; git log -1 --format=%b $first; } > /tmp/msg10.txt
  git add -A; git -c user.name="$A" -c user.email="$E" commit -q --amend -F /tmp/msg10.txt
  git log -1 --format='%h %s'; git diff --shortstat pr/09-broken-files HEAD
  exit 0
fi
prev=pr/10-settings; started=
while IFS='|' read -r name snap bodies title; do
  if [ -n "$1" ] && [ -z "$started" ] && [ "$name" != "$1" ]; then prev=pr/$name; continue; fi
  started=1
  echo "### pr/$name on $prev"
  git checkout -q -B pr/$name $prev || exit 1
  git restore --source=$snap --staged --worktree -- . || exit 1
  check || { echo "STOP: checks failed for pr/$name"; exit 1; }
  git add -A
  { echo "$title"; for c in $bodies; do echo; git log -1 --format=%b $c; done; } | cat -s > $S/../msg-$name.txt
  git -c user.name="$A" -c user.email="$E" commit -q -F $S/../msg-$name.txt
  git diff --check $prev HEAD > /dev/null; echo "whitespace=$?"
  git log -1 --format='%h %s' | cut -c1-100; git diff --shortstat $prev HEAD
  prev=pr/$name
done < $S/groups2.txt
