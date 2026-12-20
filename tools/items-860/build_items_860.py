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
  2. otb: the TFS server id of the 7.72 type (7.72 items.otb) has this 8.60 client id in
     the TFS 8.60 items.otb (same thing kind)
  3. sprite: another 8.60 id has identical sprites (same thing kind)
  4. vote: a type with the same name and kind that matched in 1-3 decides
  5. partial: at least half the sprites are shared and the 8.60 name agrees
  6. name: the 8.60 items.xml has that name for the same kind
  7. fallback: same id if the kind agrees, else 8.60 dirt (ground) or the first id of the kind

Then every 8.60 type that no row sends and that the TFS 8.60 datapack names is added as a
new row: catalog id = the 8.60 id when no 8.0 row uses it, else 20000 + the 8.60 id. Its
server flags (group, solid, pickupable, top order, speed, light) come from the TFS 8.60
items.otb, its attributes from the TFS 8.60 items.xml; ids inside attributes (decayTo,
rotateTo, transformEquipTo, ...) are TFS server ids and are turned into catalog ids. A TFS
type that already existed in 7.72 (it is in the 7.72 items.otb) is not added again.

Kind = (ground, container, stackable, liquid container, splash): the flags that change
the wire format or the game rules.

Usage:
  build_items_860.py --tibia772 DIR --tibia792x DIR --tibia800 DIR --tibia860 DIR \
                     --items-xml-860 FILE --otb-772 FILE --tfs-860 DIR [--repo DIR]

