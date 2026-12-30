"""Bring 8.x monsters over from a TFS 1.x data pack, as base files for build_monsters_860.py.

For every monster a spawn file names and data/monster lacks (and what those summon), read
the TFS script and write OUT_DIR/data/monster/<name>.lua in this server's format. TFS gives
what TibiaWiki does not: outfit, corpse, speed, armor, defense, attacks, voices, behaviour.
The 8.60 numbers then come from the wiki as for the 7.72 creatures:

  import_monsters_860.py TFS_MONSTER_DIR SPAWNS.xml ITEM_MAP.json OUT_DIR
  fetch_wiki_2010.py WIKI_DIR --repo OUT_DIR
  build_monsters_860.py WIKI_DIR --import OUT_DIR

ITEM_MAP.json maps the pack's item ids to catalog ids ({"2148": 3031, ...}); an id it lacks
is no 8.60 item and is left out. How TFS numbers become 7.72 numbers was measured on the 154
monsters both packs have; see docs/860/MONSTERS_860.md.
"""
import json
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / 'items-860'))
import item_catalog  # noqa: E402

MAX_LOOK = 367          # the outfits of the 8.60 client's Tibia.dat
HUMAN_CORPSE = 6080     # for a human whose own corpse came after 8.60 (pack id)
EFFECTS = {'MAGIC_RED': 'redshimmer', 'MAGIC_BLUE': 'blueshimmer', 'HITBYPOISON': 'greenspark',
           'POISONAREA': 'poison', 'SOUND_PURPLE': 'purplenote', 'HITAREA': 'blackspark',
           'DRAWBLOOD': 'redspark', 'BLOCKHIT': 'yellowspark', 'DICE': 'craps'}
# "earth" is this server's old name for the poison missile.
MISSILES = {'EARTH': 'stoneearth'}
ELEMENT = {'PHYSICALDAMAGE': 'physical', 'ENERGYDAMAGE': 'energy', 'EARTHDAMAGE': 'poison',
           'FIREDAMAGE': 'fire', 'LIFEDRAIN': 'lifedrain', 'MANADRAIN': 'manadrain',
           'ICEDAMAGE': 'ice', 'HOLYDAMAGE': 'holy', 'DEATHDAMAGE': 'death',
           'DROWNDAMAGE': 'drown'}
CONDITION = {'POISON': 'poisoncondition', 'FIRE': 'firecondition', 'ENERGY': 'energycondition',
             'FREEZING': 'freezecondition', 'CURSED': 'cursecondition'}
# Monster spells the pack keeps in scripts: a curse of so many hit points in all.
SCRIPTED = {'mutated bat curse': (10, 21, {'length': 7, 'spread': 3}),
            'lancer beetle curse': (17, 43, {}),
            'ghastly dragon curse': (128, 954, {})}


def rows(m, key):
    return m.get(key, {}).get('_', [])


def slug(name):
    return re.sub(r'[^a-z0-9]+', '_', name.lower()).strip('_')


def read_pack(folder):
    with tempfile.NamedTemporaryFile('w', suffix='.txt') as f:
        f.write('\n'.join(sorted(map(str, Path(folder).rglob('*.lua')))))
        f.flush()
        out = subprocess.run(['lua5.4', str(HERE / 'dump_tfs_monsters.lua'), f.name], check=True,
                             capture_output=True, text=True).stdout
    pack = defaultdict(list)
    for line in out.splitlines():
        d = json.loads(line)
        key = d['name'].lower()
        # A second form of a monster, registered under the first one's name.
        if d['file'].endswith('_summon.lua') and not key.endswith('summon'):
            key += ' summon'
        pack[key].append(d)
    return pack


