//! A model of the 7.72 client's map, fed with a player's `wire` stream.
//!
//! The diff against the decompile only shows that two byte streams differ. This model
//! shows whether a stream makes sense to the client at all: it keeps the 18 x 14 x 8 map
//! the client keeps and reports every packet the client could not apply. It follows the
//! original client's handlers (`ReceiveMap`, `ReadField`, `ReceiveAddObject`,
//! `ReceiveChangeObject`, `ReceiveDeleteObject`, `ReceiveMoveCreature`, `ReceiveFloorUp`,
//! `ReceiveFloorDown` and `TMap::AddObject`).
//!
//! It reports:
//! - a creature added while the map already shows it (the old body never moves again);
//! - a change, delete or move at a stack position the field does not have;
//! - a move of something that is not a creature (`bug0000017`), or onto a field without
//!   ground (`bug0000484`);
//! - a known-creature entry (`0x62`, `0x63`) for a creature the client was never told about;
//! - a field with more than ten objects, a position off the map, an unknown packet type
//!   and a packet that ends early.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use tfs_rust_content::items::ItemDatabase;

const MAP_X: i32 = 18;
const MAP_Y: i32 = 14;
const MAP_Z: i32 = 8;
const OBJECTS_PER_POINT: usize = 10;
const FIELD_END: u16 = 0xFF00;
const UNKNOWN_CREATURE: u16 = 0x61;
const OUTDATED_CREATURE: u16 = 0x62;
const CREATURE: u16 = 0x63;

/// Where `TMap::AddObject` puts an object type: the client's BANK, CLIP, BOTTOM and TOP
/// flags, in that order, then creatures, then everything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackClass {
    Bank,
    Clip,
    Bottom,
    Top,
    Other,
}

/// What the client's data file says about an object type.
#[derive(Debug, Clone, Copy)]
pub struct ObjectKind {
    pub class: StackClass,
    /// Whether one data byte follows the type on the wire (stackable, pool or liquid
    /// container).
    pub data_byte: bool,
}

/// Object kinds by client type id.
#[derive(Debug, Default, Clone)]
pub struct ObjectKinds {
    kinds: HashMap<u16, ObjectKind>,
}

impl ObjectKinds {
    /// The data pack's item table says the same as the 7.72 `objects.srv` about these
    /// flags: ground is BANK, and the always-on-top orders 1, 2 and 3 are CLIP, BOTTOM
    /// and TOP.
    pub fn from_items(items: &ItemDatabase) -> Self {
        let mut kinds = HashMap::new();
        for ty in items.items.values() {
            let class = if ty.is_ground_tile() {
                StackClass::Bank
            } else {
                match ty.always_on_top_order {
                    1 => StackClass::Clip,
                    2 => StackClass::Bottom,
                    3 => StackClass::Top,
                    _ => StackClass::Other,
                }
            };
            let data_byte = ty.stackable() || ty.is_splash() || ty.is_fluid_container();
            kinds.insert(ty.client_id, ObjectKind { class, data_byte });
        }
        Self { kinds }
    }

    pub fn insert(&mut self, client_id: u16, kind: ObjectKind) {
        self.kinds.insert(client_id, kind);
    }

    fn get(&self, client_id: u16) -> Option<ObjectKind> {
        self.kinds.get(&client_id).copied()
    }
}

/// One object on a map field: an object type with its data byte, or a creature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Object {
    Item(u16),
    Creature(u32),
}

/// A player's wire bytes with every `<label>` turned back into a four-byte id.
struct Bytes {
    data: Vec<u8>,
    at: usize,
}

/// The stream ended inside a packet.
struct Short;

impl Bytes {
    fn u8(&mut self) -> Result<u8, Short> {
        let v = *self.data.get(self.at).ok_or(Short)?;
        self.at += 1;
        Ok(v)
    }

    fn u16(&mut self) -> Result<u16, Short> {
        Ok(u16::from(self.u8()?) | u16::from(self.u8()?) << 8)
    }

    fn u32(&mut self) -> Result<u32, Short> {
        Ok(u32::from(self.u16()?) | u32::from(self.u16()?) << 16)
    }