Each DIR holds Tibia.dat and Tibia.spr. 792x is the extended dat whose ids the 8.0 catalog
uses (the Sabrehaven 8.0 OTClient `things/792`). items-xml-860 is an items.xml keyed by
8.60 client ids (names only, used for steps 4-6). otb-772 is the 7.72 items.otb this
repository used before the client-id catalog (`git show 0455e5c3:data/items/items.otb`).
tfs-860 holds the TFS 8.60 items.otb ("OTB 3.20.20-8.60") and items.xml, as shipped in
Remere's Map Editor `data/860`.
"""
import argparse
import hashlib
import html
import json
import re
import struct
import xml.etree.ElementTree as ET
from collections import Counter
from pathlib import Path

# Flag argument sizes per dat format (flags without an entry take no bytes).
ARGS_860 = {0: 2, 8: 2, 9: 2, 21: 4, 24: 4, 25: 2, 28: 2, 29: 2, 32: 2}
ARGS_755 = dict(ARGS_860)  # 7.55-7.72: same layout, flag 23 is floor change
ARGS_780 = {0: 2, 9: 2, 10: 2, 22: 4, 25: 4, 26: 2, 29: 2, 30: 2, 33: 2}  # 7.80-8.54: 8 = charges
KEY = (0, 4, 5, 10, 11)  # ground, container, stackable, liquid container, splash (8.60 numbers)
DAT_ITEMS_860 = 11703
NEW_ID_BASE = 20000  # catalog id of an 8.60-only type whose 8.60 id an 8.0 row already uses

# items.otb (itemloader.h): group and flag bits.
OTB_GROUP = {1: 'Ground', 2: 'Container', 11: 'Splash', 12: 'Fluid'}
OTB_GROUP_DEPRECATED = 14
OTB_FLAGS = [(0, 'BlockSolid'), (1, 'BlockProjectile'), (2, 'BlockPathFind'), (3, 'HasHeight'),
             (4, 'Useable'), (5, 'Pickupable'), (6, 'Moveable'), (13, 'AlwaysOnTop'),
             (14, 'Readable'), (15, 'Rotatable'), (16, 'Hangable'), (17, 'Vertical'),
             (18, 'Horizontal')]
OTB_ALLOW_DIST_READ = 20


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


def read_otb(path):
    """TFS items.otb: server id -> {group, flags, cid, speed, light, top}."""
    d = path.read_bytes()
    i, stack, nodes = 4, [], []
    while i < len(d):
        b = d[i]
        if b == 0xFE:
            n = {'data': bytearray(), 'depth': len(stack)}
            stack.append(n)
            nodes.append(n)
        elif b == 0xFF:
            stack.pop()
        else:
            if b == 0xFD:
                i += 1
                b = d[i]
            stack[-1]['data'].append(b)
        i += 1
    out = {}
    for n in nodes:
        if n['depth'] != 1:
            continue
        x = bytes(n['data'])
        e = {'group': x[0], 'flags': struct.unpack_from('<I', x, 1)[0]}
        j = 5
        while j + 3 <= len(x):
            attr, ln = x[j], struct.unpack_from('<H', x, j + 1)[0]
            v = x[j + 3:j + 3 + ln]
            j += 3 + ln
            if attr == 0x10:
                e['sid'] = struct.unpack('<H', v[:2])[0]
            elif attr == 0x11:
                e['cid'] = struct.unpack('<H', v[:2])[0]
            elif attr == 0x14:
                e['speed'] = struct.unpack('<H', v[:2])[0]
            elif attr == 0x2A:
                e['light'] = struct.unpack('<HH', v[:4])
            elif attr == 0x2B:
                e['top'] = v[0]
        if 'sid' in e:
            out[e['sid']] = e
    return out


def read_items_xml(path):
    """TFS items.xml: server id -> (name, article, plural, [(key, value)]); sub-attributes
    are flattened to `parent.key`."""
    out = {}
    for it in ET.parse(path).getroot().iter('item'):
        at = it.attrib
        if 'id' in at:
            ids = [int(at['id'])]
        else:
            ids = range(int(at['fromid']), int(at['toid']) + 1)
        attrs = []

        def walk(node, prefix=''):
            for a in node.findall('attribute'):
                k = a.get('key', '').lower()
                attrs.append((prefix + k, a.get('value', '')))
                walk(a, prefix + k + '.')
        walk(it)
        for i in ids:
            out[i] = (at.get('name', ''), at.get('article', ''), at.get('plural', ''), attrs)
    return out


def ron_str(v):
    return '"' + v.replace('\\', '\\\\').replace('"', '\\"').replace('\n', '\\n') + '"'


def key(flags):
    return tuple(k in flags for k in KEY)


def main():
    ap = argparse.ArgumentParser()
    for name in ('tibia772', 'tibia792x', 'tibia800', 'tibia860'):
        ap.add_argument(f'--{name}', type=Path, required=True)
    ap.add_argument('--items-xml-860', type=Path, required=True)
    ap.add_argument('--otb-772', type=Path, required=True)
    ap.add_argument('--tfs-860', type=Path, required=True)
    ap.add_argument('--stats-log', type=Path, help='write the 8.60 stat changes here')
    ap.add_argument('--wiki-2010', type=Path,
                    help='TibiaWiki pages as of 8.60 (fetch_wiki_2010.py); their values win')
    ap.add_argument('--repo', type=Path, default=Path(__file__).resolve().parents[2])
    a = ap.parse_args()

    s772 = read_items(a.tibia772, ARGS_755, 31)
    s792 = read_items(a.tibia792x, ARGS_780, 33, norm_780)
    s800 = read_items(a.tibia800, ARGS_780, 33, norm_780)
    t860 = read_items(a.tibia860, ARGS_860, 32)
    otb772 = read_otb(a.otb_772)
    otb860 = read_otb(a.tfs_860 / 'items.otb')
    xml860 = read_items_xml(a.tfs_860 / 'items.xml')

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

    srv_of_772 = {}
    for sid, e in otb772.items():
        if 'cid' in e:
            srv_of_772.setdefault(e['cid'], []).append(sid)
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
        servers = srv_of_772.get(c, [])
        if len(servers) == 1:
            t = otb860.get(servers[0], {}).get('cid')
            if t in t860 and (ckey(c) is None or key(t860[t][0]) == ckey(c)):
                res[c], how[c] = t, 'otb'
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
    # 8.60 id -> the catalog id that owns it on the way in (as `ItemDatabase::from_ron_str`):
    # a row sent as itself, else the lowest catalog id disguised as it.
    log = []
    out = overlay_860(out, otb772, otb860, xml860, stats, log)
    wire = []  # (catalog id, 8.60 id)
    for e in out:
        c = int(re.match(r'\s*Item\(id: (\d+),', e).group(1))
        dg = re.search(r'disguise: (\d+)', e)
        wire.append((c, int(dg.group(1)) if dg else c))
    sent = {t: c for c, t in wire if c == t}
    for c, t in sorted(wire):
        sent.setdefault(t, c)
    new = new_rows(t860, otb772, otb860, xml860, cat, sent, stats)
    rows = {int(re.match(r'\s*Item\(id: (\d+),', e).group(1)): e for e in out}
    last = max(rows)
    rows[last], footer = rows[last].split('\n    ],', 1)
    assert not set(rows) & set(new)
    rows.update(new)
    if a.wiki_2010:
        wiki = read_wiki_2010(a.wiki_2010)
        # Names changed after 8.60 (8.61: beholder -> bonelord; later: daramanian ->
        # daramian). When the 8.60 page has the 7.72/8.0 name, that name stays; an 8.60
        # type renamed by the beholder -> bonelord change gets its 8.60 name back.
        name_8_0 = {int(i): n for i, n in
                    re.findall(r'Item\(id: (\d+), name: "((?:[^"\\]|\\.)*)"', src_ron)}
        then_names = wiki.pop('', {})
        for i, e in rows.items():
            cur = re.match(r'\s*Item\(id: \d+, name: "((?:[^"\\]|\\.)*)"', e).group(1)
            was = then_names.get(cur.lower())
            if not was:
                continue
            back = None
            if i in name_8_0 and bare(name_8_0[i]) == bare(was):
                back = name_8_0[i]
            elif cur.lower().replace('bonelord', 'beholder') == was:
                back = cur.replace('bonelord', 'beholder')
            if back and back != cur:
                rows[i] = e.replace(f'name: {ron_str(cur)},', f'name: {ron_str(back)},', 1)
                stats['wiki: 8.60 name kept'] += 1
                log.append((e, rows[i]))
        ambiguous = wiki_ambiguous(rows)
        for i, e in rows.items():
            name = re.match(r'\s*Item\(id: \d+, name: "((?:[^"\\]|\\.)*)"', e).group(1).lower()
            new_e = apply_wiki(e, wiki, ambiguous.get(name, set()), stats)
            if new_e != e:
                stats['wiki: rows'] += 1
                log.append((e, new_e))
                rows[i] = new_e
    for i in rows:
        rows[i] = apply_fixes(rows[i], stats)
    if a.stats_log:
        a.stats_log.write_text(''.join(f'--- {b.strip()}\n+++ {e.strip()}\n\n' for b, e in log))
    dst = a.repo / 'data/items/860/items.ron'
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_text(head + '\n' + '\n        '.join(rows[i] for i in sorted(rows))
                   + '\n    ],' + footer)
    print('written', dst, dict(stats))


def new_rows(t860, otb772, otb860, xml860, cat, sent, stats):
    """Rows for the 8.60 types no catalog row sends, from the TFS 8.60 datapack."""
    covered = {sid for sid, e in otb772.items() if e.get('cid') in cat}
    srv_of = {}
    for sid, e in sorted(otb860.items()):
        if 'cid' in e:
            srv_of.setdefault(e['cid'], []).append(sid)
    pick = {}  # 8.60 id -> TFS server id
    for t in sorted(t860):
        if t in sent:
            continue
        if not t860[t][2]:
            stats['new: no sprites'] += 1
            continue
        servers = [sid for sid in srv_of.get(t, [])
                   if xml860.get(sid, ('',))[0] and sid not in covered
                   and otb860[sid]['group'] != OTB_GROUP_DEPRECATED]
        if not servers:
            stats['new: no TFS row' if not any(sid in covered for sid in srv_of.get(t, []))
                  else 'new: already in 7.72'] += 1
            continue
        pick[t] = servers[0]
    new_id = {t: (t if t not in cat else NEW_ID_BASE + t) for t in pick}
    # TFS server id -> catalog id, for the ids inside attributes.
    srv2cat = {sid: e['cid'] for sid, e in otb772.items() if e.get('cid') in cat}
    for t, sid in pick.items():
        srv2cat[sid] = new_id[t]
    for sid, e in otb860.items():
        if sid not in srv2cat and e.get('cid') in sent:
            srv2cat[sid] = sent[e['cid']]

    def ref(v):
        n = int(v)
        if n == 0:
            return 0
        if n not in srv2cat:
            stats['new: dropped id attribute'] += 1
        return srv2cat.get(n)

    out = {}
    for t, sid in pick.items():
        o, (name, article, plural, attrs) = otb860[sid], xml860[sid]
        dflags = t860[t][0]
        lines = []
        group = OTB_GROUP.get(o['group'])
        if 10 in dflags:
            group = 'Fluid'
        elif 11 in dflags:
            group = 'Splash'
        elif group in ('Fluid', 'Splash'):
            group = None
        if any(k == 'type' and v.lower() == 'container' for k, v in attrs):
            group = 'Container'
        flags = [n for b, n in OTB_FLAGS if o['flags'] >> b & 1]
        if 5 in dflags:
            flags.insert(flags.index('AlwaysOnTop') if 'AlwaysOnTop' in flags else len(flags),
                         'Stackable')
        if 21 in dflags:
            flags.append('Light')
        if article:
            lines.append(f'article: {ron_str(article)}')
        if plural:
            lines.append(f'plural: {ron_str(plural)}')
        if new_id[t] != t:
            lines.append(f'disguise: {t}')
        if group:
            lines.append(f'group: {group}')
        if flags:
            lines.append('flags: [' + ', '.join(flags) + ']')
        if group == 'Ground':
            lines.append(f"speed: {o.get('speed', 0)}")
        light = o.get('light', (0, 0))
        if light != (0, 0):
            lines += [f'light_level: {light[0]}', f'light_color: {light[1]}']
        if 'AlwaysOnTop' in flags and 'top' in o:
            lines.append(f"always_on_top_order: {o['top']}")
        if o['flags'] >> OTB_ALLOW_DIST_READ & 1 and not any(k == 'allowdistread' for k, _ in attrs):
            lines.append('allow_dist_read: true')
        lines += xml_fields(attrs, ref, stats)
        stats['new'] += 1
        out[new_id[t]] = (f'Item(id: {new_id[t]}, name: {ron_str(name)},'
                          + ''.join(f'\n            {x},' for x in lines) + '\n        ),')
    return out


XML_INT = {'weight': 'weight', 'duration': 'duration', 'containersize': 'container_size',
           'defense': 'defense', 'attack': 'attack', 'armor': 'armor', 'charges': 'charges',
           'extradef': 'extra_defense', 'maxtextlen': 'max_text_len', 'leveldoor': 'level_door',
           'magiclevelpoints': 'magic_points', 'range': 'range',
           'hitchance': 'hit_chance', 'maxhitchance': 'max_hit_chance',
           'skillshield': 'skill_shield', 'skilldist': 'skill_dist', 'skillaxe': 'skill_axe',
           'skillclub': 'skill_club', 'skillsword': 'skill_sword', 'healthgain': 'health_gain',
           'healthticks': 'health_ticks', 'managain': 'mana_gain', 'manaticks': 'mana_ticks',
           'fieldabsorbpercentfire': 'field_absorb_percent_fire'}
XML_REF = {'decayto': 'decay_to', 'rotateto': 'rotate_to', 'malesleeper': 'male_sleeper',
           'femalesleeper': 'female_sleeper', 'writeonceitemid': 'write_once_item_id',
           'transformequipto': 'transform_equip_to',
           'transformdeequipto': 'transform_deequip_to', 'destroyto': 'destroy_to'}
XML_BOOL = {'blockprojectile': 'block_projectile', 'showcharges': 'show_charges',
            'writeable': 'writeable', 'showcount': 'show_count',
            'allowpickupable': 'allow_pickupable', 'pickupable': 'allow_pickupable',
            'showattributes': 'show_attributes', 'showduration': 'show_duration',
            'allowdistread': 'allow_dist_read', 'stopduration': 'stop_duration',
            'readable': 'readable', 'suppressdrown': 'suppress_drown', 'walkstack': 'walk_stack'}
XML_ENUM = {'type': 'type', 'corpsetype': 'corpse_type', 'weapontype': 'weapon_type',
            'fluidsource': 'fluid_source', 'effect': 'effect', 'shoottype': 'shoot_type',
            'ammotype': 'ammo_type', 'partnerdirection': 'partner_direction'}
SLOT_KINDS = {'head', 'body', 'legs', 'feet', 'necklace', 'ring', 'backpack'}
FLOOR = {'southalt': 'SouthAlt', 'eastalt': 'EastAlt'}


def xml_fields(attrs, ref, stats):
    a = dict(attrs)
    lines = []
    for k, v in attrs:
        if k in XML_INT:
            lines.append(f'{XML_INT[k]}: {int(v)}')
        elif k == 'speed':
            # TFS counts speed points; the catalog counts levels (2 points), like the client's
            # "speed +10".
            lines.append(f'bonus_speed: {int(v) // 2}')
        elif k in XML_REF:
            n = ref(v)
            if n is not None:
                lines.append(f'{XML_REF[k]}: {n}')
        elif k in XML_BOOL:
            lines.append(f"{XML_BOOL[k]}: {'true' if v.lower() in ('1', 'true', 'yes') else 'false'}")
        elif k in XML_ENUM:
            lines.append(f'{XML_ENUM[k]}: {v.lower().capitalize()}')
        elif k == 'description':
            lines.append(f'description: {ron_str(v)}')
        elif k == 'slottype':
            v = v.lower()
            lines.append(f'slot_type: {v.capitalize() if v in SLOT_KINDS else ron_str(v)}')
        elif k == 'floorchange':
            lines.append(f"floor_change: {FLOOR.get(v.lower(), v.lower().capitalize())}")
        elif k.startswith('absorbpercent'):
            pass  # all at once below
        elif k.startswith('element'):
            lines.append(f"element: Element(kind: {k[len('element'):].capitalize()}, damage: {int(v)})")
        elif k == 'field':
            # TFS ticks of `damage` x `count`; the engine keeps the 7.72 total (`cycles`).
            init, dmg = int(a.get('field.initdamage', 0)), int(a.get('field.damage', 0))
            cycles = dmg if v.lower() == 'poison' else dmg * max(int(a.get('field.count', 1)), 1)
            lines.append(f'field: Field(kind: {v.lower().capitalize()}, init_damage: {init}, '
                         f'cycles: {cycles})')
        elif k.startswith('field.') or k == 'durationmax':
            pass
        elif k == 'durationmin':
            lines.append(f'duration: {int(v)}')  # the engine has one duration
        else:
            stats[f'new: unsupported {k}'] += 1
    return lines + [f'{f}: {n}' for f, n in absorb_fields(attrs)]


# TFS 8.60 `absorbPercentMagic` covers every magic element; the catalog's
# `absorb_percent_magic` keeps the 7.72 meaning (energy, fire, poison), so it is spelled out.
ABSORB_MAGIC = ('energy', 'fire', 'earth', 'ice', 'holy', 'death')
ABSORB_ORDER = ('physical', 'energy', 'fire', 'earth', 'ice', 'holy', 'death', 'life_drain',
                'mana_drain', 'drown')


def absorb_fields(attrs):
    total = Counter()
    for k, v in attrs:
        if not k.startswith('absorbpercent'):
            continue
        what = k[len('absorbpercent'):].replace('drain', '_drain')
        for e in (ABSORB_MAGIC if what == 'magic' else (what,)):
            total[e] += int(v)
    return [(f'absorb_percent_{e}', total[e]) for e in ABSORB_ORDER if total[e]]


# 8.1 rebalance: what the overlay takes from TFS 8.60 for weapons and equipment that
# already existed in 7.72. Weight, decay, charges, regeneration and speed keep the 7.72
# values (TFS uses its own units or approximations there).
OVERLAY_INT = {'attack': 'attack', 'defense': 'defense', 'extradef': 'extra_defense',
               'armor': 'armor', 'magiclevelpoints': 'magic_points',
               'skillsword': 'skill_sword', 'skillaxe': 'skill_axe', 'skillclub': 'skill_club',
               'skilldist': 'skill_dist', 'skillshield': 'skill_shield',
               'skillfist': 'skill_fist'}
EQUIPMENT = ('weapon_type:', 'slot_type:', 'armor:', 'attack:', 'defense:')


def set_field(e, field, value):
    line = f'\n            {field}: {value},'
    pat = re.compile(r'\n            ' + field + r': [^\n]*,')
    if pat.search(e):
        return pat.sub(lambda _: line, e, count=1)
    i = e.index('\n        ),')
    return e[:i] + line + e[i:]


def bare(name):
    name = name.lower().strip()
    return name[4:] if name.startswith('the ') else name


def overlay_860(out, otb772, otb860, xml860, stats, log):
    srv = {}
    for sid, e in otb772.items():
        if 'cid' in e:
            srv.setdefault(e['cid'], []).append(sid)
    srv_by_wire = {}  # 8.60 id -> named TFS server ids
    for sid, e in sorted(otb860.items()):
        if 'cid' in e and xml860.get(sid, ('',))[0]:
            srv_by_wire.setdefault(e['cid'], []).append(sid)
    res = []
    for e in out:
        c = int(re.match(r'\s*Item\(id: (\d+),', e).group(1))
        dg = re.search(r'disguise: (\d+)', e)
        # The 7.72 type's TFS server id; a 7.8-8.0 type (not in the 7.72 items.otb) is
        # found through the 8.60 id it is sent as.
        sids = srv.get(c, [])
        if len(sids) != 1:
            # Only a type of the same name: quest items share a look ("Ron the Ripper's
            # sabre" is sent as the sabre).
            row_name = bare(re.match(r'\s*Item\(id: \d+, name: "((?:[^"\\]|\\.)*)"', e).group(1))
            sids = [sid for sid in srv_by_wire.get(int(dg.group(1)) if dg else c, [])
                    if bare(xml860[sid][0]) == row_name][:1]
        if len(sids) != 1 or sids[0] not in xml860 or not any(f in e for f in EQUIPMENT):
            res.append(e)
            continue
        name, article, _, attrs = xml860[sids[0]]
        name = re.sub(r' \([^)]*\)$', '', name)  # map-editor labels: "life ring (faster regeneration)"
        a = dict(attrs)
        before = e
        old = re.match(r'\s*Item\(id: \d+, name: ("(?:[^"\\]|\\.)*")', e).group(1)
        if name and old.lower() != ron_str(name).lower():
            e = e.replace(f'name: {old},', f'name: {ron_str(name)},', 1)
            if article:
                e = set_field(e, 'article', ron_str(article))
            stats['8.60 stats: renamed'] += 1
        melee = re.search(r'weapon_type: (Sword|Axe|Club)', e)
        for k, f in OVERLAY_INT.items():
            if k in ('attack', 'defense') and not melee:
                continue  # distance and ammo keep the 7.72 values the 7.72 formulas expect
            if k not in a or int(a[k]) == 0 and not re.search(r'\n            ' + f + ':', e):
                continue
            if not re.search(r'\n            ' + f + r': ' + str(int(a[k])) + ',', e):
                e = set_field(e, f, int(a[k]))
                stats[f'8.60 stats: {f}'] += 1
        for k, v in attrs:
            if k.startswith('element'):
                e = set_field(e, 'element',
                              f'Element(kind: {k[len("element"):].capitalize()}, damage: {int(v)})')
                stats['8.60 stats: element'] += 1
        absorbs = absorb_fields(attrs)
        if absorbs:
            kept = re.sub(r'\n            absorb_percent_\w+: [^\n]*,', '', e)
            new = kept
            for f, n in absorbs:
                new = set_field(new, f, n)
            if sorted(re.findall(r'absorb_percent_\w+: -?\d+', new)) != \
                    sorted(re.findall(r'absorb_percent_\w+: -?\d+', e)):
                stats['8.60 stats: absorbs'] += 1
                e = new
        if a.get('weapontype', '').lower() == 'distance' and 'ammotype' not in a \
                and 'range' in a and not re.search(r'\n            range: ' + a['range'] + ',', e):
            e = set_field(e, 'range', int(a['range']))  # 8.1: spear 6 -> 3
            stats['8.60 stats: throw range'] += 1
        if a.get('weapontype', '').lower() == 'wand':
            for k, f in (('shoottype', 'shoot_type'), ('range', 'range')):
                if k in a:
                    v = a[k].lower().capitalize() if k == 'shoottype' else int(a[k])
                    if not re.search(r'\n            ' + f + f': {v},', e):
                        e = set_field(e, f, v)
                        stats[f'8.60 stats: wand {f}'] += 1
        if e != before:
            stats['8.60 stats: rows'] += 1
            log.append((before, e))
        res.append(e)
    return res


# TibiaWiki as of 8.60 (the last revision of each page before 8.61, 2010-08-23). TFS 8.60
# got many values wrong, so the wiki wins wherever its infobox has a plain number.
WIKI_ELEMENTS = ('fire', 'ice', 'earth', 'energy', 'death', 'holy')
WIKI_RESIST = {'physical': 'physical', 'fire': 'fire', 'ice': 'ice', 'earth': 'earth',
               'energy': 'energy', 'holy': 'holy', 'death': 'death', 'mana drain': 'mana_drain',
               'life drain': 'life_drain', 'drowning': 'drown', 'drown': 'drown'}
WIKI_SKILL = {'sword': 'skill_sword', 'axe': 'skill_axe', 'club': 'skill_club',
              'distance': 'skill_dist', 'fist': 'skill_fist'}


def parse_infobox(text):
    """Plain numbers from an item infobox: the 2010 `Infobox_Item` or today's `Infobox Object`."""
    box = {k.lower(): v.strip() for k, v in
           re.findall(r'^\s*\|\s*([A-Za-z_%]+)\s*=[ \t]*([^\n|]*)$', text, re.M)}
    v = {'name': box.get('name', '').lower().strip()}

    def num(key, out=None, conv=int):
        m = re.fullmatch(r'[+]?(-?\d+(?:\.\d+)?)', box.get(key, ''))
        if m:
            v[out or key] = conv(m.group(1))
    for key in ('attack', 'defense', 'defensemod', 'armor', 'range'):
        num(key)
    num('weight', conv=lambda x: round(float(x) * 100))
    num('atk_mod', 'atk')
    num('hit_mod', 'hit')
    num('hit_chance', 'hit')
    m = re.fullmatch(r'\+?(\d+)\s+(' + '|'.join(WIKI_ELEMENTS) + r')',
                     box.get('elementattack', '').lower())
    if m:
        v['element'] = (m.group(2), int(m.group(1)))
    for el in WIKI_ELEMENTS:
        m = re.fullmatch(r'\+?(\d+)', box.get(el + '_attack', ''))
        if m:
            v['element'] = (el, int(m.group(1)))
    resist = {}
    for what, n in re.findall(r'([a-z][a-z ]*?)\s*([+-]\d+)\s*%', box.get('resist', '').lower()):
        if what.strip() in WIKI_RESIST:
            resist[WIKI_RESIST[what.strip()]] = int(n)
    if resist:
        v['resist'] = resist
    attrib = re.sub(r'\[\[(?:[^]|]*\|)?([^]]*)\]\]', r'\1', box.get('attrib', '')).lower()
    if ' for ' not in attrib and 'by ' not in attrib:  # not a timed effect
        for pat, key in ((r'\batk\s*([+-]\d+)', 'atk'), (r'hit%\s*([+-]\d+)', 'hit'),
                         (r'magic level\s*([+-]\d+)', 'ml'),
                         (r'shielding\s*([+-]\d+)', 'skill_shield'),
                         (r'\bspeed\s*([+-]\d+)', 'speed')):
            m = re.search(pat, attrib)
            if m:
                v[key] = int(m.group(1))
        for skill, key in WIKI_SKILL.items():
            m = re.search(skill + r' fighting\s*([+-]\d+)', attrib)
            if m:
                v[key] = int(m.group(1))
    return v


