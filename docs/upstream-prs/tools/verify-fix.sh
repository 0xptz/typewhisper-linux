#!/bin/bash
# verify-fix.sh NAME : format, lint and test the fix worktree /home/free/tw-fix/NAME.
S=/home/free/typewhisper-linux-pr-notes/tools
W=/home/free/tw-fix/$1
echo "### $1: $(git -C $W diff --shortstat)"
$S/sdk-fix.sh $W '
cargo clean -q -p tw-platform -p typewhisper -p tw-plugin-host -p tw-plugin-protocol -p tw-plugin-catalog -p tw-openai-compatible -p tw-formats 2>/dev/null; cargo fmt --all > /dev/null 2>&1; echo "fmt-applied=$?"
cargo clippy -p tw-platform -p typewhisper -p tw-plugin-host --all-targets --locked -- -D warnings 2>&1 | grep -E "^(error|warning)" -A12 | head -60; echo "clippy=${PIPESTATUS[0]}"
cargo test -p tw-platform -p typewhisper -p tw-plugin-host --locked 2>&1 | grep -E "^test result: (ok|FAILED)\. [1-9]|FAILED|panicked|^error" ; echo "test=${PIPESTATUS[0]}"
python3 tools/i18n/update-translations.py --check > /dev/null 2>&1; echo "i18n=$?"
' 2>&1
git -C $W diff --check; echo "whitespace=$?"
