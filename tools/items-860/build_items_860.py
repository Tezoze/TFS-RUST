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
           'magiclevelpoints': 'magic_points', 'range': 'range', 'speed': 'bonus_speed',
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
            lines.append(f"absorb_percent_{k[len('absorbpercent'):].replace('manadrain', 'mana_drain')}: {int(v)}")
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
    return lines


if __name__ == '__main__':
    main()