def read_wiki_2010(folder):
    """item name -> (values on the 8.60 page, values on today's page)."""
    resolved = json.loads((folder / 'resolved.json').read_text())
    now = json.loads((folder / 'now.json').read_text())
    pages = {}
    for f in (folder / 'pages').glob('*.json'):
        rec = json.loads(f.read_text())
        if rec.get('text') and re.search(r'\{\{\s*Infobox[ _](Item|Wand)', rec['text']):
            pages[rec['title']] = rec['text']
    out = {}
    for name, title in resolved.items():
        if title not in pages:
            continue  # no page during 8.60
        then = parse_infobox(pages[title])
        if then.pop('name') != name.lower():
            out.setdefault('', {})[name.lower()] = parse_infobox(pages[title])['name']
            continue  # a redirect, or the page had another name in 2010
        today = parse_infobox(now.get(title) or '')
        today.pop('name')
        if then:
            out[name.lower()] = (then, today)
    return out


WIKI_FIELDS = ('weight', 'attack', 'hit_chance', 'range', 'element', 'defense', 'extra_defense',
               'armor', 'magic_points', 'bonus_speed', 'skill_shield', *WIKI_SKILL.values())


def field_value(e, field):
    m = re.search(r'\n            ' + field + r': ([^\n]*),', e)
    return m.group(1) if m else None


