//! Cases of `parity fuzz-throws`: one or two players move objects between open containers,
//! body slots and the floor (`CMoveObject`), and little else.
//!
//! A packet names the type of the object it moves, and only the server knows what lies where
//! after a few moves. So every throw is sent once for each kind of object in the case: the
//! ones with a wrong type are refused at once and change nothing.

use super::{Gen, Rng, header};

/// Kinds that stack.
const STACKS: &[&str] = &["3031", "3035", "3447", "3577", "3725", "3277"];
/// Weapons (one for both hands), shields, clothes, tools, a vial, runes and two things that
/// block the way.
const SINGLES: &[&str] = &[
    "3264", "3281", "3300", "3412", "3426", "3354", "3361", "3559", "3552", "3052", "3057", "3003",
    "2920", "2874", "3155", "2472", "2469",
];
/// Backpack, bag, present (five places) and parcel.
const BAGS: &[&str] = &["2854", "2853", "2856", "3503"];
/// What each body slot can hold at the start.
const WORN: &[(&str, &[&str])] = &[
    ("head", &["3354"]),
    ("neck", &["3057"]),
    ("torso", &["3361"]),
    ("legs", &["3559"]),
    ("feet", &["3552"]),
    ("finger", &["3052"]),
    ("ammo", &["3447", "3031", "3003", "2920"]),
];
const AMOUNTS: &[i32] = &[1, 2, 10, 40, 49, 50, 51, 60, 99, 100];

struct Throws {
    kinds: Vec<&'static str>,
    out: Vec<String>,
}

impl Throws {
    /// Remembers that the case has this kind of object.
    fn uses(&mut self, kind: &'static str) -> &'static str {
        if !self.kinds.contains(&kind) {
            self.kinds.push(kind);
        }
        kind
    }
}

fn amount(rng: &mut Rng) -> i32 {
    AMOUNTS[rng.index(AMOUNTS.len())]
}

fn is_stack(kind: &str) -> bool {
    STACKS.contains(&kind)
}

/// `kind`, with how many of it when it stacks.
fn counted(rng: &mut Rng, kind: &str) -> String {
    if is_stack(kind) {
        format!("{kind} {}", amount(rng))
    } else {
        kind.to_string()
    }
}

impl Gen {
    pub(super) fn throws(&mut self, case: u64) -> Vec<String> {
        self.beats = self.rng.range(120, 420);
        let mut t = Throws {
            kinds: Vec::new(),
            out: header(case, self.beats, &mut self.rng),
        };
        t.out.push("wire".to_string());
        // Few kinds, so that stacks meet their like.
        let mut pool: Vec<&'static str> = vec![self.rng.pick(STACKS)];
        if self.rng.chance(50) {
            pool.push(self.rng.pick(STACKS));
        }
        for _ in 0..self.rng.range(1, 3) {
            pool.push(self.rng.pick(SINGLES));
        }
        if self.rng.chance(70) {
            pool.push(self.rng.pick(BAGS));
        }
        self.players.push("p1".to_string());
        t.out.push("player p1 0 0".to_string());
        self.taken.insert((0, 0));
        if self.rng.chance(45) {
            let mut taken = std::mem::take(&mut self.taken);
            if let Some((x, y)) = self.free(&mut taken, 2) {
                self.players.push("p2".to_string());
                t.out.push(format!("player p2 {x} {y}"));
            }
            self.taken = taken;
        }
        for p in self.players.clone() {
            self.dress(&p, &pool, &mut t);
        }
        for _ in 0..self.rng.range(2, 12) {
            let (x, y) = self.near(2);
            let kind = t.uses(pool[self.rng.index(pool.len())]);
            let what = if is_stack(kind) {
                format!("item {kind} {x} {y} {}", amount(&mut self.rng))
            } else {
                format!("item {kind} {x} {y}")
            };
            t.out.push(what);
            // No hole or wall comes here: the lab lays nothing where the floor is missing.
            self.taken.insert((x, y));
            t.out.push(format!("watch {x} {y}"));
        }
        for _ in 0..self.rng.range(0, 6) {
            let mut taken = std::mem::take(&mut self.taken);
            let at = self.free(&mut taken, 4);
            self.taken = taken;
            if let Some((x, y)) = at {
                t.out.push(match self.rng.range(0, 2) {
                    0 => format!("hole {x} {y}"),
                    1 => format!("item 1112 {x} {y}"),
                    _ => format!("item 2123 {x} {y}"),
                });
            }
        }
        for p in self.players.clone() {
            self.moves(&p, &mut t);
        }
        t.out
    }

