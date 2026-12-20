#!/usr/bin/env python3
"""Build data/items/860/items.ron from the 8.0 catalog and the real 8.60 client.

The map, scripts and catalogs use 7.72/8.0 client ids. CipSoft renumbered part of the
id space before 8.60: about 730 old ground variants were deleted and their slots reused
(8.60 id 102 is a flower, 236 a potion), and some types moved. The real 8.60 client only
knows its own ids, so every type whose 8.60 id differs gets `disguise: <8.60 id>` (the
catalog's "send the client this type" field). Flags that decide the item count byte
(stackable, liquid container, splash) are set from the 8.60 Tibia.dat; the only change
is that runes stack in 8.60.

Matching, most reliable first:
  1. identity: the same id has identical sprites in the source and 8.60 clients
  2. sprite: another 8.60 id has identical sprites (same thing kind)
  3. vote: a type with the same name and kind that matched in 1-2 decides
  4. partial: at least half the sprites are shared and the 8.60 name agrees
  5. name: the 8.60 items.xml has that name for the same kind
  6. fallback: same id if the kind agrees, else 8.60 dirt (ground) or the first id of the kind

Kind = (ground, container, stackable, liquid container, splash): the flags that change
the wire format or the game rules.

Usage:
  build_items_860.py --tibia772 DIR --tibia792x DIR --tibia800 DIR --tibia860 DIR \
                     --items-xml-860 FILE [--repo DIR]

Each DIR holds Tibia.dat and Tibia.spr. 792x is the extended dat whose ids the 8.0 catalog
uses (the Sabrehaven 8.0 OTClient `things/792`). items-xml-860 is an items.xml keyed by
8.60 client ids (names only, used for steps 3-5).
"""
import argparse
import hashlib
import html
import json
import re
import struct
from collections import Counter
from pathlib import Path

# Flag argument sizes per dat format (flags without an entry take no bytes).
ARGS_860 = {0: 2, 8: 2, 9: 2, 21: 4, 24: 4, 25: 2, 28: 2, 29: 2, 32: 2}
ARGS_755 = dict(ARGS_860)  # 7.55-7.72: same layout, flag 23 is floor change
ARGS_780 = {0: 2, 9: 2, 10: 2, 22: 4, 25: 4, 26: 2, 29: 2, 30: 2, 33: 2}  # 7.80-8.54: 8 = charges
KEY = (0, 4, 5, 10, 11)  # ground, container, stackable, liquid container, splash (8.60 numbers)
DAT_ITEMS_860 = 11703


def spr_hashes(path):
    d = path.read_bytes()
    n = struct.unpack_from('<H', d, 4)[0]
    out = [None]
    for i in range(n):
        off = struct.unpack_from('<I', d, 6 + 4 * i)[0]
        if off == 0:
            out.append('0')
            continue
        size = struct.unpack_from('<H', d, off + 3)[0]
        out.append(hashlib.md5(d[off + 5:off + 5 + size]).hexdigest()[:16])
    return out


def read_items(folder, args, max_flag, norm=None):
    """id -> (normalised flags, whole-thing signature, sprite hashes)."""
    hs = spr_hashes(folder / 'Tibia.spr')
    d = (folder / 'Tibia.dat').read_bytes()
    count = struct.unpack_from('<H', d, 4)[0]
    off = 12
    out = {}
    for cid in range(100, count + 1):
        flags = []
        while True:
            f = d[off]
            off += 1
            if f == 0xFF:
                break
            if f > max_flag:
                raise ValueError(f'{folder}: unknown flag {f} on {cid}')
            flags.append(f)
            off += args.get(f, 0)
        w, h = d[off], d[off + 1]
        off += 2
        if w > 1 or h > 1:
            off += 1
        layers, px, py, pz, frames = d[off:off + 5]
        off += 5
        n = w * h * layers * px * py * pz * frames
        sprites = struct.unpack_from(f'<{n}H', d, off)
        off += 2 * n
        sh = [hs[s] if s < len(hs) else 'x' for s in sprites]
        sig = hashlib.md5(json.dumps([[w, h, layers, px, py, pz, frames], sh]).encode()).hexdigest()
        fl = set(norm(flags) if norm else flags)
        out[cid] = (fl, sig, [x for x, s in zip(sh, sprites) if s])
    return out


def norm_780(flags):
    return [f - 1 if f > 8 else f for f in flags if f != 8]


def key(flags):
    return tuple(k in flags for k in KEY)