def apply_wiki(e, wiki, ambiguous, stats):
    """`ambiguous`: fields that differ between catalog rows of this name (left alone)."""
    name = re.match(r'\s*Item\(id: \d+, name: "((?:[^"\\]|\\.)*)"', e).group(1).lower()
    if name not in wiki:
        return e
    then, today = wiki[name]
    has = lambda f: field_value(e, f) is not None  # noqa: E731
    weapon = has('weapon_type') or has('ammo_type')
    equipment = has('slot_type') or has('armor') or weapon
    # The inactive form of a ring or boots (it transforms when worn) shows no bonus.
    inactive = has('transform_equip_to')

    def fmt(field, value):
        if field == 'element':
            return f'Element(kind: {value[0].capitalize()}, damage: {value[1]})'
        return str(value)

    def put(field, key):
        nonlocal e
        if key not in then:
            return
        if field in ambiguous:
            stats['wiki: skipped, rows of this name differ'] += 1
            return
        new, cur = fmt(field, then[key]), field_value(e, field)
        if new == cur or (cur is None and new == '0'):
            return
        if key in today and fmt(field, today[key]) == cur:
            stats['wiki: kept, the 8.60 page was corrected later'] += 1
            return
        e = set_field(e, field, new)
        stats[f'wiki: {field}'] += 1
    if 'Pickupable' in e:
        put('weight', 'weight')
    if weapon or has('attack'):
        put('attack', 'atk' if has('ammo_type') and 'attack' not in then else 'attack')
        put('hit_chance', 'hit')
        put('range', 'range')
        put('element', 'element')
    if weapon or has('defense'):
        put('defense', 'defense')
        put('extra_defense', 'defensemod')
    if equipment and (has('armor') or then.get('armor')):
        put('armor', 'armor')
    if equipment and not inactive:
        if 'resist' in then and 'absorb' not in ambiguous:
            fields = lambda x: sorted(re.findall(r'absorb_percent_\w+: -?\d+', x))  # noqa: E731
            stripped = re.sub(r'\n            absorb_percent_\w+: [^\n]*,', '', e)
            new = stripped
            for k, n in then['resist'].items():
                new = set_field(new, f'absorb_percent_{k}', n)
            today_new = stripped
            for k, n in today.get('resist', {}).items():
                today_new = set_field(today_new, f'absorb_percent_{k}', n)
            if fields(new) != fields(e):
                if 'resist' in today and fields(today_new) == fields(e):
                    stats['wiki: kept, the 8.60 page was corrected later'] += 1
                else:
                    e = new
                    stats['wiki: protection'] += 1
        for key, field in (('ml', 'magic_points'), ('speed', 'bonus_speed'),
                           ('skill_shield', 'skill_shield'), *((k, k) for k in WIKI_SKILL.values())):
            put(field, key)
    return e


