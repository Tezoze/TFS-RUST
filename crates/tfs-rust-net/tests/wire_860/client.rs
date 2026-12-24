//! A reader that consumes server packets the way the real CipSoft 8.60 client does.
//!
//! Every function below follows one reader of `Tibia.exe` 8.60 (`docs/860/CLIENT_860_RECV.md`,
//! addresses in the comments). Where the client throws or asserts (and so disconnects), the
//! reader panics with the client's message. It never looks at the server code.

/// The `Tibia.dat` flags `GetItem` (0x4011b0) tests: an item reads one extra `u8` only when
/// it is cumulative (flag 5), a liquid container (flag 10) or a liquid pool (flag 11).
pub struct Dat {
    pub cumulative: &'static [u16],
    pub liquid_container: &'static [u16],
    pub liquid_pool: &'static [u16],
}

/// Item ids the tests use, with their 8.60 dat flags.
pub const GROUND: u16 = 4526;
pub const GOLD: u16 = 2148;
pub const VIAL: u16 = 2006;
pub const POOL: u16 = 2016;
pub const BACKPACK: u16 = 1988;
pub const LETTER: u16 = 2597;

pub const DAT: Dat = Dat {
    cumulative: &[GOLD],
    liquid_container: &[VIAL],
    liquid_pool: &[POOL],
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Thing {
    Item { id: u16, data: Option<u8> },
    Creature(Creature),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Creature {
    pub marker: u16,
    pub remove_id: u32,
    pub id: u32,
    pub name: String,
    pub health: u8,
    pub direction: u8,
    pub look_type: u16,
    pub look_type_ex: u16,
    /// head, body, legs, feet, addons.
    pub colors: [u8; 5],
    pub light: (u8, u8),
    pub speed: u16,
    pub skull: u8,
    pub shield: u8,
    /// Read only for `0x61`.
    pub emblem: Option<u8>,
    pub unpassable: bool,
}

pub struct Reader<'a> {
    b: &'a [u8],
    pub at: usize,
    /// Global tile skip counter `DAT_0063da24` of the tile reader 0x4172c0.
    skip: u32,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b, at: 0, skip: 0 }
    }

    fn take(&mut self, n: usize) -> &'a [u8] {
        assert!(
            self.at + n <= self.b.len(),
            "client assertion Position<=Size-Length: {n} bytes at {} of {}",
            self.at,
            self.b.len()
        );
        let s = &self.b[self.at..self.at + n];
        self.at += n;
        s
    }

    /// 0x4f9a60
    pub fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }

    /// 0x4f9c00
    pub fn u16(&mut self) -> u16 {
        let s = self.take(2);
        u16::from_le_bytes([s[0], s[1]])
    }

    /// 0x4f9da0
    pub fn u32(&mut self) -> u32 {
        let s = self.take(4);
        u32::from_le_bytes([s[0], s[1], s[2], s[3]])
    }

    /// 0x4f9f40 `(buf, max)`: `u16 len` + bytes. A string of `max` bytes or more keeps
    /// `max - 1` of them but every byte is consumed.
    pub fn str(&mut self, max: usize) -> String {
        let len = usize::from(self.u16());
        let s = self.take(len);
        let kept = if len >= max { &s[..max - 1] } else { s };
        kept.iter().map(|&c| char::from(c)).collect()
    }

    /// Inline `GetPosition`: `u16 x; u16 y; u8 z`.
    pub fn pos(&mut self) -> (u16, u16, u8) {
        (self.u16(), self.u16(), self.u8())
    }

    pub fn done(&self) -> bool {
        self.at == self.b.len()
    }

    /// `GetItem` 0x4011b0 (the `u16` id is already read).
    pub fn item(&mut self, id: u16) -> Thing {
        let data = (DAT.cumulative.contains(&id)
            || DAT.liquid_container.contains(&id)
            || DAT.liquid_pool.contains(&id))
        .then(|| self.u8());
        Thing::Item { id, data }
    }

    /// `u16 id` + `GetItem`.
    pub fn item_with_id(&mut self) -> Thing {
        let id = self.u16();
        self.item(id)
    }

    /// Outfit inside `GetCreature` and `0x8E`: `u16 lookType`, then `u16 lookTypeEx` when
    /// lookType is 0, else head, body, legs, feet, addons. No mount.
    fn outfit(&mut self, c: &mut Creature) {
        c.look_type = self.u16();
        if c.look_type == 0 {
            c.look_type_ex = self.u16();
        } else {
            for v in &mut c.colors {
                *v = self.u8();
            }
        }
    }

    /// `GetCreature` 0x40dff0, with the `MapWindow.cpp` 0x4f4540 range checks.
    pub fn creature(&mut self, marker: u16) -> Creature {
        let mut c = Creature {
            marker,
            ..Creature::default()
        };
        match marker {
            0x63 => {
                c.id = self.u32();
                c.direction = self.u8();
                return c;
            }
            0x62 => c.id = self.u32(),
            0x61 => {
                c.remove_id = self.u32();
                c.id = self.u32();
                c.name = self.str(30);
            }
            _ => unreachable!(),
        }
        c.health = self.u8();
        c.direction = self.u8();
        self.outfit(&mut c);
        c.light = (self.u8(), self.u8());
        c.speed = self.u16();
        c.skull = self.u8();
        c.shield = self.u8();
        if marker == 0x61 {
            c.emblem = Some(self.u8());
        }
        c.unpassable = self.u8() != 0;
        assert!(c.skull <= 5, "unknown creature PK flag {}", c.skull);
        assert!(c.shield <= 10, "unknown creature party flag {}", c.shield);
        assert!(
            c.emblem.unwrap_or(0) <= 3,
            "unknown creature guild war flag {:?}",
            c.emblem
        );
        c
    }

    /// One thing: `u16`; 0x61/0x62/0x63 a creature, 0 an exception, else an item.
    pub fn thing(&mut self) -> Thing {
        let v = self.u16();
        assert_ne!(v, 0, "client recieved field with type 0");
        if (0x61..=0x63).contains(&v) {
            Thing::Creature(self.creature(v))
        } else {
            self.item(v)
        }
    }

    /// Tile thing list 0x4172c0: with the skip counter set the tile is empty; otherwise
    /// things until a `u16 >= 0xFF00`, whose low byte is the number of tiles to skip next.
    pub fn tile(&mut self) -> Vec<Thing> {
        if self.skip > 0 {
            self.skip -= 1;
            return Vec::new();
        }
        let mut things = Vec::new();
        loop {
            let v = self.u16();
            if v >= 0xFF00 {
                self.skip = u32::from(v - 0xFF00);
                return things;
            }
            assert_ne!(v, 0, "client recieved field with type 0");
            things.push(if (0x61..=0x63).contains(&v) {
                Thing::Creature(self.creature(v))
            } else {
                self.item(v)
            });
        }
    }

    /// Area reader 0x417650 for the 18 × 14 view: floors × columns × rows. Returns the tiles
    /// in reading order.
    pub fn area(&mut self, floors: usize) -> Vec<Vec<Thing>> {
        let mut out = Vec::with_capacity(floors * 18 * 14);
        for _ in 0..floors {
            for _x in 0..18 {
                for _y in 0..14 {
                    out.push(self.tile());
                }
            }
        }
        assert_eq!(self.skip, 0, "skip count runs past the area");
        out
    }

    /// Floors a `0x64` at `z` carries: 7..0 on the surface, z-2..z+2 (max 15) below.
    pub fn floors_for(z: u8) -> usize {
        if z <= 7 {
            8
        } else {
            usize::from(z.saturating_add(2).min(15) - (z - 2)) + 1
        }
    }

    /// One server packet through the game-state dispatcher 0x45c370. Returns the opcode.
    pub fn packet(&mut self) -> u8 {
        let op = self.u8();
        match op {
            // 0x40d260
            0x0A => {
                self.u32();
                self.u16();
                self.u8();
            }
            // 0x40d430: `for (i = 0; i < 0x14; i++)`
            0x0B => {
                self.take(20);
            }
            0x14 | 0x15 => {
                self.str(4096);
            }
            0x16 => {
                self.str(4096);
                self.u8();
            }
            0x1E | 0x28 | 0x7C | 0x7F | 0xB1 => {}
            0x1F => {
                self.u32();
                self.u8();
            }
            // 0x417880
            0x64 => {
                let (_, _, z) = self.pos();
                self.area(Self::floors_for(z));
            }
            // 0x418130
            0x69 => {
                self.pos();
                self.tile();
                assert_eq!(self.skip, 0, "0x69 must end its tile without a skip");
            }
            // 0x40e5e0, 0x418350
            0x6A | 0x6B => {
                self.pos();
                self.u8();
                self.thing();
            }
            0x6C => {
                self.pos();
                self.u8();
            }
            0x6D => {
                self.pos();
                self.u8();
                self.pos();
            }
            // 0x40e8f0
            0x6E => {
                self.u8();
                self.item_with_id();
                self.str(30);
                self.u8();
                self.u8();
                let n = self.u8();
                for _ in 0..n {
                    self.item_with_id();
                }
            }
            0x6F | 0x79 | 0xB5 | 0xDC => {
                self.u8();
            }
            0x70 | 0x78 => {
                self.u8();
                self.item_with_id();
            }
            0x71 => {
                self.u8();
                self.u8();
                self.item_with_id();
            }
            0x72 | 0x82 => {
                self.u8();
                self.u8();
            }
            // 0x40f6a0
            0x7A => {
                let n = self.u8();
                for _ in 0..n {
                    self.u16();
                    self.u8();
                    self.str(35);
                    self.u32();
                    self.u32();
                    self.u32();
                }
            }
            // 0x40f900
            0x7B => {
                self.u32();
                let n = self.u8();
                for _ in 0..n {
                    self.u16();
                    self.u8();
                }
            }
            // 0x40fd00 / 0x40ff00 (0x4caed0 asserts at more than 100 items)
            0x7D | 0x7E => {
                self.str(30);
                let n = self.u8();
                assert!(n <= 100, "trade offer of {n} items");
                for _ in 0..n {
                    self.item_with_id();
                }
            }
            0x83 => {
                self.pos();
                assert!(self.u8() > 0, "Effect.Type > 0");
            }
            0x84 => {
                self.pos();
                self.u8();
                self.str(10);
            }
            0x85 => {
                self.pos();
                self.pos();
                assert!(self.u8() > 0, "Type>0");
            }
            0x86 | 0x8C | 0x92 => {
                self.u32();
                self.u8();
            }
            0x8D => {
                self.u32();
                self.u8();
                self.u8();
            }
            0x8E => {
                self.u32();
                let mut c = Creature::default();
                self.outfit(&mut c);
            }
            0x8F => {
                self.u32();
                self.u16();
            }
            0x90 => {
                self.u32();
                assert!(self.u8() <= 5, "unknown creature PK flag");
            }
            0x91 => {
                self.u32();
                assert!(self.u8() <= 10, "unknown creature party flag");
            }
            // 0x411940
            0x96 => {
                self.u32();
                self.u16();
                self.u16();
                self.str(8192);
                self.str(30);
                self.str(30);
            }
            0x97 => {
                self.u8();
                self.u32();
                self.str(8192);
            }
            // 0x411d00
            0xA0 => {
                self.u16();
                self.u16();
                self.u32();
                self.u32();
                self.u16();
                self.u8();
                self.u16();
                self.u16();
                self.u8();
                self.u8();
                self.u8();
                self.u16();
            }
            0xA1 => {
                self.take(14);
            }
            0xA2 | 0xAE | 0xB3 => {
                self.u16();
            }
            0xA3 | 0xD3 | 0xD4 => {
                self.u32();
            }
            // 0x412480
            0xAA => {
                self.u32();
                self.str(30);
                self.u16();
                let mode = self.u8();
                match mode {
                    1 | 2 | 3 | 5 | 0x13 | 0x14 => {
                        self.pos();
                    }
                    6 | 0x0A | 0x0B | 0x0C | 0x0E => {}
                    7 | 8 | 0x0D | 0x0F | 0x11 => {
                        self.u16();
                    }
                    9 => {
                        self.u32();
                    }
                    _ => panic!("unknown talk mode {mode} [bug0000649]"),
                }
                self.str(512);
            }
            0xAB => {
                let n = self.u8();
                for _ in 0..n {
                    self.u16();
                    self.str(30);
                }
            }
            0xAC => {
                self.u16();
                self.str(30);
            }
            0xAD | 0xAF | 0xB0 => {
                self.str(30);
            }
            0xB2 => {
                self.u16();
                self.str(40);
            }
            // 0x413a80
            0xB4 => {
                let mode = self.u8();
                assert!(mode <= 0x1D, "Mode>=0&&Mode<TALK_MODE_BEYONDLAST ({mode})");
                self.str(512);
            }
            // 0x413d70
            0xC8 => {
                self.u16();
                self.take(5);
                let n = self.u8();
                assert!(
                    (1..=25).contains(&n),
                    "In(AvailableOutfits,1,AVAILABLE_OUTFITS) ({n})"
                );
                for _ in 0..n {
                    self.u16();
                    self.str(30);
                    self.u8();
                }
            }
            0xD2 => {
                self.u32();
                self.str(30);
                self.u8();
            }
            0xDD => {
                self.pos();
                self.u8();
                self.str(512);
            }
            0xF0 => {
                let n = self.u16();
                for _ in 0..n {
                    self.u16();
                    self.str(50);
                    self.u8();
                }
            }
            0xF1 => {
                self.u16();
                let n = self.u8();
                for _ in 0..n {
                    self.str(50);
                    self.str(200);
                }
            }
            0xF2 => {
                self.str(512);
            }
            _ => panic!("unknown packet type during game: {op:#04x}"),
        }
        op
    }
}