def main():
    ap = argparse.ArgumentParser()
    for name in ('tibia772', 'tibia792x', 'tibia800', 'tibia860'):
        ap.add_argument(f'--{name}', type=Path, required=True)
    ap.add_argument('--items-xml-860', type=Path, required=True)
    ap.add_argument('--repo', type=Path, default=Path(__file__).resolve().parents[2])
    a = ap.parse_args()

    s772 = read_items(a.tibia772, ARGS_755, 31)
    s792 = read_items(a.tibia792x, ARGS_780, 33, norm_780)
    s800 = read_items(a.tibia800, ARGS_780, 33, norm_780)
    t860 = read_items(a.tibia860, ARGS_860, 32)

    src_ron = (a.repo / 'data/items/800/items.ron').read_text()
    cat = {int(i): n.lower().strip()
           for i, n in re.findall(r'Item\(id: (\d+), name: "((?:[^"\\]|\\.)*)"', src_ron)}
    src = dict(s772)
    for c, v in s792.items():
        src.setdefault(c, v)

    def ckey(c):
        return key(src[c][0]) if c in src else None

    names = {}
    xml = a.items_xml_860.read_text(encoding='utf-8', errors='replace')
    for m in re.finditer(r'<item\s+([^>]*)>', xml):
        at = dict(re.findall(r'(\w+)="([^"]*)"', m.group(1)))
        n = html.unescape(at.get('name', '')).lower().strip()
        if 'id' in at:
            ids = [int(at['id'])]
        elif 'fromid' in at:
            ids = range(int(at['fromid']), int(at['toid']) + 1)
        else:
            ids = []
        for i in ids:
            if i in t860:
                names.setdefault(n, []).append(i)

    by_sig = {}
    for i, v in t860.items():
        by_sig.setdefault(v[1], []).append(i)
    res, how = {}, {}
    for c in cat:  # 1 + 2
        if c < 100:
            continue
        sigs = [d[c][1] for d in (s772, s792, s800) if c in d]
        if c in t860 and t860[c][1] in sigs:
            res[c], how[c] = c, 'identity'
            continue
        cands = sorted({i for s in sigs for i in by_sig.get(s, [])
                        if ckey(c) is None or key(t860[i][0]) == ckey(c)})
        if cands:
            res[c], how[c] = min(cands, key=lambda i: abs(i - c)), 'sprite'
    vote = {}
    for c, t in res.items():  # 3
        if c in src:
            vote.setdefault((cat[c], ckey(c)), Counter())[t] += 1
    for c in cat:
        if c >= 100 and c not in res and c in src and (cat[c], ckey(c)) in vote:
            res[c], how[c] = vote[(cat[c], ckey(c))].most_common(1)[0][0], 'vote'
    idx = {}
    for i, v in t860.items():
        for s in set(v[2]):
            idx.setdefault(s, set()).add(i)
    for c in cat:  # 4
        if c < 100 or c in res or c not in src:
            continue
        hs = set(src[c][2]) - {'0'}
        sc = Counter(i for s in hs for i in idx.get(s, ()) if key(t860[i][0]) == ckey(c))
        if not sc:
            continue
        best = max(sc.values())
        pick = min((i for i in sc if sc[i] == best), key=lambda i: abs(i - c))
        if best * 2 >= len(hs) and not (cat[c] in names and pick not in names[cat[c]]):
            res[c], how[c] = pick, 'partial'
    for c in cat:  # 5
        if c < 100 or c in res:
            continue
        cands = [i for i in names.get(cat[c], []) if ckey(c) is None or key(t860[i][0]) == ckey(c)]
        if cands:
            res[c], how[c] = min(cands, key=lambda i: abs(i - c)), 'name'
    first_of = {}
    for i in sorted(t860):
        first_of.setdefault(key(t860[i][0]), i)
    for c in cat:  # 6
        if c < 100 or c in res:
            continue
        k = ckey(c) or (False,) * 5
        if c in t860 and key(t860[c][0]) == k:
            res[c], how[c] = c, 'identity-kind'
        elif k[0]:
            res[c], how[c] = 103, 'ground-fallback'  # 8.60 "dirt"
        else:
            res[c], how[c] = first_of[k], 'first-of-kind'
    print('matching:', dict(Counter(how.values())))

    # Write the catalog: 8.0 rows + disguise + the 8.60 stackable flag.
    head, _, rest = src_ron.partition('\n        Item(id: ')
    parts = re.split(r'\n        (?=Item\(id: )', '        Item(id: ' + rest)
    stats = Counter()
    out = []
    name_re = r'(Item\(id: \d+, name: "(?:[^"\\]|\\.)*",)'
    for e in parts:
        c = int(re.match(r'\s*Item\(id: (\d+),', e).group(1))
        if c < 100:
            out.append(e)
            continue
        flm = re.search(r'flags: \[([^\]]*)\]', e)
        fl = [x.strip() for x in flm.group(1).split(',')] if flm else []
        g = re.search(r'group: (\w+)', e)
        g = g.group(1) if g else None
        cat_kind = ('Stackable' in fl, g == 'Fluid', g == 'Splash')
        t = res[c]
        dk = lambda i: (5 in t860[i][0], 10 in t860[i][0], 11 in t860[i][0])  # noqa: E731
        if dk(t) != cat_kind and c in t860 and dk(c) == cat_kind:
            t = c
            stats['kind-identity'] += 1
        d = t860[t][0]
        assert t <= DAT_ITEMS_860
        assert (10 in d) == (g == 'Fluid') and (11 in d) == (g == 'Splash'), (c, g, sorted(d))
        if (5 in d) != ('Stackable' in fl):
            stats['stackable added' if 5 in d else 'stackable removed'] += 1
            fl = [x for x in fl if x != 'Stackable'] + (['Stackable'] if 5 in d else [])
            new = 'flags: [' + ', '.join(fl) + ']'
            if flm:
                e = e[:flm.start()] + new + e[flm.end():]
            else:
                e = re.sub(name_re, lambda x: x.group(1) + '\n            ' + new + ',', e, count=1)
        if t != c:
            stats['disguise'] += 1
            e = re.sub(name_re, lambda x: x.group(1) + f'\n            disguise: {t},', e, count=1)
        out.append(e)
    dst = a.repo / 'data/items/860/items.ron'
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_text(head + '\n' + '\n        '.join(out))
    print('written', dst, dict(stats))


if __name__ == '__main__':
    main()
