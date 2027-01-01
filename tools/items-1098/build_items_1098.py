#!/usr/bin/env python3
"""Build the 10.98 item catalog from the 8.60 catalog and the real 10.98 client.

Reads the 8.60 catalog (tools/items-860/item_catalog.py) and writes what 10.98 changes in it to
data/versions/1098/item_changes.ron, and the list the `stack_order` test reads.

CipSoft kept the 8.60 item ids but for about fifty, whose numbers it gave to new things (5730, a
blank, became sand). A row with such an id is sent as the id that the same TFS server item has in
10.98 (`moved_ids`); every other row is sent as the same id as on 8.60. What the client decides comes from its own Tibia.dat, because a difference makes it read the rest of a packet
wrongly: the count byte (stackable, liquid container, splash), the animation byte (`Animation`,
more than one frame) and the place in a field's stack.

New types are those that no 8.60 row sends and that a source names. Sources, by what they decide:
  Tibia.dat            the flags (solid, pickupable, light, ground speed, ...)
  Canary items.xml     which type an id is, its name and the ids inside attributes. It is keyed by
                       client ids. It is a 13.x list: imbuements, wrapping and scripts are left out
  TFS 10.98 items.xml  every number that both have (weight, attack, armor, ...)
The stats of the 8.60 weapons and equipment stay: TFS 10.98 has the same ones, but for the attack
of the poison dagger, where Canary agrees with 8.60.

A new type keeps its client id as catalog id, unless an 8.60 row has that id: then it gets the
next free one from 32000.

Usage:
  build_items_1098.py --tibia1098 DIR --canary FILE --tfs-1098 DIR \
                      --tibia860 DIR --tfs-860 DIR [--repo DIR]

DIR of tfs-1098 and tfs-860 holds items.otb, that of tfs-1098 also items/items.xml (Remere's Map
Editor `data/1098` and `data/860`).
"""
import argparse
import re
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'items-860'))
import build_items_860 as build  # noqa: E402
import client_1098  # noqa: E402
import item_catalog  # noqa: E402
import stack_order  # noqa: E402

VERSION = 1098
REDRAWN = {727, 2131, 9371}  # lava, fire, violet flame: new pictures, but still the same thing
FIRST_FREE_ID = 32000
OWN_IDS = 50000  # from here on ids belong to the operator (docs/OWN_CONTENT.md)
# Tibia.dat flags of 10.98 -> the 8.60 numbers that items-860 works with.
TO_860 = {0x0A: 10, 0x0B: 11, 0x16: 21, **{i: i for i in range(6)}}
SERVER_FLAGS = [(0x0C, 'BlockSolid'), (0x0E, 'BlockProjectile'), (0x0F, 'BlockPathFind'),
                (0x1A, 'HasHeight'), (0x07, 'Useable'), (0x11, 'Pickupable')]
MORE_FLAGS = [(0x15, 'Rotatable'), (0x12, 'Hangable'), (0x13, 'Vertical'), (0x14, 'Horizontal')]
NUMBERS = set(build.XML_INT) - {'duration'}  # TFS 10.98 decides these
NOT_IN_1098 = ('imbuementslot', 'script', 'wrap', 'primarytype', 'augment', 'elementalbond',
               'mantra', 'reflect', 'upgradeclassification')


# Values the server has no use for, or knows by another name.
OTHER_NAME = {('weapontype', 'spellbook'): 'shield'}
NOT_USED = {('type', 'carpet'), ('type', 'ladder'), ('type', 'rewardchest'), ('effect', 'redspark')}


def tfs_by_client_id(otb, xml):
    out = {}
    for sid, e in sorted(otb.items()):
        if 'cid' in e and xml.get(sid, ('',))[0] and e['group'] != build.OTB_GROUP_DEPRECATED:
            out.setdefault(e['cid'], sid)
    return out