    /// Vocation and level (how much they carry), clothes, a bag and full hands.
    fn dress(&mut self, p: &str, pool: &[&'static str], t: &mut Throws) {
        t.out.push(format!("vocation {p} knight"));
        t.out.push(format!("level {p} {}", self.rng.range(1, 60)));
        if self.rng.chance(85) {
            let bag = t.uses(self.rng.pick(&BAGS[..2]));
            t.out.push(format!("equip {p} bag {bag}"));
        }
        for (slot, kinds) in WORN {
            if self.rng.chance(25) {
                let kind = t.uses(self.rng.pick(kinds));
                let what = counted(&mut self.rng, kind);
                t.out.push(format!("equip {p} {slot} {what}"));
            }
        }
        for hand in ["right", "left"] {
            if self.rng.chance(60) {
                let kind = pool[self.rng.index(pool.len())];
                // Nothing shares the hands with a weapon for both.
                if kind == "3281" {
                    continue;
                }
                let kind = t.uses(kind);
                let what = counted(&mut self.rng, kind);
                t.out.push(format!("equip {p} {hand} {what}"));
            }
        }
    }

    /// Opens what can be opened, then throws; now and then a step, or a window more or less.
    fn moves(&mut self, p: &str, t: &mut Throws) {
        let bags: Vec<&str> = BAGS
            .iter()
            .chain(&["2472", "2469"])
            .copied()
            .filter(|b| t.kinds.contains(b))
            .collect();
        for (window, slot) in ["bag", "right", "left"].iter().enumerate() {
            for bag in &bags {
                t.out.push(format!(
                    "at 3 {p} send u8:0x82 inv:{slot} u16:{bag} u8:0 u8:{window}"
                ));
            }
        }
        let mut beat = 20;
        while beat < self.beats - 10 {
            match self.rng.range(0, 99) {
                0..=4 => {
                    let dir = self.rng.pick(super::DIRS);
                    t.out.push(format!("at {beat} {p} go {dir}"));
                }
                5..=6 => {
                    let window = self.rng.range(0, 2);
                    let opcode = self.rng.pick(&["0x87", "0x88"]);
                    t.out
                        .push(format!("at {beat} {p} send u8:{opcode} u8:{window}"));
                }
                7..=13 => {
                    let (from, stack) = self.source();
                    let window = self.rng.range(0, 3);
                    for bag in &bags {
                        t.out.push(format!(
                            "at {beat} {p} send u8:0x82 {from} u16:{bag} u8:{stack} u8:{window}"
                        ));
                    }
                }
                _ => {
                    let (from, stack) = self.source();
                    let to = if self.rng.chance(12) {
                        from.clone()
                    } else {
                        self.destination()
                    };
                    let count = match self.rng.range(0, 9) {
                        0..=2 => 1,
                        3..=5 => 100,
                        6 => 255,
                        _ => amount(&mut self.rng),
                    };
                    for kind in &t.kinds {
                        t.out.push(format!(
                            "at {beat} {p} send u8:0x78 {from} u16:{kind} u8:{stack} {to} u8:{count}"
                        ));
                    }
                }
            }
            // Mostly one after the other (a move waits 100 ms), sometimes on its heels.
            beat += if self.rng.chance(12) {
                self.rng.range(0, 2)
            } else {
                self.rng.range(3, 14)
            };
        }
    }

    /// Where a move takes from, and the packet's stack byte: the place in a container.
    fn source(&mut self) -> (String, i32) {
        match self.rng.range(0, 9) {
            0..=4 => {
                let window = [0, 0, 0, 1, 2][self.rng.index(5)];
                let slot = [0, 0, 1, 1, 2, 3, 4, 7][self.rng.index(8)];
                (format!("cont:{window}:{slot}"), slot)
            }
            5..=7 => (format!("inv:{}", self.rng.range(1, 10)), 0),
            _ => {
                let (x, y) = self.near(2);
                (format!("pos:{x}:{y}"), self.rng.range(0, 2))
            }
        }
    }

    fn destination(&mut self) -> String {
        match self.rng.range(0, 9) {
            0..=4 => {
                let window = [0, 0, 0, 1, 2, 3][self.rng.index(6)];
                let slot = [0, 0, 1, 2, 3, 4, 7, 12, 19, 40, 254, 255][self.rng.index(12)];
                format!("cont:{window}:{slot}")
            }
            // 0 is "wherever it fits".
            5..=7 => format!("inv:{}", self.rng.range(0, 10)),
            _ => {
                let r = if self.rng.chance(70) { 2 } else { 6 };
                let (x, y) = self.near(r);
                format!("pos:{x}:{y}")
            }
        }
    }
}
