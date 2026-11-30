#!/usr/bin/env python3
"""pick.py FILE SIDE [SIDE...] : resolve conflict blocks in order, SIDE = ours|theirs|both|both-rev."""
import re, sys
p = sys.argv[1]; sides = sys.argv[2:]
s = open(p).read()
pat = re.compile(r'<<<<<<< [^\n]*\n(.*?)(?:\|\|\|\|\|\|\| [^\n]*\n.*?)?=======\n(.*?)>>>>>>> [^\n]*\n', re.S)
i = 0
def rep(m):
    global i
    side = sides[min(i, len(sides) - 1)]; i += 1
    a, b = m.group(1), m.group(2)
    return {'ours': a, 'theirs': b, 'both': a + b, 'both-rev': b + a}[side]
s = pat.sub(rep, s)
open(p, 'w').write(s)
print(f"{p}: {i} block(s) resolved")