def moved_ids(old_client, client, old_otb, otb):
    """8.60 client id -> 10.98 client id, for the ids that are another thing in 10.98."""
    now = {sid: e['cid'] for sid, e in otb.items() if e.get('cid') in client}
    servers = {}
    for sid, e in sorted(old_otb.items()):
        servers.setdefault(e.get('cid'), []).append(sid)
    moved, alike = {}, {}
    for cid, (flags, sig, sprites) in old_client.items():
        liquid = (10 in flags, 11 in flags)
        to = [now[sid] for sid in servers.get(cid, []) if sid in now]
        to = [t for t in to if (0x0A in client[t]['flags'], 0x0B in client[t]['flags']) == liquid]
        if client[cid]['sig'] == sig or not to or cid in to or cid in REDRAWN:
            continue
        pictures = set(sprites) - {'0'}
        shared = len(pictures & set(client[cid]['sprites'])) / max(1, len(pictures))
        (alike if shared >= 0.5 else moved)[cid] = to[0]
    # Two that changed places can share their pictures (the goldfish bowls 7936 and 7938).
    moved.update({cid: to for cid, to in alike.items() if to in moved})
    return moved


def merged_attributes(canary, tfs, srv_to_client):
    """Canary's attributes with TFS's numbers; TFS's own ids turned into client ids."""
    out = [(k, v) for k, v in canary if not k.startswith(NOT_IN_1098)]
    have = {k for k, _ in out}
    numbers = {k: v for k, v in tfs if k in NUMBERS}
    out = [(k, numbers.pop(k, v)) for k, v in out]
    out += numbers.items()
    for k, v in tfs:
        if k in have or k in NUMBERS or canary and k in build.XML_REF:
            continue
        if k in build.XML_REF and v != '0':
            v = str(srv_to_client.get(int(v), -1))
        out.append((k, v))
    for k, v in [x for x in out if x[0] in build.XML_INT and not re.fullmatch(r'-?\d+', x[1])]:
        print(f'left out: {k} is "{v}"')
        out.remove((k, v))
    out = [(k, OTHER_NAME.get((k, v.lower()), v)) for k, v in out]
    return [(k, v) for k, v in out if (k, v.lower()) not in NOT_USED]


def new_row(row_id, cid, item, names, attrs, refs, stats):
    name, article, plural = names
    f = item['flags']
    group = ('Ground' if 0 in f else 'Fluid' if 0x0A in f else 'Splash' if 0x0B in f
             else 'Container' if 4 in f or ('type', 'container') in attrs else None)
    flags = [n for bit, n in SERVER_FLAGS if bit in f]
    if 0x0D not in f:
        flags.append('Moveable')
    flags += [n for bit, n in MORE_FLAGS if bit in f]
    if 0x16 in f:
        flags.append('Light')
    lines = [f'article: {build.ron_str(article)}'] if article else []
    if plural:
        lines.append(f'plural: {build.ron_str(plural)}')
    if row_id != cid:
        lines.append(f'disguise: {cid}')
    if group:
        lines.append(f'group: {group}')
    if flags:
        lines.append(f'flags: {item_catalog.flags_text(flags)}')
    if group == 'Ground':
        lines.append(f"speed: {item['speed']}")
    if item['light']:
        lines += [f"light_level: {item['light'][0]}", f"light_color: {item['light'][1]}"]
    seen = {x.split(':')[0] for x in lines}
    for line in build.xml_fields(attrs, refs, stats):
        if line.split(':')[0] not in seen:
            lines.append(line)
            seen.add(line.split(':')[0])
    return (f'Item(id: {row_id}, name: {build.ron_str(name)},'
            + ''.join(f'\n            {x},' for x in lines) + '\n        ),')