    fn skip(&mut self, n: usize) -> Result<(), Short> {
        if self.at + n > self.data.len() {
            return Err(Short);
        }
        self.at += n;
        Ok(())
    }

    fn string(&mut self) -> Result<(), Short> {
        let n = usize::from(self.u16()?);
        self.skip(n)
    }

    fn pos(&mut self) -> Result<(i32, i32, i32), Short> {
        Ok((
            i32::from(self.u16()?),
            i32::from(self.u16()?),
            i32::from(self.u8()?),
        ))
    }
}

/// The client's view of the game for one player.
pub struct ClientModel<'a> {
    kinds: &'a ObjectKinds,
    /// Ids the stream's labels stand for, and back.
    ids: HashMap<String, u32>,
    labels: HashMap<u32, String>,
    fields: Vec<Vec<Object>>,
    pos: (i32, i32, i32),
    known: HashSet<u32>,
    skip_fields: i32,
    beat: i64,
    /// Set once the stream cannot be followed any more.
    lost: bool,
    problems: Vec<String>,
}

impl<'a> ClientModel<'a> {
    /// `players` are the scenario's player labels in login order. The lab writes a label
    /// wherever four bytes equal a creature id, which can be plain data (a speed, skull
    /// and shield followed by a skip count look like the first player's id), so a
    /// player's label has to turn back into its real id. In the lab that is the player's
    /// character id: 1 for the first player, 2 for the second.
    pub fn new(kinds: &'a ObjectKinds, players: &[String]) -> Self {
        let mut ids = HashMap::new();
        let mut labels = HashMap::new();
        for (i, label) in players.iter().enumerate() {
            let id = 1 + i as u32;
            ids.insert(label.clone(), id);
            labels.insert(id, label.clone());
        }
        Self {
            kinds,
            ids,
            labels,
            fields: vec![Vec::new(); (MAP_X * MAP_Y * MAP_Z) as usize],
            pos: (0, 0, 0),
            known: HashSet::new(),
            skip_fields: 0,
            beat: 0,
            lost: false,
            problems: Vec::new(),
        }
    }

    /// Everything the client could not apply, in stream order.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// Apply one `wire` line: the bytes a player was sent in a beat.
    pub fn feed(&mut self, beat: i64, hex: &str) {
        if self.lost {
            return;
        }
        self.beat = beat;
        let Some(data) = self.decode(hex) else {
            self.problem("the wire line is not hex".to_owned());
            self.lost = true;
            return;
        };
        let mut bytes = Bytes { data, at: 0 };
        while bytes.at < bytes.data.len() {
            let start = bytes.at;
            let Ok(kind) = bytes.u8() else { break };
            match self.packet(kind, &mut bytes) {
                Ok(true) => {}
                Ok(false) => {
                    self.problem(format!(
                        "unknown packet type 0x{kind:02x} at byte {start}; the rest of the stream is not checked"
                    ));
                    self.lost = true;
                    return;
                }
                Err(Short) => {
                    self.problem(format!(
                        "packet 0x{kind:02x} at byte {start} ends early; the rest of the stream is not checked"
                    ));
                    self.lost = true;
                    return;
                }
            }
        }
    }