/// Reads `bytes` as one server packet and checks the client consumed every byte.
pub fn read_one(bytes: &[u8]) -> u8 {
    let mut r = Reader::new(bytes);
    let op = r.packet();
    assert!(
        r.done(),
        "{op:#04x}: client stopped at byte {} of {}",
        r.at,
        bytes.len()
    );
    op
}

/// Reads a whole decrypted frame body (several packets) and returns the opcodes.
pub fn read_all(bytes: &[u8]) -> Vec<u8> {
    let mut r = Reader::new(bytes);
    let mut ops = Vec::new();
    while !r.done() {
        ops.push(r.packet());
    }
    ops
}

/// The client's sprite colour for a liquid's subtype byte (0x4fec60 jump table at
/// 0x4feca0): 0 none, 1 blue, 2 red, 3 brown, 4 green, 5 yellow, 6 white, 7 purple.
/// Subtypes above 17 draw blue.
pub fn liquid_sprite_colour(subtype: u8) -> u8 {
    const TABLE: [u8; 18] = [0, 1, 7, 3, 3, 2, 4, 3, 5, 6, 7, 2, 5, 3, 5, 6, 3, 3];
    TABLE.get(usize::from(subtype)).copied().unwrap_or(1)
}

/// Builds expected byte vectors field by field.
#[derive(Default)]
pub struct Bytes(pub Vec<u8>);

impl Bytes {
    pub fn op(op: u8) -> Self {
        Self(vec![op])
    }
    pub fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    pub fn u16(mut self, v: u16) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u32(mut self, v: u32) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn str(mut self, s: &str) -> Self {
        self.0.extend_from_slice(&(s.len() as u16).to_le_bytes());
        self.0.extend_from_slice(s.as_bytes());
        self
    }
    pub fn pos(self, x: u16, y: u16, z: u8) -> Self {
        self.u16(x).u16(y).u8(z)
    }
    pub fn raw(mut self, b: &[u8]) -> Self {
        self.0.extend_from_slice(b);
        self
    }
    pub fn done(self) -> Vec<u8> {
        self.0
    }
}
