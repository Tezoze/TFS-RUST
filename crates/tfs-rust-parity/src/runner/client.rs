//! Scenario commands as the bytes the scenario version's client sends, parsed by the
//! live packet parser of that version (`game_parse::parse_game_packet`).
//!
//! 7.72 runs keep building the old commands' packets directly (`packet_for`), so the
//! parity traces do not move. 8.0 and 8.60 runs, and the simulation-only commands on any
//! version, go through here. Layouts: `docs/860/CLIENT_860_SEND.md` §4 (8.60); the 8.0
//! client sends the 7.72 talk numbers, a `u8` shared-experience flag and no attack
//! sequence.

use anyhow::{Result, anyhow, bail};
use tfs_rust_common::{GamePacket, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_core::game_world::GameWorld;

use super::{Actor, offset, offset_z, stack_pos_of, wire_id};
use crate::scenario::{Action, Dir, PartyOp, TalkKind};

/// Builds client packets for one run; keeps the 8.60 attack/follow sequence counter.
pub(super) struct ClientEncoder {
    version: ProtocolVersion,
    sequence: u32,
}

struct Buf(Vec<u8>);

impl Buf {
    fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn str(&mut self, s: &str) -> &mut Self {
        self.u16(u16::try_from(s.len()).unwrap_or(u16::MAX));
        self.0.extend_from_slice(s.as_bytes());
        self
    }
    fn pos(&mut self, p: Position) -> &mut Self {
        self.u16(p.x).u16(p.y).u8(p.z)
    }
}

/// The client's code for a step in an auto-walk path (`CLIENT_860_SEND.md` 0x64).
fn path_code(d: Dir) -> u8 {
    match d {
        Dir::E => 1,
        Dir::Ne => 2,
        Dir::N => 3,
        Dir::Nw => 4,
        Dir::W => 5,
        Dir::Sw => 6,
        Dir::S => 7,
        Dir::Se => 8,
    }
}

fn player_name(label: &str) -> String {
    format!("Parity {label}")
}

impl ClientEncoder {
    pub(super) fn new(version: ProtocolVersion) -> Self {
        Self {
            version,
            sequence: 0,
        }
    }

    /// The packet the client sends for `action`, as the server parses it.
    pub(super) fn packet(
        &mut self,
        action: &Action,
        world: &GameWorld,
        actors: &[Actor],
    ) -> Result<GamePacket> {
        let bytes = self.bytes(action, world, actors)?;
        let mut msg = tfs_rust_net::NetworkMessage::from_bytes(&bytes);
        tfs_rust_net::game_parse::parse_game_packet(&mut msg, self.version)
            .map(|(_, p)| p)
            .map_err(|e| {
                anyhow!(
                    "the {} server does not take `{action:?}` ({:02x?}): {e}",
                    self.version,
                    bytes
                )
            })
    }

    fn bytes(&mut self, action: &Action, world: &GameWorld, actors: &[Actor]) -> Result<Vec<u8>> {
        let v = self.version;
        let caps = v.caps();
        // Item ids in a scenario are catalog ids; the client sends its own (8.60 ids).
        let wid = |t: u16| {
            if t == 99 {
                99
            } else {
                world.items_db.wire_id_for_server(ItemTypeId(t))
            }
        };
        let creature = |label: &str| -> Result<u32> {
            let cid = actors
                .iter()
                .find(|a| a.label == label)
                .and_then(|a| a.cid)
                .ok_or_else(|| anyhow!("target `{label}` was not created"))?;
            Ok(wire_id(world, cid))
        };
        let map_stack = |pos: Position, item: u16| {
            if item == 99 {
                1
            } else {
                stack_pos_of(world, pos, item).unwrap_or(1)
            }
        };
        let mut b = Buf(Vec::new());
        match action {
            Action::Go(d) => {
                b.u8(match d {
                    Dir::N => 0x65,
                    Dir::E => 0x66,
                    Dir::S => 0x67,
                    Dir::W => 0x68,
                    Dir::Ne => 0x6A,
                    Dir::Se => 0x6B,
                    Dir::Sw => 0x6C,
                    Dir::Nw => 0x6D,
                });
            }
            Action::Turn(d) => {
                b.u8(match d {
                    Dir::N => 0x6F,
                    Dir::E => 0x70,
                    Dir::S => 0x71,
                    _ => 0x72,
                });
            }
            Action::Path(steps) => {
                b.u8(0x64).u8(u8::try_from(steps.len())?);
                for d in steps {
                    b.u8(path_code(*d));
                }
            }
            Action::PathRaw(_) | Action::Send(_) => bail!("raw packets are sent as written"),
            Action::Stop => {
                b.u8(0x69);
            }
            Action::Cancel => {
                b.u8(0xBE);
            }
            Action::Logout => {
                b.u8(0x14);
            }
            Action::Attack(t) | Action::Follow(t) => {
                let op = if matches!(action, Action::Attack(_)) {
                    0xA1
                } else {
                    0xA2
                };
                b.u8(op).u32(creature(t)?);
                if caps.attack_sequence {
                    self.sequence += 1;
                    b.u32(self.sequence);
                }
            }
            Action::Tactics {
                fight,
                chase,
                secure,
            } => {
                b.u8(0xA0).u8(*fight).u8(*chase).u8(*secure);
            }
            Action::Move {
                item,
                from,
                to,
                to_dz,
                count,
                stack,
            } => {
                let from_pos = offset(from.0, from.1);
                let stack = match stack {
                    Some(s) => *s,
                    None if *item == 99 => 1,
                    None => stack_pos_of(world, from_pos, *item)?,
                };
                b.u8(0x78)
                    .pos(from_pos)
                    .u16(wid(*item))
                    .u8(stack)
                    .pos(offset_z(to.0, to.1, *to_dz))
                    .u8(*count);
            }
            Action::Take {
                item,
                from,
                slot,
                count,
            } => {
                let from_pos = offset(from.0, from.1);
                b.u8(0x78)
                    .pos(from_pos)
                    .u16(wid(*item))
                    .u8(stack_pos_of(world, from_pos, *item)?)
                    .pos(Position::new(0xFFFF, u16::from(*slot), 0))
                    .u8(*count);
            }
            Action::Drop { item, slot, to } => {
                b.u8(0x78)
                    .pos(Position::new(0xFFFF, slot.y, slot.z))
                    .u16(wid(*item))
                    .u8(slot.z)
                    .pos(offset(to.0, to.1))
                    .u8(1);
            }
            Action::Shift { item, from, to } => {
                b.u8(0x78)
                    .pos(Position::new(0xFFFF, u16::from(*from), 0))
                    .u16(wid(*item))
                    .u8(0)
                    .pos(Position::new(0xFFFF, u16::from(*to), 0))
                    .u8(1);
            }
            Action::MoveInto { item, from, window } => {
                let from_pos = offset(from.0, from.1);
                b.u8(0x78)
                    .pos(from_pos)
                    .u16(wid(*item))
                    .u8(stack_pos_of(world, from_pos, *item)?)
                    .pos(Position::new(0xFFFF, 0x40 + u16::from(*window), 0))
                    .u8(1);
            }
            Action::Use { item, at } => {
                let pos = offset(at.0, at.1);
                b.u8(0x82)
                    .pos(pos)
                    .u16(wid(*item))
                    .u8(map_stack(pos, *item))
                    .u8(0);
            }
            Action::UseCarried { item, slot } => {
                b.u8(0x82)
                    .pos(Position::new(0xFFFF, slot.y, slot.z))
                    .u16(wid(*item))
                    .u8(slot.z)
                    .u8(0);
            }
            Action::Look { item, at, stack } => {
                b.u8(0x8C)
                    .pos(offset(at.0, at.1))
                    .u16(wid(*item))
                    .u8(*stack);
            }
            Action::UseWith {
                item,
                slot,
                target,
                at,
            } => {
                let to = offset(at.0, at.1);
                b.u8(0x83)
                    .pos(Position::new(0xFFFF, slot.y, slot.z))
                    .u16(wid(*item))
                    .u8(slot.z)
                    .pos(to)
                    .u16(wid(*target))
                    .u8(map_stack(to, *target));
            }
            Action::UseWithMap {
                item,
                from,
                target,
                at,
            } => {
                let from_pos = offset(from.0, from.1);
                let to = offset(at.0, at.1);
                b.u8(0x83)
                    .pos(from_pos)
                    .u16(wid(*item))
                    .u8(map_stack(from_pos, *item))
                    .pos(to)
                    .u16(wid(*target))
                    .u8(map_stack(to, *target));
            }
            Action::UseOn { item, slot, target } => {
                b.u8(0x84)
                    .pos(Position::new(0xFFFF, slot.y, slot.z))
                    .u16(wid(*item))
                    .u8(slot.z)
                    .u32(creature(target)?);
            }
            Action::Trade { item, at, partner } => {
                let pos = offset(at.0, at.1);
                b.u8(0x7D)
                    .pos(pos)
                    .u16(wid(*item))
                    .u8(map_stack(pos, *item))
                    .u32(creature(partner)?);
            }
            Action::AcceptTrade => {
                b.u8(0x7F);
            }
            Action::CloseTrade => {
                b.u8(0x80);
            }
            Action::Say(text) => {
                b.u8(0x96).u8(1).str(text);
            }
            Action::Talk { kind, text } => {
                let renumbered = caps.talk_modes_840;
                b.u8(0x96);
                match kind {
                    TalkKind::Whisper => b.u8(2),
                    TalkKind::Yell => b.u8(3),
                    TalkKind::Npc if caps.npc_channel => b.u8(4),
                    TalkKind::Npc => bail!("the {v} client has no NPC channel (8.2)"),
                    TalkKind::Channel(id) => b.u8(if renumbered { 7 } else { 5 }).u16(*id),
                    TalkKind::Private(to) => {
                        b.u8(if renumbered { 6 } else { 4 }).str(&player_name(to))
                    }
                };
                b.str(text);
            }
            Action::OpenChannel(id) => {
                b.u8(0x98).u16(*id);
            }
            Action::CloseChannel(id) => {
                b.u8(0x99).u16(*id);
            }
            Action::RequestChannels => {
                b.u8(0x97);
            }
            Action::CloseNpcChannel => {
                b.u8(0x9E);
            }
            Action::Buy {
                item,
                amount,
                subtype,
                ignore_cap,
                backpacks,
            } => {
                b.u8(0x7A)
                    .u16(wid(*item))
                    .u8(*subtype)
                    .u8(*amount)
                    .u8(u8::from(*ignore_cap))
                    .u8(u8::from(*backpacks));
            }
            Action::Sell {
                item,
                amount,
                subtype,
                equipped,
            } => {
                b.u8(0x7B)
                    .u16(wid(*item))
                    .u8(*subtype)
                    .u8(*amount)
                    .u8(u8::from(!*equipped));
            }
            Action::LookShop { item, subtype } => {
                b.u8(0x79).u16(wid(*item)).u8(*subtype);
            }
            Action::CloseShop => {
                b.u8(0x7C);
            }
            Action::Party(op) => match op {
                PartyOp::Invite(t) => {
                    b.u8(0xA3).u32(creature(t)?);
                }
                PartyOp::Join(t) => {
                    b.u8(0xA4).u32(creature(t)?);
                }
                PartyOp::Revoke(t) => {
                    b.u8(0xA5).u32(creature(t)?);
                }
                PartyOp::Pass(t) => {
                    b.u8(0xA6).u32(creature(t)?);
                }
                PartyOp::Leave => {
                    b.u8(0xA7);
                }
                PartyOp::Share(on) => {
                    b.u8(0xA8);
                    // The 8.60 client sends a `u32` (`CLIENT_860_SEND.md` 0xA8).
                    if v.raw() == 860 {
                        b.u32(u32::from(*on));
                    } else {
                        b.u8(u8::from(*on));
                    }
                }
            },
            Action::Report {
                kind,
                reason,
                target,
                comment,
                translation,
                statement,
            } => {
                b.u8(0xF2)
                    .u8(*kind)
                    .u8(*reason)
                    .str(&match target.strip_prefix('=') {
                        Some(raw) => raw.replace('_', " "),
                        None => player_name(target),
                    })
                    .str(comment);
                match kind {
                    0 => {
                        b.str(translation);
                    }
                    1 => {
                        b.str(translation).u32(*statement);
                    }
                    _ => {}
                }
            }
            Action::Violation {
                target,
                reason,
                action,
                comment,
                statement,
                ip,
            } => {
                b.u8(0xE7)
                    .str(&player_name(target))
                    .u8(*reason)
                    .u8(*action)
                    .str(comment)
                    .u32(*statement)
                    .u8(u8::from(*ip));
            }
            Action::BugReport(text) => {
                b.u8(0xE6).str(text);
            }
            Action::Rotate { item, at } => {
                let pos = offset(at.0, at.1);
                b.u8(0x85)
                    .pos(pos)
                    .u16(wid(*item))
                    .u8(map_stack(pos, *item));
            }
            Action::Outfit {
                look,
                colors,
                addons,
            } => {
                b.u8(0xD3)
                    .u16(*look)
                    .u8(colors[0])
                    .u8(colors[1])
                    .u8(colors[2])
                    .u8(colors[3]);
                // 7.72 has no addons; 8.0 and 8.60 send the byte, no mount.
                if v.raw() != 772 {
                    b.u8(*addons);
                }
            }
            Action::QuestLog => {
                b.u8(0xF0);
            }
            Action::QuestLine(id) => {
                b.u8(0xF1).u16(*id);
            }
            Action::VipAdd(t) => {
                b.u8(0xDC).str(&player_name(t));
            }
            Action::VipRemove(t) => {
                b.u8(0xDD).u32(creature(t)?);
            }
            Action::PlaceItem { .. }
            | Action::ClearTile { .. }
            | Action::Refresh
            | Action::Raid { .. }
            | Action::Lua(_) => bail!("map edit is not a packet"),
            Action::Relog => bail!("relog is not a packet"),
        }
        Ok(b.0)
    }
}
