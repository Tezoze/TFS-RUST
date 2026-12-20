#!/usr/bin/env python3
"""Write the 8.60 blesser NPCs: the 8.41 blessing price by level.

TibiaWiki "Blessings" revision 317823 (2010-08-05), the last before 8.61:

  * level 30 or less: 2,000 gold per blessing;
  * level 31 to 119: 2,000 plus 200 per level above 30, i.e. 200 * (level - 20);
  * level 120 or more: 20,000 gold.
  * With a phoenix egg (after the Paradox Tower), 10% off the spark of the phoenix.

The NPC pages agree ("2,000 gp and an extra 200 gp for each level up to 120"): Norf rev
318113, Edala rev 317946, Humphrey rev 303374, Eremo rev 317819, Pydar rev 318157
("cost varies"). Kawill (rev 318097) gives the first half of the spark for free, as in
7.72, so his script is unchanged.

For each blesser, the input is its 8.60 overlay script when there is one (Eremo's is
written by tools/npc-trades-860/build_npc_trades_860.py: run that first), else the 7.72
script. The 7.72 offers set a fixed price (10,000; 9,000 with the egg); here the price is
a dialogue expression of the level and the offer quotes it with %P. The 7.72 wording
stays: the 2010 wiki has no transcript of these offers.

Usage: build_blessings_860.py [--repo DIR]
"""
import argparse
import re
from pathlib import Path

BLESSERS = ('norf', 'edala', 'humphrey', 'eremo', 'pydar')

HEADER = ('-- 8.41 blessing price by level written by '
          'tools/npc-blessings-860/build_blessings_860.py (TibiaWiki Blessings rev 317823).\n')

HELPER = '''\
-- 8.41 (TibiaWiki "Blessings" rev 317823): `low` up to level 30, `perLevel` * (level - 20)
-- from 31 to 119, `high` from level 120. Comparisons are 1 or 0.
local function blessingPrice(perLevel, low, high)
	local function cmp(op, n)
		return { binary = { op = op, lhs = "level", rhs = n } }
	end
	local function mul(a, b)
		return { binary = { op = "*", lhs = a, rhs = b } }
	end
	local function add(a, b)
		return { binary = { op = "+", lhs = a, rhs = b } }
	end
	local scaled = mul(perLevel, { binary = { op = "-", lhs = "level", rhs = 20 } })
	return add(mul(low, cmp("<=", 30)), add(mul(high, cmp(">=", 120)), mul(scaled, mul(cmp(">", 30), cmp("<", 120)))))
end
'''

# (fixed 7.72 price, the text it is quoted as, Lua price expression)
PRICES = (
    (10000, '10.000', 'blessingPrice(200, 2000, 20000)'),
    (9000, '9.000', 'blessingPrice(180, 1800, 18000)'),
)


def rewrite(src: str) -> str:
    if 'blessingPrice(' in src:
        return src
    out, n = src, 0
    for fixed, quoted, expr in PRICES:
        # say "... 10.000 gold ..." directly followed by set price 10000
        pat = re.compile(
            r'(\{ say = "[^"\n]*?)' + re.escape(quoted) + r'( gold[^"\n]*" \},\n)(\t+)'
            r'\{ set = \{ var = "price", value = ' + str(fixed) + r' \} \},\n')
        out, k = pat.subn(
            lambda m: (f'{{ set = {{ var = "price", value = {expr} }} }},\n{m.group(3)}'
                       f'{m.group(1)}%P{m.group(2)}'),
            out)
        n += k
    if n == 0:
        raise SystemExit('no blessing offer found')
    # after the header comments, before `local npc = NpcType(...)`
    head, sep, rest = out.partition('\nlocal npc = ')
    return HEADER + head + '\n' + HELPER + sep + rest


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--repo', type=Path, default=Path(__file__).resolve().parents[2])
    args = ap.parse_args()
    base = args.repo / 'data/npc/scripts'
    overlay = args.repo / 'data/versions/860/npc/scripts'
    for name in BLESSERS:
        src_path = overlay / f'{name}.lua'
        if not src_path.exists():
            src_path = base / f'{name}.lua'
        out = rewrite(src_path.read_text())
        (overlay / f'{name}.lua').write_text(out)
        print(f'{name}: {src_path.relative_to(args.repo)} -> 860 overlay')


if __name__ == '__main__':
    main()
