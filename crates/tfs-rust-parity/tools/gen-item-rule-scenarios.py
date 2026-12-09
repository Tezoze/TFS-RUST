#!/usr/bin/env python3
"""Write one parity scenario per generated item rule (moveuse.dat Use rule).

usage: gen-item-rule-scenarios.py <runtime dir> <lines file> <out dir>

<lines file> lists the moveuse.dat lines the generator wrote, one per line:
  cargo run -p tfs-rust-lua --bin gen-item-rules -- --root <runtime dir> --list-lines > lines.txt

Each scenario puts the arena on the rule's IsPosition (or the default centre), lays the
used object, every object the conditions and map actions name, the inventory object and
quest values the conditions need, then has p1 use the object once. Rules for the same
object and position share their floors, so earlier rules see the same map.
"""
import re, sys, os
dat = open(os.path.join(sys.argv[1], 'dat/moveuse.dat'), encoding='latin1').read().split('\n')
lines = {int(l) for l in open(sys.argv[2]) if l.strip().isdigit()}
out = sys.argv[3]
bank = set()
disguise = {}
cur = None
for l in open(os.path.join(sys.argv[1], 'dat/objects.srv'), encoding='latin1'):
    m = re.match(r'TypeID\s*=\s*(\d+)', l)
    if m: cur = int(m.group(1))
    m = re.search(r'DisguiseTarget=(\d+)', l)
    if m and cur is not None: disguise[cur] = int(m.group(1))
    m = re.match(r'Flags\s*=\s*\{(.*)\}', l)
    if m and cur is not None and 'Bank' in m.group(1).split(','): bank.add(cur)
os.makedirs(out, exist_ok=True)
coord = r'\[(\d+),(\d+),(\d+)\]'
made = 0
group_floors = {}
for n in sorted(lines):
    r = dat[n-1]
    if '->' not in r: continue
    m = re.search(r'IsType \(Obj1,(\d+)\)', r); p = re.search(r'IsPosition \(Obj1,' + coord + r'\)', r)
    if not (m and p): continue
    key = (m.group(1), p.groups())
    for x, y, z in re.findall(coord, r):
        if int(x) >= 1000 and int(z) != int(p.group(3)): group_floors.setdefault(key, set()).add(int(z) - int(p.group(3)))
for n in sorted(lines):
    rule = dat[n-1]
    if '->' not in rule: continue
    cond, act = rule.split('->', 1)
    m = re.search(r'IsType \(Obj1,(\d+)\)', cond)
    if not m: continue
    t = int(m.group(1))
    p = re.search(r'IsPosition \(Obj1,' + coord + r'\)', cond)
    ox, oy, oz = (int(p.group(1)), int(p.group(2)), int(p.group(3))) if p else (32016, 32016, 7)
    items = []  # (type, dx, dy, dz)
    watch = set()
    floors = set()
    def rel(x, y, z):
        return int(x) - ox, int(y) - oy, int(z) - oz
    for neg, x, y, z, tt in re.findall(r'(!?)IsObjectThere \(' + coord + r',(\d+)\)', cond):
        dx, dy, dz = rel(x, y, z)
        if not neg: items.append((int(tt), dx, dy, dz))
        if dz == 0: watch.add((dx, dy))
        else: floors.add(dz)
    # objects the actions expect on the map
    produced = set()
    for name, x, y, z, tt, nt in re.findall(r'(ChangeOnMap|DeleteOnMap|DeleteTopOnMap|MoveTopOnMap|DeleteAllOnMap)\(' + coord + r',(\d+)(?:,(\d+))?', act):
        dx, dy, dz = rel(x, y, z)
        key = (int(tt), dx, dy, dz)
        if name == 'ChangeOnMap' and nt: produced.add((int(nt), dx, dy, dz))
        if key in produced or key in items or int(tt) == 0: continue
        if int(tt) in bank and any(i[0] in bank and i[1:] == key[1:] for i in items): continue
        items.append(key)
    for x, y, z in re.findall(coord, act):
        if int(x) < 1000: continue
        dx, dy, dz = rel(x, y, z)
        if dz == 0: watch.add((dx, dy))
        else: floors.add(dz)
    for rx, ry, rz in re.findall(r'\[(-?\d+),(-?\d+),(-?\d+)\]', act):
        if int(rz) != 0 and not re.search(r'\[%s,%s,%s\]' % (rx, ry, rz), act.replace('[%s,%s,%s]' % (rx, ry, rz), '', 0)):
            pass
    for rx, ry, rz in re.findall(r'(?:MoveRel|MoveAllRel|MoveTopRel|ChangeRel|Retrieve)\([^\[]*\[(-?\d+),(-?\d+),(-?\d+)\]', act):
        if int(rz) != 0: floors.add(int(rz))
    inv = re.findall(r'IsObjectInInventory \(User,(\d+),(\d+)\)', cond)
    if p: floors |= group_floors.get((str(t), p.groups()), set())
    floors = {f for f in floors if 0 <= oz + f <= 15 and f != 0}
    span = max([abs(a) for w in watch for a in w] + [abs(i[1]) for i in items] + [abs(i[2]) for i in items] + [3])
    radius = min(max(span + 1, 10), 40)
    name = f'mu_use_{n}'
    s = [f'# moveuse.dat:{n}: {rule.strip()[:300]}', f'name {name}', f'seed {n}', 'beats 25', f'arena {radius}']
    if p: s.append(f'origin {ox} {oy} {oz}')
    for f in sorted(floors): s.append(f'floor {f}')
    if t in bank: s.append('hole 0 0')
    s.append(f'item {t} 0 0')
    items.sort(key=lambda i: i[0] not in bank)
    for tt, dx, dy, dz in items:
        if max(abs(dx), abs(dy)) > radius: continue
        if dz == 0:
            if tt in bank: s.append(f'hole {dx} {dy}')
            s.append(f'item {tt} {dx} {dy}')
        elif dz in floors:
            if tt in bank: s.append(f'hole {dx} {dy} {dz}')
            s.append(f'itemz {tt} {dx} {dy} {dz}')
    s += ['player p1 1 0', 'premium p1', 'hp p1 2000 2000']
    if re.search(r'(?<!!)HasRight \(User,SPECIAL_MOVEUSE\)', cond):
        # Staff: Rust group 99 (access, no flags); the oracle gets the rights Rust
        # derives from access plus SPECIAL_MOVEUSE.
        s += ['right p1 ACCESS', 'right p1 SPECIAL_MOVEUSE', 'group p1 99']
    for neg, q, op, v in re.findall(r'(!?)HasQuestValue \(User,(\d+),\s*([<>=!N LG]+?)\s*,(-?\d+)\)', cond):
        if neg: continue
        v = int(v); op = op.strip()
        val = {'=': v, '<>': v + 1, '>': v + 1, '<': v - 1, '>=': v, '<=': v}.get(op, v)
        if val != 0: s.append(f'quest p1 {q} {val}')
    for tt, cnt in inv[:1]:
        s.append(f'equip p1 right {tt}' + (f' {cnt}' if int(cnt) > 1 else ''))
    s.append('watch 0 0')
    for dx, dy in sorted(watch):
        if max(abs(dx), abs(dy)) <= radius and (dx, dy) != (0, 0): s.append(f'watch {dx} {dy}')
    s += [f'at 2 p1 use {disguise.get(t, t)} 0 0', 'wire']
    open(f'{out}/{name}.scenario', 'w').write('\n'.join(s) + '\n')
    made += 1
print(made)