def wire_id(row_id, fields):
    return int(fields.get('disguise', row_id))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--tibia1098', type=Path, required=True)
    ap.add_argument('--canary', type=Path, required=True)
    ap.add_argument('--tfs-1098', type=Path, required=True)
    ap.add_argument('--tibia860', type=Path, required=True)
    ap.add_argument('--tfs-860', type=Path, required=True)
    ap.add_argument('--repo', type=Path, default=item_catalog.REPO)
    a = ap.parse_args()

    client = client_1098.read_items(a.tibia1098)
    in_860 = {i: ({TO_860[f] for f in v['flags'] if f in TO_860}, v['sig'], v['sprites'])
              for i, v in client.items()}
    canary = build.read_items_xml(a.canary)
    otb = build.read_otb(a.tfs_1098 / 'items.otb')
    xml = build.read_items_xml(a.tfs_1098 / 'items/items.xml')
    tfs = tfs_by_client_id(otb, xml)
    srv_to_client = {sid: e['cid'] for sid, e in otb.items() if 'cid' in e}
    stats = Counter()

    old_client = build.read_items(a.tibia860, build.ARGS_860, 32)
    moved = moved_ids(old_client, client, build.read_otb(a.tfs_860 / 'items.otb'), otb)
    below = item_catalog.resolve_fields(860, a.repo)
    for i, f in below.items():
        if wire_id(i, f) in moved:
            f['disguise'] = str(moved[wire_id(i, f)])
            stats['sent as another id than on 8.60'] += 1
            if int(f['disguise']) == i:
                del f['disguise']
    rows = {i: item_catalog.render('Item', i, f) for i, f in below.items()}

    owner = {}  # client id -> catalog id
    for i, f in sorted(below.items(), key=lambda x: (wire_id(*x) != x[0], x[0])):
        owner.setdefault(wire_id(i, f), i)
    free = (i for i in range(FIRST_FREE_ID, OWN_IDS) if i not in rows)
    picked = {}
    for cid, item in client.items():
        if cid in owner:
            continue
        name = canary.get(cid, ('',))[0] or (xml[tfs[cid]][0] if cid in tfs else '')
        if not item['sprites'] or not name or name.lower() == 'reserved sprite':
            stats['left out: no picture or no name'] += 1
            continue
        picked[cid] = owner[cid] = cid if cid not in rows else next(free)

    def refs(value):
        n = int(value)
        if n and n not in owner:
            stats['dropped: attribute with an id 10.98 lacks'] += 1
        return owner.get(n) if n else 0

    for cid, row_id in picked.items():
        names = canary.get(cid, ('', '', '', []))
        other = xml[tfs[cid]] if cid in tfs else ('', '', '', [])
        attrs = merged_attributes(names[3], other[3], srv_to_client)
        first = names if names[0] else other
        rows[row_id] = new_row(row_id, cid, client[cid], first[:3], attrs, refs, stats)
        stats['new'] += 1
        stats['new, under another catalog id'] += row_id != cid

    # What the client decides, for the old rows and the new ones.
    fields = {i: item_catalog.parse_row(t)[1] for i, t in rows.items()}
    stats['stacked as the client does'] = len(stack_order.correct_fields(fields, in_860))
    for i, f in fields.items():
        cid = wire_id(i, f)
        if cid not in client:
            continue
        flags = item_catalog.flag_list(f.pop('flags', '[]'))
        if (client[cid]['frames'] > 1) != ('Animation' in flags):
            stats['animation'] += 1
            flags = [x for x in flags if x != 'Animation'] + ['Animation'] * ('Animation' not in flags)
        if flags:
            f['flags'] = item_catalog.flags_text(flags)
        for group, bit in (('Fluid', 0x0A), ('Splash', 0x0B)):
            assert (f.get('group') == group) == (bit in client[cid]['flags']), (i, cid, group)
    rows = {i: item_catalog.render('Item', i, f) for i, f in fields.items()}

    path = item_catalog.write_changes(VERSION, rows, a.repo)
    counted = [i for i, v in client.items() if v['flags'] & {5, 0x0A, 0x0B}]
    animated = stack_order.ranges(i for i, v in client.items() if v['frames'] > 1)
    (a.repo / f'crates/tfs-rust-content/tests/fixtures/stack_order_{VERSION}.txt').write_text(
        stack_order.client_list('10.98', in_860, counted) + f'animated {animated}\n',
        encoding='utf-8')
    print('written', path)
    for k, v in sorted(stats.items()):
        print(f'{v:6} {k}')


if __name__ == '__main__':
    main()
