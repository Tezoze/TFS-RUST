#!/usr/bin/env python3
"""Give the items of 8.0 and 8.60 the place in a field's stack that the client gives them.

The client sorts the things on a field by what its `Tibia.dat` says about each type: ground,
border, bottom, top, then creatures, then ordinary objects. The server has to sort the same
way: it names a thing by its place, and a wrong place moves or removes the wrong thing (or
crashes the client). The 7.72 base is right for the 7.72 client, but 8.0 made closed doors,
small stones and more into ordinary objects.

It also gives them the client's `Stackable`: the client reads one more byte for such an item, and
without it every following byte of the map is read wrongly.

  stack_order.py --tibia800 DIR --tibia860 DIR            correct both changes files and
                                                          write the lists the tests read
  stack_order.py --tibia800 DIR --tibia860 DIR --check    only say what is wrong

`build_items_860.py` calls `correct` on the rows it makes. See docs/860/DATA_OVERLAYS.md.
"""
import argparse
import sys
from pathlib import Path

import build_items_860 as build
import item_catalog

GROUND, BORDER, BOTTOM, TOP, ORDINARY = 0, 1, 2, 3, 5
NAMES = {GROUND: 'ground', BORDER: 'border', BOTTOM: 'bottom', TOP: 'top'}


STACKABLE = 5  # dat flag, 8.60 numbers


def client_class(flags):
    """The first of the dat flags 0-3 decides; a type with none is an ordinary object."""
    return next((c for c in (GROUND, BORDER, BOTTOM, TOP) if c in flags), ORDINARY)


def server_class(fields):
    if fields.get('group') == 'Ground':
        return GROUND
    if 'AlwaysOnTop' in item_catalog.flag_list(fields.get('flags', '[]')):
        return int(fields.get('always_on_top_order', '0'))
    return ORDINARY


def correct_fields(rows, items):
    """Correct `rows` ({id: fields}) in place by the client's `items`; {id: (was, now)}."""
    changed = correct_stackable(rows, items)
    for i, f in rows.items():
        cid = int(f.get('disguise', i))
        was = server_class(f)
        if cid not in items or was == GROUND:
            continue
        # A second ground on a field (marquees, turtles) lies right above the first, as a border.
        now = client_class(items[cid][0]) or BORDER
        if was == now:
            continue
        flags = item_catalog.flag_list(f.pop('flags', '[]'))
        f.pop('always_on_top_order', None)
        if now == ORDINARY:
            flags = [x for x in flags if x != 'AlwaysOnTop']
        else:
            if 'AlwaysOnTop' not in flags:
                flags.append('AlwaysOnTop')
            f['always_on_top_order'] = str(now)
        if flags:
            f['flags'] = item_catalog.flags_text(flags)
        changed[i] = (was, now)
    return changed


def correct_stackable(rows, items):
    changed = {}
    for i, f in rows.items():
        cid = int(f.get('disguise', i))
        flags = item_catalog.flag_list(f.get('flags', '[]'))
        if cid not in items or ('Stackable' in flags) == (STACKABLE in items[cid][0]):
            continue
        if 'Stackable' in flags:
            flags.remove('Stackable')
            changed[i] = ('stackable', 'single')
        else:
            flags.append('Stackable')
            changed[i] = ('single', 'stackable')
        f.pop('flags', None)
        if flags:
            f['flags'] = item_catalog.flags_text(flags)
    return changed


def correct(rows, items):
    """The same for row texts ({id: 'Item(...)'}), as the generators hold them."""
    fields = {i: item_catalog.parse_row(t)[1] for i, t in rows.items()}
    changed = correct_fields(fields, items)
    for i in changed:
        rows[i] = item_catalog.render('Item', i, fields[i])
    return changed


def ranges(ids):
    out = []
    for i in sorted(ids):
        if out and out[-1][1] == i - 1:
            out[-1][1] = i
        else:
            out.append([i, i])
    return ' '.join(str(a) if a == b else f'{a}-{b}' for a, b in out)


def client_list(label, items, counted):
    """What the tests read: the client's types by class, ordinary objects left out, and the
    `counted` ones, which have one more byte (count, liquid or charges) in every packet."""
    text = (f'# How the {label} client stacks its item types (Tibia.dat). A type that is not here is\n'
            f'# an ordinary object. Written by tools/items-860/stack_order.py.\nlast {max(items)}\n')
    for c, name in NAMES.items():
        text += f'{name} {ranges(i for i, x in items.items() if client_class(x[0]) == c)}\n'
    return text + f'counted {ranges(counted)}\n'


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--tibia800', type=Path, required=True)
    ap.add_argument('--tibia860', type=Path, required=True)
    ap.add_argument('--check', action='store_true')
    ap.add_argument('--repo', type=Path, default=item_catalog.REPO)
    a = ap.parse_args()
    clients = {
        800: ('8.00', build.read_items(a.tibia800, build.ARGS_780, 33, build.norm_780)),
        860: ('8.60', build.read_items(a.tibia860, build.ARGS_860, 32)),
    }
    # The byte for charges (flag 8) is gone from the 8.60 numbers, so 8.00 is read once more.
    raw = {800: (build.read_items(a.tibia800, build.ARGS_780, 33), {5, 8, 11, 12}),
           860: (clients[860][1], {5, 10, 11})}
    # Both catalogs before the first write: 8.60 lies on top of 8.0.
    catalogs = {v: item_catalog.resolve(v, a.repo) for v in clients}
    wrong = 0
    for v, (label, items) in clients.items():
        changed = correct(catalogs[v], items)
        wrong += len(changed)
        print(f'{label}: {len(changed)} items differ from the client')
        if a.check:
            for i, (was, now) in sorted(changed.items()):
                print(f'  {i}: {was} -> {now}')
            continue
        item_catalog.write_changes(v, catalogs[v], a.repo)
        (a.repo / f'crates/tfs-rust-content/tests/fixtures/stack_order_{v}.txt').write_text(
            client_list(label, items, [i for i, x in raw[v][0].items() if x[0] & raw[v][1]]),
            encoding='utf-8')
    return 1 if a.check and wrong else 0


if __name__ == '__main__':
    sys.exit(main())
