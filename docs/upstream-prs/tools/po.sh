#!/bin/bash
# Regenerate po/ and fill new texts from the branch's existing translations.
set -e
cd /home/free/typewhisper-linux-pr
C=/home/free/typewhisper-linux-pr-notes/tools/compendium
git checkout -q origin/main -- po
python3 tools/i18n/update-translations.py >/dev/null 2>&1 || true
for l in de es ja zh_CN; do
  msgmerge --quiet --no-fuzzy-matching -C $C/$l.po -o po/$l.po.new po/$l.po po/typewhisper.pot
  mv po/$l.po.new po/$l.po
done
python3 tools/i18n/update-translations.py >/dev/null 2>&1 || true
python3 tools/i18n/update-translations.py --check
