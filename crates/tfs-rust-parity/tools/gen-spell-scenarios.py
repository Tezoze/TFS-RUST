#!/usr/bin/env python3
"""Write one parity scenario per 7.72 player spell that no hand-written scenario casts.

The spell table is `InitSpells` in the rebuild's magic.c (SpellNr, words, Mana, Level,
Flags: 1 aggressive, 2 premium; RuneLevel, SoulPoints for rune spells). Each scenario
casts the spell, recasts it inside the exhaustion window, and casts it once more after it,
with whatever the spell needs nearby (monsters for attacks, a blank rune for rune
spells, a friend for party spells).

    python3 -I tools/gen-spell-scenarios.py   # from crates/tfs-rust-parity
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "scenarios")

# (slug, words, spell level, mana, flags, vocation, kind, extra)
# kind: self | attack | wave | mass | conjure | rune | special
INSTANT = [
    ("ultimate_healing", "exura vita", 20, 160, 8, "druid", "heal", ""),
    ("energy_wave", "exevo mort hur", 38, 250, 1, "sorcerer", "wave", ""),
    ("great_energy_beam", "exevo gran vis lux", 29, 200, 1, "sorcerer", "wave", ""),
    ("ultimate_explosion", "exevo gran mas vis", 60, 1200, 3, "sorcerer", "mass", ""),
    ("poison_storm", "exevo gran mas pox", 50, 600, 3, "druid", "mass", ""),
    ("force_strike", "exori mort", 11, 20, 3, "sorcerer", "strike", ""),
    ("flame_strike", "exori flam", 12, 20, 3, "sorcerer", "strike", ""),
    ("strong_haste", "utani gran hur", 20, 100, 2, "druid", "self", ""),
    ("great_light", "utevo gran lux", 13, 60, 0, "druid", "self", ""),
    ("ultimate_light", "utevo vis lux", 26, 140, 2, "sorcerer", "self", ""),
    ("magic_shield", "utamo vita", 14, 50, 0, "sorcerer", "shield", ""),
    ("invisible", "utana vid", 35, 440, 0, "sorcerer", "invisible", ""),
    ("poisoned_arrow", "exevo con pox", 16, 130, 0, "paladin", "conjure", ""),
    ("explosive_arrow", "exevo con flam", 25, 290, 0, "paladin", "conjure", ""),
    ("conjure_bolt", "exevo con mort", 17, 140, 2, "paladin", "conjure", ""),
    ("power_bolt", "exevo con vis", 59, 800, 2, "paladin", "conjure", ""),
    ("mass_healing", "exura gran mas res", 36, 150, 10, "druid", "massheal", ""),
    ("wild_growth", "exevo grav vita", 27, 220, 3, "druid", "self", ""),
    ("antidote", "exana pox", 10, 30, 0, "druid", "antidote", ""),
    ("find_person", 'exiva "Parity p2', 8, 20, 0, "sorcerer", "find", ""),
    ("creature_illusion", 'utevo res ina "rat', 23, 100, 0, "druid", "self", ""),
    ("summon_creature", 'utevo res "rat', 25, 0, 1, "druid", "summon", ""),
    ("cancel_invisibility", "exana ina", 26, 200, 2, "paladin", "cancelinvis", ""),
    ("enchant_staff", "exeta vis", 41, 80, 2, "sorcerer", "enchant", ""),
    ("undead_legion", "exana mas mort", 30, 500, 3, "druid", "legion", ""),
    ("magic_rope", "exani tera", 9, 20, 2, "druid", "rope", ""),
    ("levitate", "exani hur up", 12, 50, 2, "druid", "levitate", ""),
]

# (slug, words, level, mana, flags, rune level (magic), soul, target)
RUNES = [
    ("ultimate_healing_rune", "adura vita", 24, 400, 8, 4, 3),
    ("light_magic_missile", "adori", 15, 120, 9, 0, 1),
    ("heavy_magic_missile", "adori gran", 25, 280, 9, 4, 2),
    ("convince_creature", "adeta sio", 16, 200, 1, 5, 3),
    ("chameleon", "adevo ina", 27, 600, 0, 4, 2),
    ("fireball", "adori flam", 17, 160, 9, 2, 2),
    ("great_fireball", "adori gran flam", 23, 480, 9, 4, 3),
    ("firebomb", "adevo mas flam", 27, 600, 1, 5, 4),
    ("explosion", "adevo mas hur", 31, 720, 1, 6, 4),
    ("sudden_death", "adori vita vis", 45, 880, 1, 15, 5),
    ("fire_field", "adevo grav flam", 15, 240, 1, 1, 1),
    ("poison_field", "adevo grav pox", 14, 200, 1, 0, 1),
    ("energy_field", "adevo grav vis", 18, 320, 1, 3, 2),
    ("fire_wall", "adevo mas grav flam", 33, 780, 1, 6, 4),
    ("destroy_field", "adito grav", 17, 120, 0, 3, 2),
    ("antidote_rune", "adana pox", 15, 200, 0, 0, 1),
    ("poison_wall", "adevo mas grav pox", 29, 640, 1, 5, 3),
    ("energy_wall", "adevo mas grav vis", 41, 1000, 1, 9, 5),
    ("soulfire", "adevo res flam", 27, 600, 3, 7, 3),
    ("paralyze", "adana ani", 54, 1400, 3, 18, 3),
    ("energybomb", "adevo mas vis", 37, 880, 3, 10, 5),
    ("envenom", "adevo res pox", 21, 400, 3, 4, 2),
    ("desintegrate", "adito tera", 21, 200, 3, 4, 3),
    ("animate_dead", "adana mort", 27, 600, 3, 4, 5),
    ("magic_wall", "adevo grav tera", 32, 750, 3, 9, 5),
    ("poisonbomb", "adevo mas pox", 25, 520, 3, 4, 2),
]

MAGIC = {"sorcerer": 30, "druid": 30, "paladin": 12, "knight": 4}


def learn_words(words):
    # `learn` takes the spell's own syllables; a parameter becomes a placeholder.
    if '"' in words:
        return words.split('"')[0].strip() + ' "x'
    if words.endswith(" up"):
        return words[: -len(" up")] + ' "x'
    return words


def header(name, seed, beats, comment):
    return [f"# {line}" for line in comment] + [
        f"name {name}",
        f"seed {seed}",
        f"beats {beats}",
        "arena 7",
    ]


def caster(voc, level, mana, flags, magic=None):
    lines = ["player p1 0 0", f"vocation p1 {voc}"]
    if flags & 2:
        lines.append("premium p1")
    lines.append(f"level p1 {level}")
    lines.append(f"skill p1 magic {magic if magic is not None else MAGIC[voc]}")
    m = max(mana * 3, 100)
    lines.append(f"mana p1 {m} {m}")
    return lines


def instant(idx, spec):
    slug, words, level, mana, flags, voc, kind, _ = spec
    name = f"spell_772_{slug}"
    comment = [
        f"7.72 magic.c InitSpells/CastSpell: p1 casts \"{words}\" (level {level}, mana {mana}),",
        "recasts it inside the exhaustion window, and casts it again after it.",
    ]
    lines = header(name, 400 + idx, 160, comment)
    lv = max(level + 5, 20)
    lines += caster(voc, lv, mana, flags)
    lines.append(f"learn p1 {learn_words(words)}")
    casts = [3, 5, 60]
    pre = []
    if kind == "heal":
        lines.append(f"hp p1 40 {lv * 15 + 65}")
    elif kind in ("wave", "strike"):
        lines += ["monster m1 cyclops 0 1", "monster m2 cyclops 0 3", "monster m3 cyclops 1 4"]
    elif kind == "mass":
        lines += ["monster m1 cyclops 1 1", "monster m2 cyclops -2 2", "monster m3 cyclops 3 -3"]
    elif kind == "shield":
        lines += ["hp p1 300 300", "monster m1 orc 0 2"]
    elif kind == "invisible":
        lines += ["monster m1 orc 0 3", "monster m2 rat 3 0"]
    elif kind == "conjure":
        pass
    elif kind == "massheal":
        lines += ["hp p1 40 400", "player p2 2 1", "hp p2 30 175", "player p3 6 0", "hp p3 30 175",
                  "monster m1 rat -2 0"]
    elif kind == "antidote":
        lines += ["hp p1 300 300", "item 2121 1 0"]
        pre = [(2, "p1 go e")]
        casts = [3, 40, 42, 100]
    elif kind == "find":
        lines += ["player p2 6 -3"]
        casts = [3, 5, 60]
        pre = [(80, "p1 say exiva \"Nobody")]
    elif kind == "summon":
        # Two rats (200 mana each) fit; the third is one summon too many, then an
        # unknown race and a race that cannot be summoned.
        lines = [l if not l.startswith("mana p1") else "mana p1 450 450" for l in lines]
        lines.insert(2, "# Third rat: too many summons; then an unknown and an unsummonable race.")
        casts = [3, 5, 60, 120]
        pre = [(140, 'p1 say utevo res "dragonx'), (150, 'p1 say utevo res "demon')]
    elif kind == "cancelinvis":
        lines += ["player p2 2 0", "vocation p2 sorcerer", "level p2 40", "mana p2 900 900",
                  "learn p2 utana vid", "monster m1 rat -3 0"]
        pre = [(2, "p2 say utana vid")]
        casts = [10, 12, 70]
    elif kind == "enchant":
        lines += ["equip p1 right 3289"]
    elif kind == "legion":
        lines += ["item 4001 1 0", "item 4001 -1 1", "item 3994 0 -2", "item 4001 4 4"]
    elif kind == "rope":
        lines += ["floor -1", "hole 1 0", "item 386 1 0"]
        pre = [(2, "p1 go e")]
        casts = [3, 5, 60]
    elif kind == "levitate":
        # Up onto the floor above (no ceiling over p1), again while exhausted, again with
        # no ground ahead on the floor above; then down through a hole, and down onto
        # grass (BANK) which refuses.
        lines.insert(2, "# Up works; up with no ground ahead is refused; down through a hole works; down onto grass is refused.")
        lines += ["floor -1", "hole 0 0 -1", "hole 0 2 -1"]
        pre = [(40, "p1 say exani hur up"), (60, "p1 say exani hur down"),
               (100, "p1 say exani hur down")]
        casts = [3, 5]
    for b, a in pre:
        lines.append(f"at {b} {a}")
    for b in casts:
        lines.append(f"at {b} p1 say {words}")
    if kind == "invisible":
        lines.append("at 20 p1 go n")
    lines += ["", "wire"]
    return name, lines


def rune(idx, spec):
    slug, words, level, mana, flags, rlevel, soul = spec
    name = f"spell_772_rune_{slug}"
    comment = [
        f"7.72 magic.c RuneSpell: p1 makes \"{words}\" (level {level}, magic level {rlevel},",
        f"mana {mana}, soul {soul}) from blank runes in both hands, recasts while exhausted,",
        "and once more when only one blank rune is left and when none is.",
    ]
    lines = header(name, 500 + idx, 140, comment)
    voc = "sorcerer" if flags & 1 else "druid"
    lines += caster(voc, max(level + 5, 20), mana, flags, max(rlevel + 2, 10))
    lines.append(f"learn p1 {words}")
    lines += ["equip p1 right 3147", "equip p1 left 3147"]
    for b in (3, 5, 40, 80):
        lines.append(f"at {b} p1 say {words}")
    lines += ["", "wire"]
    return name, lines


def refusals():
    name = "spell_772_refusals"
    lines = header(name, 640, 200, [
        "7.72 magic.c CastSpell checks in order: CheckSpellbook (not learned), CheckAccount",
        "(premium spell on a free account), CheckLevel, exhaustion, PROTECTIONZONE for an",
        "aggressive spell; then CheckMana (mana, soul) and RuneSpell's CheckRuneLevel and",
        "missing blank rune. Unknown words are plain talk.",
    ])
    lines += [
        "player p1 0 0",
        "vocation p1 sorcerer",
        "level p1 14",
        "skill p1 magic 2",
        "mana p1 40 300",
        "learn p1 exori vis",
        "learn p1 utani gran hur",
        "learn p1 exevo gran mas vis",
        "learn p1 adori gran",
        "learn p1 adori",
        "learn p1 utevo lux",
        "learn p1 exevo pan",
        "player p2 4 0",
        "vocation p2 druid",
        "premium p2",
        "level p2 30",
        "skill p2 magic 20",
        "mana p2 900 900",
        "learn p2 exori flam",
        "learn p2 exura",
        "pz 3 -2 6 2",
        "monster m1 rat 0 3",
        "at 3 p1 say exura",
        "at 13 p1 say utani gran hur",
        "at 23 p1 say exevo gran mas vis",
        "at 33 p1 say exori vis",
        "at 35 p1 say exori vis",
        "at 60 p1 say adori",
        "at 80 p1 say adori gran",
        "at 100 p1 say exevo pan",
        "at 120 p1 say utevo lux",
        "at 122 p1 say utevo lux",
        "at 140 p1 say exevo gran lux",
        "at 3 p2 say exori flam",
        "at 13 p2 say exura",
        "at 15 p2 say exura",
        "",
        "wire",
    ]
    return name, lines


def main():
    out = []
    for i, s in enumerate(INSTANT):
        out.append(instant(i, s))
    for i, s in enumerate(RUNES):
        out.append(rune(i, s))
    out.append(refusals())
    for name, lines in out:
        with open(os.path.join(OUT, name + ".scenario"), "w") as f:
            f.write("\n".join(lines) + "\n")
    print(f"wrote {len(out)} scenarios", file=sys.stderr)


if __name__ == "__main__":
    main()