    fn decode(&mut self, hex: &str) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(hex.len() / 2);
        let mut rest = hex;
        while !rest.is_empty() {
            if let Some(tail) = rest.strip_prefix('<') {
                let end = tail.find('>')?;
                let label = &tail[..end];
                let next = 0x7000_0000 + self.ids.len() as u32;
                let id = *self.ids.entry(label.to_owned()).or_insert(next);
                self.labels.entry(id).or_insert_with(|| label.to_owned());
                out.extend_from_slice(&id.to_le_bytes());
                rest = &tail[end + 1..];
            } else {
                let byte = rest.get(..2)?;
                out.push(u8::from_str_radix(byte, 16).ok()?);
                rest = &rest[2..];
            }
        }
        Some(out)
    }

    fn problem(&mut self, text: String) {
        self.problems.push(format!("beat {}: {text}", self.beat));
    }

    fn name(&self, id: u32) -> String {
        self.labels
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("#{id}"))
    }

    // --- The map (`TMap`) -------------------------------------------------------------

    /// The map level of the centre's floor (`TMap::GetLevel`).
    fn level(&self) -> i32 {
        if self.pos.2 <= 7 { 7 - self.pos.2 } else { 2 }
    }

    /// `TMap::WorldToMap`, or `None` when the position is not on the client's map.
    fn world_to_map(&self, (x, y, z): (i32, i32, i32)) -> Option<(i32, i32, i32)> {
        let dz = self.pos.2 - z;
        let r = (
            x + 8 - self.pos.0 - dz,
            y + 6 - self.pos.1 - dz,
            self.level() + dz,
        );
        ((0..MAP_X).contains(&r.0) && (0..MAP_Y).contains(&r.1) && (0..MAP_Z).contains(&r.2))
            .then_some(r)
    }

    /// `TMap::MapToWorld`.
    fn map_to_world(&self, (rx, ry, rz): (i32, i32, i32)) -> (i32, i32, i32) {
        let dz = rz - self.level();
        (
            rx + self.pos.0 - 8 + dz,
            ry + self.pos.1 - 6 + dz,
            self.pos.2 - dz,
        )
    }

    fn index((rx, ry, rz): (i32, i32, i32)) -> usize {
        ((rz * MAP_Y + ry) * MAP_X + rx) as usize
    }

    fn field(&mut self, r: (i32, i32, i32)) -> &mut Vec<Object> {
        &mut self.fields[Self::index(r)]
    }

    fn class(&self, object: Object) -> StackClass {
        match object {
            Object::Creature(_) => StackClass::Other,
            Object::Item(ty) => self.kinds.get(ty).map_or(StackClass::Other, |k| k.class),
        }
    }

    /// `AddPosition` (`MapPoint.h`): ground first, then borders, bottom and top objects,
    /// a new creature above the creatures and any other object below them.
    fn add_position(&self, r: (i32, i32, i32), object: Object) -> usize {
        let rank = |c: StackClass| match c {
            StackClass::Bank => 0,
            StackClass::Clip => 1,
            StackClass::Bottom => 2,
            StackClass::Top => 3,
            StackClass::Other => 4,
        };
        let mine = rank(self.class(object));
        let is_creature = matches!(object, Object::Creature(_));
        let objects = &self.fields[Self::index(r)];
        objects
            .iter()
            .position(|here| {
                let theirs = rank(self.class(*here));
                mine < theirs
                    || mine == theirs && (is_creature || !matches!(here, Object::Creature(_)))
            })
            .unwrap_or(objects.len())
    }

    /// `TMap::AddObject`; nothing happens on a full field past its top.
    fn add_object(&mut self, r: (i32, i32, i32), object: Object) {
        let at = self.add_position(r, object);
        if at < OBJECTS_PER_POINT {
            let field = self.field(r);
            if field.len() >= OBJECTS_PER_POINT {
                field.pop();
            }
            field.insert(at, object);
        }
    }

    fn shift(&mut self, dx: i32, dy: i32) {
        self.pos.0 -= dx;
        self.pos.1 -= dy;
        let mut next = vec![Vec::new(); self.fields.len()];
        for rz in 0..MAP_Z {
            for ry in 0..MAP_Y {
                for rx in 0..MAP_X {
                    let from = (rx - dx, ry - dy, rz);
                    if (0..MAP_X).contains(&from.0) && (0..MAP_Y).contains(&from.1) {
                        next[Self::index((rx, ry, rz))] =
                            std::mem::take(&mut self.fields[Self::index(from)]);
                    }
                }
            }
        }
        self.fields = next;
    }

    /// `TMap::ShiftLevel`: positive moves every level up by `dz`; after that the levels
    /// from 5 on are cleared as well.
    fn shift_level(&mut self, dz: i32) {
        let mut next = vec![Vec::new(); self.fields.len()];
        for rz in 0..MAP_Z {
            let from = rz - dz;
            if !(0..MAP_Z).contains(&from) || dz > 0 && rz >= 5 {
                continue;
            }
            for ry in 0..MAP_Y {
                for rx in 0..MAP_X {
                    next[Self::index((rx, ry, rz))] =
                        std::mem::take(&mut self.fields[Self::index((rx, ry, from))]);
                }
            }
        }
        self.fields = next;
    }

    fn find_creature(&self, id: u32) -> Option<(i32, i32, i32)> {
        for rz in 0..MAP_Z {
            for ry in 0..MAP_Y {
                for rx in 0..MAP_X {
                    if self.fields[Self::index((rx, ry, rz))].contains(&Object::Creature(id)) {
                        return Some(self.map_to_world((rx, ry, rz)));
                    }
                }
            }
        }
        None
    }

    fn describe(&self, r: (i32, i32, i32)) -> String {
        let mut out = String::new();
        for object in &self.fields[Self::index(r)] {
            match object {
                Object::Item(ty) => write!(out, " {ty}"),
                Object::Creature(id) => write!(out, " <{}>", self.name(*id)),
            }
            .ok();
        }
        if out.is_empty() {
            out.push_str(" nothing");
        }
        out
    }

    // --- Reading objects --------------------------------------------------------------

    fn object_data(&mut self, ty: u16, bytes: &mut Bytes) -> Result<(), Short> {
        match self.kinds.get(ty) {
            Some(kind) => {
                if kind.data_byte {
                    bytes.u8()?;
                }
            }
            None => self.problem(format!("object type {ty} is not in the item table")),
        }
        Ok(())
    }

    fn outfit(bytes: &mut Bytes) -> Result<(), Short> {
        if bytes.u16()? == 0 {
            bytes.u16()?;
        } else {
            bytes.skip(4)?;
        }
        Ok(())
    }

    /// `ReadCreature`: the rest of a creature entry after its `0x61`, `0x62` or `0x63`.
    fn creature(&mut self, ty: u16, bytes: &mut Bytes) -> Result<u32, Short> {
        let id;
        if ty == UNKNOWN_CREATURE {
            let remove = bytes.u32()?;
            id = bytes.u32()?;
            if remove != 0 && remove != id {
                if let Some(at) = self.find_creature(remove) {
                    self.problem(format!(
                        "the server tells the client to forget <{}>, which is still on its map at {at:?}",
                        self.name(remove)
                    ));
                }
                self.known.remove(&remove);
            }
            self.known.insert(id);
            bytes.string()?;
            bytes.skip(2)?;
            Self::outfit(bytes)?;
            bytes.skip(6)?;
        } else if ty == OUTDATED_CREATURE {
            id = bytes.u32()?;
            if !self.known.contains(&id) {
                self.problem(format!(
                    "the server sends <{}> as a known creature (0x62), but never introduced it (0x61)",
                    self.name(id)
                ));
            }
            // The server always writes the full block; the original client skips a
            // different number of bytes for a creature it does not know.
            bytes.skip(2)?;
            Self::outfit(bytes)?;
            bytes.skip(6)?;
        } else {
            id = bytes.u32()?;
            if !self.known.contains(&id) {
                self.problem(format!(
                    "the server sends <{}> as a known creature (0x63), but never introduced it (0x61)",
                    self.name(id)
                ));
            }
            bytes.u8()?;
        }
        Ok(id)
    }

    fn object(&mut self, ty: u16, bytes: &mut Bytes) -> Result<Object, Short> {
        if matches!(ty, UNKNOWN_CREATURE | OUTDATED_CREATURE | CREATURE) {
            Ok(Object::Creature(self.creature(ty, bytes)?))
        } else {
            self.object_data(ty, bytes)?;
            Ok(Object::Item(ty))
        }
    }

    /// `ReadField`: objects are appended until a word of `FIELD_END` or above, which
    /// also says how many of the next fields are empty.
    fn read_field(&mut self, r: (i32, i32, i32), bytes: &mut Bytes) -> Result<(), Short> {
        if self.skip_fields >= 1 {
            self.skip_fields -= 1;
            return Ok(());
        }
        loop {
            let ty = bytes.u16()?;
            if ty >= FIELD_END {
                self.skip_fields = i32::from(ty - FIELD_END);
                return Ok(());
            }
            let object = self.object(ty, bytes)?;
            if let Object::Creature(id) = object
                && let Some(at) = self.find_creature(id)
            {
                self.problem(format!(
                    "a map description draws <{}> at {:?}, but the client has it at {at:?} already",
                    self.name(id),
                    self.map_to_world(r)
                ));
            }
            if self.field(r).len() >= OBJECTS_PER_POINT {
                self.problem(format!(
                    "a map description puts more than ten objects on {:?}",
                    self.map_to_world(r)
                ));
            } else {
                self.field(r).push(object);
            }
        }
    }

    /// `ReadMap`: the given columns and rows on every floor the client keeps.
    fn read_map(&mut self, x: (i32, i32), y: (i32, i32), bytes: &mut Bytes) -> Result<(), Short> {
        let (mut floor, end, step) = if self.pos.2 < 8 {
            (0, 8, 1)
        } else {
            (4, (self.pos.2 - 14).max(-1), -1)
        };
        self.skip_fields = 0;
        while floor != end {
            for rx in x.0..=x.1 {
                for ry in y.0..=y.1 {
                    self.read_field((rx, ry, floor), bytes)?;
                }
            }
            floor += step;
        }
        Ok(())
    }

    fn read_floor(&mut self, rz: i32, bytes: &mut Bytes) -> Result<(), Short> {
        for rx in 0..MAP_X {
            for ry in 0..MAP_Y {
                self.read_field((rx, ry, rz), bytes)?;
            }
        }
        Ok(())
    }

    /// A packet's world position on the client's map, or a problem.
    fn on_map(&mut self, what: &str, world: (i32, i32, i32)) -> Option<(i32, i32, i32)> {
        let r = self.world_to_map(world);
        if r.is_none() {
            self.problem(format!(
                "{what} at {world:?}, which is not on the client's map (centre {:?})",
                self.pos
            ));
        }
        r
    }

    // --- Packets ------------------------------------------------------------------------

    /// Apply one packet. `Ok(false)` is a type the 7.72 client does not know.
    fn packet(&mut self, kind: u8, b: &mut Bytes) -> Result<bool, Short> {
        match kind {
            0x0A => b.skip(7)?,
            0x0B => b.skip(32)?,
            0x14 | 0x15 | 0xAD | 0xAF | 0xB0 => b.string()?,
            0x16 => {
                b.string()?;
                b.u8()?;
            }
            0x1E | 0x7F | 0xA3 | 0xB1 => {}
            0x64 => {
                self.pos = b.pos()?;
                for field in &mut self.fields {
                    field.clear();
                }
                self.read_map((0, MAP_X - 1), (0, MAP_Y - 1), b)?;
            }
            0x65 => {
                self.shift(0, 1);
                self.read_map((0, MAP_X - 1), (0, 0), b)?;
            }
            0x66 => {
                self.shift(-1, 0);
                self.read_map((MAP_X - 1, MAP_X - 1), (0, MAP_Y - 1), b)?;
            }
            0x67 => {
                self.shift(0, -1);
                self.read_map((0, MAP_X - 1), (MAP_Y - 1, MAP_Y - 1), b)?;
            }
            0x68 => {
                self.shift(1, 0);
                self.read_map((0, 0), (0, MAP_Y - 1), b)?;
            }
            0x69 => self.receive_field(b)?,
            0x6A => self.receive_add_object(b)?,
            0x6B => self.receive_change_object(b)?,
            0x6C => self.receive_delete_object(b)?,
            0x6D => self.receive_move_creature(b)?,
            0x6E => {
                b.u8()?;
                b.u16()?;
                b.string()?;
                b.skip(2)?;
                self.objects(b)?;
            }
            0x6F | 0x79 | 0xA2 | 0xB5 => b.skip(1)?,
            0x70 | 0x78 => {
                b.u8()?;
                let ty = b.u16()?;
                self.object_data(ty, b)?;
            }
            0x71 => {
                b.skip(2)?;
                let ty = b.u16()?;
                self.object_data(ty, b)?;
            }
            0x72 | 0x82 => b.skip(2)?,
            0x7D | 0x7E => {
                b.string()?;
                self.objects(b)?;
            }
            0x83 => b.skip(6)?,
            0x84 => {
                b.skip(6)?;
                b.string()?;
            }
            0x85 => b.skip(11)?,
            0x86 | 0x8C | 0x90 | 0x91 => b.skip(5)?,
            0x8D | 0x8F => b.skip(6)?,
            0x8E => {
                b.u32()?;
                Self::outfit(b)?;
            }
            0x96 => {
                b.skip(8)?;
                b.string()?;
                b.string()?;
            }
            0x97 => {
                b.skip(5)?;
                b.string()?;
            }
            0xA0 => b.skip(20)?,
            0xA1 => b.skip(14)?,
            0xAA => return self.receive_talk(b),
            0xAB => {
                for _ in 0..b.u8()? {
                    b.u16()?;
                    b.string()?;
                }
            }
            0xAC | 0xB2 => {
                b.u16()?;
                b.string()?;
            }
            0xAE | 0xB3 => b.skip(2)?,
            0xB4 => {
                b.u8()?;
                b.string()?;
            }
            0xBE => self.receive_floor_up(b)?,
            0xBF => self.receive_floor_down(b)?,
            0xC8 => b.skip(10)?,
            0xD2 => {
                b.u32()?;
                b.string()?;
                b.u8()?;
            }
            0xD3 | 0xD4 => b.skip(4)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// A count byte and that many objects (containers and trade offers).
    fn objects(&mut self, b: &mut Bytes) -> Result<(), Short> {
        for _ in 0..b.u8()? {
            let ty = b.u16()?;
            self.object_data(ty, b)?;
        }
        Ok(())
    }

    /// `ReceiveTalk`. `Ok(false)` is the client's "unknown talk mode" error.
    fn receive_talk(&mut self, b: &mut Bytes) -> Result<bool, Short> {
        b.u32()?;
        b.string()?;
        let mode = b.u8()?;
        match mode {
            1..=3 | 16 | 17 => b.skip(5)?,
            4 | 7..=9 | 11 => {}
            5 | 10 | 12 | 14 => b.skip(2)?,
            6 => b.skip(4)?,
            _ => {
                self.problem(format!("talk mode {mode} is unknown to the client"));
                return Ok(false);
            }
        }
        b.string()?;
        Ok(true)
    }

    fn receive_field(&mut self, b: &mut Bytes) -> Result<(), Short> {
        let world = b.pos()?;
        let Some(r) = self.on_map("the server describes a field", world) else {
            // The field's objects cannot be stored, but they still have to be read.
            self.skip_fields = 0;
            let keep = std::mem::take(self.field((0, 0, 0)));
            self.read_field((0, 0, 0), b)?;
            *self.field((0, 0, 0)) = keep;
            return Ok(());
        };
        self.field(r).clear();
        self.skip_fields = 0;
        self.read_field(r, b)
    }

    fn receive_add_object(&mut self, b: &mut Bytes) -> Result<(), Short> {
        let world = b.pos()?;
        let ty = b.u16()?;
        let r = self.on_map("the server adds an object", world);
        let object = self.object(ty, b)?;
        if let Object::Creature(id) = object
            && let Some(at) = self.find_creature(id)
        {
            self.problem(format!(
                "the server adds <{}> at {world:?}, but the client has it at {at:?} already and was never told to remove it: a frozen copy stays",
                self.name(id)
            ));
        }
        if let Some(r) = r {
            self.add_object(r, object);
        }
        Ok(())
    }

    fn receive_change_object(&mut self, b: &mut Bytes) -> Result<(), Short> {
        let world = b.pos()?;
        let at = usize::from(b.u8()?);
        let ty = b.u16()?;
        let r = self.on_map("the server changes an object", world);
        let object = self.object(ty, b)?;
        let Some(r) = r else { return Ok(()) };
        if at >= self.field(r).len() {
            let field = self.describe(r);
            self.problem(format!(
                "the server changes stack position {at} of {world:?}, which the client does not have; field:{field}"
            ));
            return Ok(());
        }
        self.field(r)[at] = object;
        Ok(())
    }

    fn receive_delete_object(&mut self, b: &mut Bytes) -> Result<(), Short> {
        let world = b.pos()?;
        let at = usize::from(b.u8()?);
        let Some(r) = self.on_map("the server deletes an object", world) else {
            return Ok(());
        };
        if at >= self.field(r).len() {
            let field = self.describe(r);
            self.problem(format!(
                "the server deletes stack position {at} of {world:?}, which the client does not have; field:{field}"
            ));
            return Ok(());
        }
        self.field(r).remove(at);
        Ok(())
    }

    fn receive_move_creature(&mut self, b: &mut Bytes) -> Result<(), Short> {
        let from = b.pos()?;
        let at = usize::from(b.u8()?);
        let to = b.pos()?;
        let (Some(s), Some(z)) = (
            self.on_map("the server moves a creature from", from),
            self.on_map("the server moves a creature to", to),
        ) else {
            return Ok(());
        };
        let object = self.field(s).get(at).copied();
        let Some(Object::Creature(id)) = object else {
            let field = self.describe(s);
            self.problem(format!(
                "the server moves a creature from stack position {at} of {from:?} to {to:?}, where the client has no creature [bug0000017]; field:{field}"
            ));
            return Ok(());
        };
        let teleport = from.2 != to.2 || (to.0 - from.0).abs() >= 2 || (to.1 - from.1).abs() >= 2;
        let first = self.field(z).first().copied();
        let ground = first.is_some_and(|o| self.class(o) == StackClass::Bank);
        if !teleport && !ground {
            self.problem(format!(
                "the server moves <{}> to {to:?}, where the client has no ground [bug0000484]",
                self.name(id)
            ));
        }
        self.field(s).remove(at);
        self.add_object(z, Object::Creature(id));
        Ok(())
    }

    fn receive_floor_up(&mut self, b: &mut Bytes) -> Result<(), Short> {
        self.pos = (self.pos.0 + 1, self.pos.1 + 1, self.pos.2 - 1);
        if self.pos.2 == 7 {
            self.shift_level(-3);
            self.skip_fields = 0;
            for rz in 2..8 {
                self.read_floor(rz, b)?;
            }
        } else if self.pos.2 >= 8 {
            self.shift_level(-1);
            self.skip_fields = 0;
            self.read_floor(4, b)?;
        }
        Ok(())
    }

    fn receive_floor_down(&mut self, b: &mut Bytes) -> Result<(), Short> {
        self.pos = (self.pos.0 - 1, self.pos.1 - 1, self.pos.2 + 1);
        if self.pos.2 == 8 {
            self.shift_level(3);
            self.skip_fields = 0;
            for rz in (0..=2).rev() {
                self.read_floor(rz, b)?;
            }
        } else if self.pos.2 >= 9 {
            self.shift_level(1);
            self.skip_fields = 0;
            if self.pos.2 < 14 {
                self.read_floor(0, b)?;
            }
        }
        Ok(())
    }
}

/// Run every player's `wire` lines of a JSONL trace through a model each. `players` are
/// the scenario's player labels in login order. Returns the problems as
/// `player: beat N: text` lines.
pub fn check_trace(kinds: &ObjectKinds, players: &[String], trace: &str) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    let mut models: HashMap<String, ClientModel<'_>> = HashMap::new();
    for raw in trace.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
            continue;
        };
        if value.get("k").and_then(serde_json::Value::as_str) != Some("wire") {
            continue;
        }
        let (Some(player), Some(hex)) = (
            value.get("c").and_then(serde_json::Value::as_str),
            value.get("hex").and_then(serde_json::Value::as_str),
        ) else {
            continue;
        };
        let beat = value
            .get("b")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(-1);
        if !models.contains_key(player) {
            order.push(player.to_owned());
        }
        models
            .entry(player.to_owned())
            .or_insert_with(|| ClientModel::new(kinds, players))
            .feed(beat, hex);
    }
    let mut out = Vec::new();
    for player in order {
        for problem in models[&player].problems() {
            out.push(format!("{player}: {problem}"));
        }
    }
    out
}