def melee(top):
    """(skill, attack) whose highest hit, 99 * attack * (skill * 5 + 50) / 10000, is closest
    to `top`, with the 3 : 2 of the 7.72 races."""
    return min(((a * 3 // 2, a) for a in range(1, 1000)),
               key=lambda p: abs(99 * p[1] * (p[0] * 5 + 50) // 10000 - top))


def percent(change):
    """TFS speed change to the 7.72 percent. TFS counts per mille of the speed; the 7.72 races
    slow by about 15 points more and hasten by about a fifth of the TFS number."""
    return max(-100, round(change / 10) - 15) if change < 0 else min(95, round(change / 5))


class Porter:
    def __init__(self, items, catalog, notes, looks, known):
        self.items, self.catalog, self.notes = items, catalog, notes
        self.looks = looks      # monster of the pack -> its outfit number
        self.known = known      # monsters the server has or gets

    def item(self, i):
        return self.items.get(str(i))

    def spell(self, name, a, defense):
        """A pack spell as this server's fields, or None when it does nothing here."""
        note = lambda why: self.notes.append(f'{name}: {a["name"]} {a.get("type", "")}: {why}')  # noqa: E731
        chance = a.get('chance', 100)
        if not chance:
            note('never cast')
            return None
        out = {'name': a['name'],
               'delay': max(1, round(a.get('interval', 2000) / 2000 * 100 / chance))}
        kind = str(a.get('type', '')).split('_', 1)[-1]
        lo, hi = a.get('minDamage', 0), a.get('maxDamage', 0)
        shape = {k: a[k] for k in ('range', 'radius', 'length', 'spread') if k in a}
        target = a.get('target', False)
        if a['name'] in SCRIPTED:
            lo, hi, area = SCRIPTED[a['name']]
            shape.update(area)
            a = {'effect': 'CONST_ME_SMALLCLOUDS', 'shootEffect': 'CONST_ANI_DEATH', **a}
            out['name'] = 'cursecondition'
        elif a['name'] == 'combat':
            kind = kind.replace('DRAINDAMAGE', 'DRAIN')
            if kind == 'HEALING':
                out['name'] = 'healing'
            elif kind in ELEMENT:
                out['name'] = ELEMENT[kind]
            else:
                note('no damage type')
                return None
            if not hi:
                note('no damage')
                return None
        elif a['name'] == 'condition':
            if kind not in CONDITION:
                note('not a condition of 8.60 monsters')
                return None
            out['name'] = CONDITION[kind]
        if out['name'].endswith('condition'):
            lo, hi = sorted((abs(lo), abs(hi)))
            out.update(cycle=(lo + hi) // 2, min_cycle=(hi - lo) // 2)
        elif a['name'] == 'combat':
            out.update(min=lo, max=hi)
        elif a['name'] == 'speed':
            if not a.get('speed'):
                note('no speed change')
                return None
            out['speed'] = percent(a['speed'])
        elif a['name'] == 'outfit':
            if a.get('monster'):
                other = a['monster'].lower()
                if other not in self.known:  # another one that looks the same
                    look = self.looks.get(other)
                    other = next((k for k in sorted(self.known) if look and self.looks.get(k) == look),
                                 None)
                if not other:
                    note(f'turns into {a["monster"]}, which the server does not have')
                    return None
                out['monster'] = other
            elif self.item(a.get('item', 0)):
                out['item'] = self.item(a['item'])
            else:
                note('no 8.60 outfit')
                return None
        if a['name'] in ('speed', 'outfit', 'invisible'):
            out['duration'] = a.get('duration', 10000)
        if a['name'] == 'drunk':
            out.update(drunkness=a.get('drunkenness', 60), duration=a.get('duration', 10000))
        if not defense:
            if 'length' in shape:
                shape.pop('range', None)
                shape.pop('radius', None)
                shape.setdefault('spread', 0)
            elif target:
                shape.setdefault('range', 7)
            elif not shape and a['name'] not in ('invisible',) and out.get('speed', -1) < 0:
                note('reaches nobody')
                return None
            out.update(shape)
            if shape.get('radius') and 'length' not in shape:
                out['target'] = target
        if a.get('shootEffect') and ('range' in out or 'radius' in out):
            n = a['shootEffect'].replace('CONST_ANI_', '')
            out['shoot'] = MISSILES.get(n, n.lower())
        if a.get('effect'):
            n = a['effect'].replace('CONST_ME_', '')
            out['effect'] = EFFECTS.get(n, n.lower())
        return out

    def melee(self, name, a):
        out = {'name': 'melee'}
        if a.get('skill') and a.get('attack'):
            out.update(skill=a['skill'], attack=a['attack'])
        elif a.get('maxDamage'):
            out['skill'], out['attack'] = melee(abs(a['maxDamage']))
        else:
            out.update(skill=10, attack=0)
        c = a.get('condition')
        total = c and abs(c.get('totalDamage') or c.get('startDamage') or 0)
        if total and c['type'] == 'CONDITION_POISON':
            out['poison_cycles'] = total
        elif total:
            # Only poison comes with the hit here: the rest is a spell of its own at arm's length.
            kind = c['type'].split('_', 1)[1]
            return [out, {'name': CONDITION[kind], 'delay': 1, 'cycle': total, 'range': 1}]
        return [out]

    def port(self, key, d, title):
        m, name = d['m'], d['name']
        desc = m.get('description') or name
        plain = re.fullmatch(r'an? ' + re.escape(name.lower()), desc.lower())
        shown = name.lower() if plain else name
        look = m.get('outfit', {})
        flags = m['flags']
        corpse = self.item(m.get('corpse', 0))
        if not corpse and m.get('corpse') and 128 <= look.get('lookType', 0) <= 150 \
                or not corpse and look.get('lookType') in (268, 269):
            corpse = self.item(HUMAN_CORPSE)
        elif not corpse and m.get('corpse'):
            self.notes.append(f'{name}: corpse {m["corpse"]} is no 8.60 item')
        attacks = []
        for a in rows(m, 'attacks'):
            attacks += self.melee(name, a) if a['name'] == 'melee' else \
                filter(None, [self.spell(name, a, False)])
        if not any(a['name'] == 'melee' for a in attacks):
            attacks.insert(0, {'name': 'melee', 'skill': 10, 'attack': 0})
        defenses = [s for s in (self.spell(name, a, True) for a in rows(m, 'defenses')) if s]
        immune = {e['type'] for e in rows(m, 'immunities')}
        elements = {}
        for e in rows(m, 'elements'):
            k = ELEMENT[e['type'].split('_', 1)[1].replace('DRAINDAMAGE', 'DRAIN')]
            k = {'poison': 'earth', 'lifedrain': 'life_drain'}.get(k, k)
            if e['percent'] >= 100:
                immune.add(k)
            else:
                elements[k] = 100 - e['percent']
        if 'drown' in immune:
            elements['drown'] = 0
        yes = {k: k in immune for k in ('fire', 'energy', 'poison', 'physical', 'outfit',
                                        'life_drain', 'paralyze', 'invisible')}
        yes['poison'] |= 'earth' in immune
        yes.update({k: True for k in ('ice', 'holy', 'death') if k in immune})
        elements = {k: v for k, v in elements.items() if not yes.get({'earth': 'poison'}.get(k, k))}
        change = m.get('changeTarget', {}).get('chance', 0)
        # One that only hits next to it and never flees would keep away and never hit.
        distance = max(1, flags['targetDistance'])
        if flags['runHealth'] == 0 and all(a['name'] == 'melee' for a in attacks) \
                and any(a['attack'] for a in attacks):
            distance = 1

        o = ['return {', '  schema = 1,']
        o.append(f'  name = {q(key if key != name.lower() else shown)},')
        if title or key != name.lower():
            o.append(f'  title = {q(title or shown)},')
        o += [f'  description = {q(desc)},', f'  race = {q(m.get("race", "blood"))},',
              f'  experience = {m["experience"]},',
              f'  speed = {max(0, (m["speed"] - 80) // 2) if m["speed"] else -1},', f'  mana_cost = {m["manaCost"]},',
              f'  health = {m["health"]},', f'  max_health = {m["maxHealth"]},', '  outfit = {']
        for k, src in (('look_type', 'lookType'), ('look_head', 'lookHead'), ('look_body', 'lookBody'),
                       ('look_legs', 'lookLegs'), ('look_feet', 'lookFeet')):
            o.append(f'    {k} = {look.get(src, 0)},')
        if look.get('lookAddons'):
            o.append(f'    look_addons = {look["lookAddons"]},')
        if look.get('lookTypeEx') and self.item(look['lookTypeEx']):
            o.append(f'    look_type_ex = {self.item(look["lookTypeEx"])},')
        if corpse:
            o.append(f'    corpse = {corpse},')
        o.append('  },')
        if change:
            o += [f'  change_target = {{ chance = {change} }},']
        o.append('  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },')
        if change:
            o += [f'  lose_target = {{ chance = {change} }},']
        o.append('  flags = {')
        for k, src in (('hostile',) * 2, ('summonable',) * 2, ('illusionable',) * 2, ('pushable',) * 2,
                       ('convinceable',) * 2, ('can_push_items', 'canPushItems'),
                       ('can_push_creatures', 'canPushCreatures')):
            o.append(f'    {k} = {lua(flags.get(src, False))},')
        o += [f'    target_distance = {distance},',
              f'    run_health = {flags["runHealth"]},', '  },', '  attacks = {']
        for a in attacks:
            o += block(a, 4)
        o += ['  },', '  defenses = {']
        for k in ('armor', 'defense'):
            o.append(f'    {k} = {m.get("defenses", {}).get(k, 0)},')
        if defenses:
            o.append('    spells = {')
            for s in defenses:
                o += block(s, 6)
            o.append('    },')
        o += ['  },', '  immunities = {'] + [f'    {k} = {lua(v)},' for k, v in yes.items()] + ['  },']
        if elements:
            o += ['  elements = {'] + [f'    {k} = {v},' for k, v in elements.items()] + ['  },']
        if rows(m, 'voices'):
            o.append('  voices = {')
            o += [f'    {{ text = {q(v["text"])}{", yell = true" if v.get("yell") else ""} }},'
                  for v in rows(m, 'voices')]
            o.append('  },')
        if rows(m, 'summons'):
            o += ['  summons = {', f'    max = {m.get("maxSummons") or 1},']
            for s in rows(m, 'summons'):
                delay = max(1, round(s.get('interval', 2000) / 2000 * 100 / (s.get('chance') or 100)))
                o.append(f'    {{ name = {q(s["name"])}, delay = {delay}, '
                         f'max = {s.get("max") or m.get("maxSummons") or 1} }},')
            o.append('  },')
        loot = []
        for r in rows(m, 'loot'):
            i = self.item(r.get('id', 0))
            if not i:
                self.notes.append(f'{name}: loot {r.get("id") or r.get("name")} is no 8.60 item')
                continue
            n = f', count_max = {r["maxCount"]}' if r.get('maxCount', 1) > 1 else ''
            loot.append(f'    {{ id = {i}, chance = {min(100000, r["chance"])}{n} }}, '
                        f'-- {self.catalog[i].get("name", "").strip(chr(34))}')
        if loot:
            o += ['  loot = {'] + loot + ['  },']
        return '\n'.join(o + ['}', ''])


def lua(v):
    return 'true' if v else 'false'


def q(s):
    return '"' + str(s).replace('\\', '\\\\').replace('"', '\\"') + '"'


def block(fields, pad):
    p = ' ' * pad
    return [p + '{'] + [f'{p}  {k} = {lua(v) if isinstance(v, bool) else q(v) if isinstance(v, str) else v},'
                        for k, v in fields.items()] + [p + '},']


def main(folder, spawns, item_map, out):
    pack = read_pack(folder)
    have = {re.search(r'^  name = "(.*)"', f.read_text(), re.M).group(1).lower()
            for f in (REPO / 'data/monster').rglob('*.lua')}
    need = [n for n in dict.fromkeys(m.get('name').lower() for m in ET.parse(spawns).iter('monster'))
            if n not in have]
    notes, texts = [], {}
    looks = {n: d[0]['m'].get('outfit', {}).get('lookType', 0) for n, d in pack.items()}
    porter = Porter(json.load(open(item_map)), item_catalog.resolve_fields(860), notes, looks,
                    have | {n for n in need if looks.get(n, MAX_LOOK + 1) <= MAX_LOOK})
    for n in need:  # grows with the summons
        if n not in pack:
            notes.append(f'{n}: not in the pack')
            continue
        # The same monster twice: the one of its family's folder, not the loose or "Mod" file.
        d = sorted(pack[n], key=lambda d: ('/Mod/' in d['file'], '/' not in
                                           d['file'].removeprefix(str(folder)).strip('/')))[0]
        look = d['m'].get('outfit', {}).get('lookType', 0)
        if look > MAX_LOOK:
            notes.append(f'{n}: left out, the 8.60 client has no outfit {look}')
            continue
        texts[n] = porter.port(n, d, 'Yalahari' if n == 'yalaharimonster' else None)
        need += [s for s in dict.fromkeys(s['name'].lower() for s in rows(d['m'], 'summons'))
                 if s not in have and s not in need]
    dest = Path(out) / 'data/monster'
    dest.mkdir(parents=True, exist_ok=True)
    for f in dest.glob('*.lua'):
        f.unlink()
    for n, t in texts.items():
        (dest / f'{slug(n)}.lua').write_text(t)
    print('\n'.join(notes))
    print(f'{len(texts)} monsters')


if __name__ == '__main__':
    if len(sys.argv) != 5:
        sys.exit(__doc__)
    main(*sys.argv[1:])
