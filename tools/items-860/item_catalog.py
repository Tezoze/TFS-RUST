#!/usr/bin/env python3
"""Read and write the item catalog: one base file plus the items each version changed.

`data/items/items.ron` is the 7.72 base. `data/versions/<version>/item_changes.ron` holds
what another version changed (`changed`) and the types it added (`added`); 8.60 is applied
on top of 8.0, and 10.98 on top of 8.60. `ItemDatabase::load_version` (crates/tfs-rust-content) merges the same way.

The generators in tools/ import `resolve` to get a version's whole catalog as row texts and
`write_changes` to store one. As a script:

  item_catalog.py 860          print the whole 8.60 catalog
  item_catalog.py 860 3280     print only these rows
  item_catalog.py --check      fail if a changes file is not what `write_changes` writes
                               (repeats a value of the layer below, or was laid out by hand)
"""
import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
CHAIN = {740: [740], 772: [], 800: [800], 860: [800, 860], 1098: [800, 860, 1098]}
LABEL = {740: '7.4', 800: '8.0', 860: '8.60', 1098: '10.98'}
HEADER = """\
// What {version} changed in the item catalog. The layer below is {below}.
// `changed`: only the fields that differ (`add_flags` / `remove_flags` for single flags,
// `unset` for a field the version does not have). `added`: types new in {version}.
// See docs/860/DATA_OVERLAYS.md.
"""


def base_path(repo=REPO):
    return Path(repo) / 'data/items/items.ron'


def changes_path(version, repo=REPO):
    return Path(repo) / f'data/versions/{version}/item_changes.ron'


def split_fields(text):
    """`a: 1, b: [x, y]` -> [('a', '1'), ('b', '[x, y]')]; stops at the closing bracket."""
    parts, cur, depth, quoted, i = [], '', 0, False, 0
    while i < len(text):
        c = text[i]
        if quoted:
            cur += c
            if c == '\\':
                i += 1
                cur += text[i]
            elif c == '"':
                quoted = False
        elif c in ')]}' and depth == 0:
            break
        elif c == ',' and depth == 0:
            parts.append(cur)
            cur = ''
        else:
            quoted = c == '"'
            depth += (c in '([{') - (c in ')]}')
            cur += c
        i += 1
    parts.append(cur)
    out = []
    for p in parts:
        if p.strip():
            k, v = p.split(':', 1)
            out.append((k.strip(), v.strip()))
    return out


def parse_row(text):
    """Row text -> (id, {field: value text}) in file order."""
    f = dict(split_fields(text[text.index('(') + 1:]))
    return int(f.pop('id')), f


def flag_list(value):
    return [x.strip() for x in value.strip('[]').split(',') if x.strip()]


def flags_text(flags):
    return '[' + ', '.join(flags) + ']'


def render(kind, i, fields):
    fields = dict(fields)
    head = f'{kind}(id: {i}'
    if 'name' in fields:
        head += f', name: {fields.pop("name")}'
    if not fields:
        return head + '),'
    if kind == 'Change' and len(fields) == 1:
        return head + ''.join(f', {k}: {v}' for k, v in fields.items()) + '),'
    return head + ',' + ''.join(f'\n            {k}: {v},' for k, v in fields.items()) + '\n        ),'


def rows_of(text, kind='Item'):
    out = {}
    for t in re.split(rf'\n        (?={kind}\()', text)[1:]:
        i, f = parse_row(t)
        assert i not in out, f'duplicate id {i}'
        out[i] = f
    return out


def read_changes(path):
    text = path.read_text(encoding='utf-8')
    changed, added = text.split('\n    added: [', 1)
    return rows_of(changed, 'Change'), rows_of(added)


def apply_changes(rows, path):
    changed, added = read_changes(path)
    rows = {i: dict(f) for i, f in rows.items()}
    for i, change in changed.items():
        row = rows[i]
        for name in flag_list(change.pop('unset', '[]')):
            del row[name]
        remove = flag_list(change.pop('remove_flags', '[]'))
        flags = [x for x in flag_list(row.get('flags', '[]')) if x not in remove]
        flags += [x for x in flag_list(change.pop('add_flags', '[]')) if x not in flags]
        row.update(change)
        row.pop('flags', None)
        if flags:
            row['flags'] = flags_text(flags)
    assert not set(rows) & set(added), sorted(set(rows) & set(added))
    rows.update(added)
    return rows


def resolve_fields(version, repo=REPO):
    rows = rows_of(base_path(repo).read_text(encoding='utf-8'))
    for v in CHAIN[version]:
        rows = apply_changes(rows, changes_path(v, repo))
    return rows


def resolve(version, repo=REPO):
    """{id: row text} of the whole catalog of `version`, by id."""
    return {i: render('Item', i, f) for i, f in sorted(resolve_fields(version, repo).items())}


def changes_text(version, below, rows):
    """The changes file that turns the catalog `below` into `rows` (both {id: fields})."""
    missing = sorted(set(below) - set(rows))
    assert not missing, f'{version} would drop {missing}'
    changed, added = [], []
    for i in sorted(rows):
        new = rows[i]
        if i not in below:
            added.append(render('Item', i, new))
            continue
        old = below[i]
        was, now = flag_list(old.get('flags', '[]')), flag_list(new.get('flags', '[]'))
        change = {k: v for k, v in sorted(new.items()) if k != 'flags' and old.get(k) != v}
        if add := sorted(set(now) - set(was)):
            change['add_flags'] = flags_text(add)
        if remove := sorted(set(was) - set(now)):
            change['remove_flags'] = flags_text(remove)
        if unset := sorted(k for k in old if k != 'flags' and k not in new):
            change['unset'] = flags_text(unset)
        if change:
            changed.append(render('Change', i, change))
    chain = CHAIN[version]
    at = chain.index(version)
    under = LABEL[chain[at - 1]] if at else 'the 7.72 base, data/items/items.ron'
    label = LABEL[version]

    def block(rows):
        return ''.join('\n        ' + r for r in rows)
    return (HEADER.format(version=label, below=under)
            + f'ItemChanges(\n    changed: [{block(changed)}\n    ],\n    added: [{block(added)}\n    ],\n)\n')


def write_changes(version, rows, repo=REPO):
    """Store the catalog `rows` ({id: row text}) as the changes file of `version`."""
    chain = CHAIN[version]
    below = resolve_fields(chain[chain.index(version) - 1] if chain.index(version) else 772, repo)
    path = changes_path(version, repo)
    path.write_text(changes_text(version, below, dict(map(parse_row, rows.values()))),
                    encoding='utf-8')
    return path


def check(repo=REPO):
    ok, base = True, resolve_fields(772, repo)
    for chain in (CHAIN[740], CHAIN[1098]):
        below = base
        for v in chain:
            path = changes_path(v, repo)
            rows = apply_changes(below, path)
            if changes_text(v, below, rows) != path.read_text(encoding='utf-8'):
                print(f'{path}: not in the generated form', file=sys.stderr)
                ok = False
            below = rows
    return ok


if __name__ == '__main__':
    if sys.argv[1:] == ['--check']:
        sys.exit(0 if check() else 1)
    if not sys.argv[1:]:
        sys.exit(__doc__)
    catalog = resolve(int(sys.argv[1]))
    for wanted in map(int, sys.argv[2:]) if sys.argv[2:] else catalog:
        print('        ' + catalog[wanted])