def wiki_ambiguous(rows):
    """name -> fields whose value differs between the catalog rows of that name."""
    seen = {}
    for e in rows.values():
        name = re.match(r'\s*Item\(id: \d+, name: "((?:[^"\\]|\\.)*)"', e).group(1).lower()
        vals = seen.setdefault(name, {})
        for f in WIKI_FIELDS:
            vals.setdefault(f, set()).add(field_value(e, f))
        vals.setdefault('absorb', set()).add(
            tuple(sorted(re.findall(r'absorb_percent_\w+: -?\d+', e))))
    return {n: {f for f, v in vals.items() if len(v) > 1} for n, vals in seen.items()}


# 8.60 names, articles, rune words and descriptions the TFS/8.0 rows get wrong (TibiaWiki as
# of 8.60; see docs/860/SPELLS_POTIONS_860.md). Applied last.
FIXES_860 = {
    3148: {'name': 'destroy field rune'},
    3149: {'name': 'energy bomb rune', 'article': 'an'},
    3152: {'name': 'intense healing rune', 'article': 'an'},
    3153: {'name': 'cure poison rune'},
    3155: {'name': 'sudden death rune', 'rune_spell_name': 'adori gran mort'},
    3156: {'name': 'wild growth rune'},
    3158: {'name': 'icicle rune', 'article': 'an', 'rune_spell_name': 'adori frigo'},
    3160: {'name': 'ultimate healing rune', 'article': 'an'},
    3161: {'name': 'avalanche rune', 'article': 'an', 'rune_spell_name': 'adori mas frigo'},
    3164: {'name': 'energy field rune', 'article': 'an'},
    3165: {'name': 'paralyse rune'},
    3166: {'name': 'energy wall rune', 'article': 'an'},
    3172: {'name': 'poison field rune'},
    3173: {'name': 'poison bomb rune'},
    3174: {'name': 'light magic missile rune', 'rune_spell_name': 'adori min vis'},
    3175: {'name': 'stone shower rune', 'rune_spell_name': 'adori mas tera'},
    3176: {'name': 'poison wall rune'},
    3177: {'name': 'convince creature rune'},
    3178: {'name': 'chameleon rune'},
    3179: {'name': 'stalagmite rune', 'rune_spell_name': 'adori tera'},
    3180: {'name': 'magic wall rune'},
    3182: {'name': 'holy missile rune', 'rune_spell_name': 'adori san'},
    3188: {'name': 'fire field rune'},
    3189: {'name': 'fireball rune'},
    3190: {'name': 'fire wall rune'},
    3191: {'name': 'great fireball rune', 'rune_spell_name': 'adori mas flam'},
    3192: {'name': 'fire bomb rune'},
    3195: {'name': 'soulfire rune'},
    3197: {'name': 'disintegrate rune'},
    3198: {'name': 'heavy magic missile rune', 'rune_spell_name': 'adori vis'},
    3200: {'name': 'explosion rune', 'article': 'an'},
    3202: {'name': 'thunderstorm rune', 'rune_spell_name': 'adori mas vis'},
    3203: {'name': 'animate dead rune', 'article': 'an'},
    20237: {'description': 'This potion can only be consumed by sorcerers, druids and paladins of level 50 or higher.'},
    20238: {'description': 'This potion can only be consumed by sorcerers and druids of level 80 or higher.'},
    # 8.6 replaced every key ring by a jewelled backpack (the 8.60 client draws 5801 as
    # one): TibiaWiki Key Ring rev 306130, Jewelled Backpack rev 314404 (17.00 oz,
    # volume 22); the backpack slot from TFS 8.60 items.xml.
    5801: {'name': 'jewelled backpack', 'weight': 1700, 'container_size': 22,
           'slot_type': 'Backpack'},
}

# FIXES_860 fields written as bare RON values (numbers are always bare).
RAW_FIELDS = {'slot_type', 'weapon_type', 'group'}


def apply_fixes(e, stats):
    i = int(re.match(r'\s*Item\(id: (\d+),', e).group(1))
    for k, v in FIXES_860.get(i, {}).items():
        if k == 'name':
            e = re.sub(r'(Item\(id: \d+, name: )"(?:[^"\\]|\\.)*"', lambda m: m.group(1) + ron_str(v), e, count=1)
        else:
            raw = isinstance(v, int) or k in RAW_FIELDS
            e = set_field(e, k, str(v) if raw else ron_str(v))
        stats['8.60 fixes'] += 1
    return e

if __name__ == '__main__':
    main()
