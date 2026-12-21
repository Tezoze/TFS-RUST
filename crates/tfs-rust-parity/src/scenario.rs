//! Beat-mode scenario format, shared with the decompile oracle (`parity_oracle.cc`).
//!
//! One directive per line, `#` starts a comment. Coordinates are offsets from the arena
//! centre. Beats are numbered from 1; beat 0 is setup (logins and spawns, in file order).
//!
//! ```text
//! name walk_five_steps
//! seed 42                      # glibc srand() seed, applied before setup
//! beats 60                     # beats to run after setup
//! arena 7                      # walkable grass (type 102) square of this radius
//! origin 32177 31869 15        # arena centre on real map coordinates (default 32016 32016 7)
//! hole 2 0                     # no ground on this tile (blocks walking)
//! player p1 0 0                # logs in through the real login path
//! monster m1 rat 3 0           # spawns a monster by race name (`_` for a space)
//! at 1 p1 go e                 # client packet sent before beat 1 advances
//! lag 40 1200                  # beat 40 advances by 1200 ms instead of one beat
//! item 1112 1 0                # lay an object (7.72 type id) on a tile at setup
//! watch 1 0                    # trace this tile's objects ("k":"tile")
//! house 2 -1 4 1 p1 p2         # house id 1 on that rectangle: owner (or `-`), guests
//! pz -1 -1 1 1                 # protection zone on that rectangle
//! refresh -1 -1 1 1            # refresh fields on that rectangle (their setup objects
//!                              # are the original map)
//! content 2472 0 0 3031 10     # an object created in the first 2472 on that field
//! at 40 world refresh          # refresh every sector holding a refresh field
//! at 5 world item 1112 0 1     # place an object before beat 5's packets
//! at 9 world clear 0 1         # remove the tile's top object
//! premium p1                 # premium account (PREMIUM_ACCOUNT right)
//! quest p1 259 4              # a saved quest value (storage key = quest number)
//! group p1 4                  # TFS Rust group id (oracle ignores; Rust only)
//! account p1 5                # TFS Rust account type (oracle ignores; Rust only)
//! right p1 SPECIAL_MOVEUSE    # a 7.72 right (Rust ignores; pair it with `group`);
//!                              # ACCESS = the rights Rust gives an access group
//! group p1 99                  # lab group: access, no flags
//! murder p1 3600              # a saved murder this many seconds before login (max 20)
//! radius m1 2                 # the monster's own roam Radius, as a raid wave sets it
//! world nonpvp                # world type: normal (default), nonpvp or enforced
//! vocation p1 knight          # knight paladin sorcerer druid (skill factors)
//! level p1 20 [40]            # experience level, optional experience past it
//! hp p1 100 185                # current and max hit points
//! mana p1 90 90                # current and max mana
//! learn p1 exura               # mark a spell known, by its words
//! wire                         # also trace each player's plaintext output per beat
//! skill p1 sword 50 [12]       # a saved skill level (fist club sword axe distance
//!                              # shielding magic), optional tries/mana past the level
//! equip p1 right 3264          # an object in an inventory slot at login (head neck bag
//!                              # torso right left legs feet finger ammo), optional count
//! ```
//!
//! Commands after `at <beat> <player>`: `go <dir8>`, `turn <dir4>`, `path <dir8>...`,
//! `pathraw <byte>...` (raw `CGoPath` direction bytes, parsed by the 772 parser),
//! `stop`, `cancel`, `logout`, `attack <label>`, `follow <label>`, `tactics <fight> <chase> <secure>`,
//! `move <type> <dx> <dy> <tx> <ty> [count]` (drag a map object), `movez <type> <dx> <dy> <tx> <ty> <tz>`
//! (drag to another floor), `use <type> <dx> <dy>`, `usewith <type> <slot> <totype> <tx> <ty>`
//! (`<slot>` may be `win<W>.<S>`, slot S of open container window W),
//! `usewith <type> <dx> <dy> <totype> <tx> <ty>` (map source), `say <word>`.
//! `at <beat> world ...` edits the map; world edits run before that beat's packets.
//! `at <beat> world lua <code...>` (simulations) runs a Lua chunk, `$<label>` being that
//! creature's Lua id.
//!
//! Simulation lines (8.0 / 8.60, no decompile oracle; see `README.md` and [`crate::sim`]):
//! `version 772|800|860` picks the server and client version (default 772), and
//! `expect <beat>[..<beat>] [not] <subject> <check>` asserts the world after a beat.
//! More player commands: `use <type> <slot>`, `yell`, `whisper`, `npcsay`, `channelsay`,
//! `private`, `openchannel`, `closechannel`, `channels`, `closenpc`, `buy`, `sell`,
//! `lookshop`, `closeshop`, `party`, `report`, `violation`, `bugreport`, `rotate`,
//! `outfit`, `questlog`, `questline`, `vip`, `closetrade`, `relog`.

use anyhow::{Context, Result, anyhow, bail};

/// Eight compass directions as used by client walk packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    N,
    E,
    S,
    W,
    Ne,
    Se,
    Sw,
    Nw,
}

impl Dir {
    pub fn parse(word: &str) -> Result<Self> {
        Ok(match word {
            "n" => Self::N,
            "e" => Self::E,
            "s" => Self::S,
            "w" => Self::W,
            "ne" => Self::Ne,
            "se" => Self::Se,
            "sw" => Self::Sw,
            "nw" => Self::Nw,
            _ => bail!("unknown direction `{word}`"),
        })
    }

    pub fn is_cardinal(self) -> bool {
        matches!(self, Self::N | Self::E | Self::S | Self::W)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActorKind {
    Player,
    /// `home` is the label of the scenario `home` the monster belongs to, if any.
    Monster {
        race: String,
        home: Option<String>,
    },
    /// `npc <label> <file> dx dy`: the data pack NPC imported from `<file>.npc`.
    Npc {
        file: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub label: String,
    pub kind: ActorKind,
    pub dx: i32,
    pub dy: i32,
    /// `on <label> <dz>`: starts on the arena floor plus `dz`.
    pub dz: i32,
}

/// One `send` token. The oracle builds the same bytes from the same tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendTok {
    /// `u8:N` (decimal or `0x` hex).
    U8(u8),
    /// `u16:N`, little endian.
    U16(u16),
    /// `u32:N`, little endian.
    U32(u32),
    /// `str:TEXT`: a length-prefixed string, `_` read as a space and `\n` as a line break.
    Str(String),
    /// `name:<label>`: that actor's name ("Parity <label>") as a string.
    Name(String),
    /// `id:<label>`: that actor's creature id.
    Id(String),
    /// `pos:dx:dy[:dz]`: an arena field as x, y, z.
    Pos(i32, i32, i32),
    /// `inv:<slot>`: an inventory slot position (0xFFFF, slot, 0); a slot name or number.
    Inv(u16),
    /// `cont:<window>:<slot>`: a container slot position (0xFFFF, 0x40 | window, slot).
    Cont(u8, u8),
    /// `text:N`: the id of the N-th text or list window the server opened (`<tN>` in
    /// the wire trace).
    Text(u32),
}

impl SendTok {
    fn parse(token: &str) -> Result<Self> {
        let (kind, rest) = token
            .split_once(':')
            .ok_or_else(|| anyhow::anyhow!("send token `{token}` needs a kind"))?;
        let num = |v: &str| -> Result<u64> {
            Ok(match v.strip_prefix("0x") {
                Some(h) => u64::from_str_radix(h, 16)?,
                None => v.parse()?,
            })
        };
        let ints = || -> Result<Vec<i32>> {
            rest.split(':')
                .map(|v| v.parse::<i32>().map_err(Into::into))
                .collect()
        };
        Ok(match kind {
            "u8" => Self::U8(u8::try_from(num(rest)?)?),
            "u16" => Self::U16(u16::try_from(num(rest)?)?),
            "u32" => Self::U32(u32::try_from(num(rest)?)?),
            "str" => Self::Str(rest.replace('_', " ").replace("\\n", "\n")),
            "name" => Self::Name(rest.to_string()),
            "id" => Self::Id(rest.to_string()),
            "pos" => match ints()?.as_slice() {
                [x, y] => Self::Pos(*x, *y, 0),
                [x, y, z] => Self::Pos(*x, *y, *z),
                _ => bail!("send token `{token}`: pos:dx:dy[:dz]"),
            },
            "inv" => Self::Inv(match slot_nr(rest) {
                Ok(n) => u16::from(n),
                Err(_) => rest.parse()?,
            }),
            "cont" => match ints()?.as_slice() {
                [w, s] => Self::Cont(u8::try_from(*w)?, u8::try_from(*s)?),
                _ => bail!("send token `{token}`: cont:window:slot"),
            },
            "text" => Self::Text(u32::try_from(num(rest)?)?),
            _ => bail!("unknown send token `{token}`"),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Go(Dir),
    Turn(Dir),
    Path(Vec<Dir>),
    /// `pathraw <byte>...`: a `CGoPath` packet with these raw direction bytes (any 0-255,
    /// zero or more), sent through the 772 packet parser.
    PathRaw(Vec<u8>),
    /// `send <token>...`: any client packet, built from typed tokens (the first is the
    /// opcode) and sent through the 772 packet parser. See [`SendTok`].
    Send(Vec<SendTok>),
    Stop,
    Cancel,
    /// Client logout request (`CQuitGame`).
    Logout,
    /// Simulations: log the player back in from what was saved at their last `logout`
    /// (`build_player_save_data`, conditions included), as a later login loads it.
    Relog,
    Attack(String),
    Follow(String),
    Tactics {
        fight: u8,
        chase: u8,
        secure: u8,
    },
    Move {
        item: u16,
        from: (i32, i32),
        to: (i32, i32),
        /// Destination floor offset (`movez`); 0 for `move`.
        to_dz: i32,
        count: u8,
        /// The client's stack position, when the scenario gives one (a stale view);
        /// otherwise the object's stack position when the packet is sent.
        stack: Option<u8>,
    },
    /// `moveinto <type> dx dy <window>`: drag a map object into slot 0 of open
    /// container window `window` (dest 0xFFFF, 0x40 + window, 0).
    MoveInto {
        item: u16,
        from: (i32, i32),
        window: u8,
    },
    /// `take <type> dx dy <slot> [count]`: drag a map object (`count` of a stack,
    /// default 1) into an inventory slot.
    Take {
        item: u16,
        from: (i32, i32),
        slot: u8,
        count: u8,
    },
    /// `drop <type> <slot> dx dy`: drag a carried object (a body slot or
    /// `win<W>.<S>`) onto the map.
    Drop {
        item: u16,
        slot: CarriedRef,
        to: (i32, i32),
    },
    /// `shift <type> <slot> <slot>`: drag an inventory object into another slot.
    Shift {
        item: u16,
        from: u8,
        to: u8,
    },
    Use {
        item: u16,
        at: (i32, i32),
    },
    /// `look <type> dx dy <stack>`: look at a tile (`CLookAtPoint`). Type 99 with the
    /// creature's stack position looks at a creature.
    Look {
        item: u16,
        at: (i32, i32),
        stack: u8,
    },
    /// `trade <type> dx dy <label>`: offer a map object to another player (`CTradeObject`,
    /// receiving.cc:290; the oracle sends RNum 1 like `CMoveObject`).
    Trade {
        item: u16,
        at: (i32, i32),
        partner: String,
    },
    /// `accepttrade`: accept the open trade (`CAcceptTrade`, receiving.cc:360).
    AcceptTrade,
    /// `usewith <type> <slot> <totype> dx dy`: use a carried object on a map object
    /// (`CUseTwoObjects`); `totype` 99 is a creature. `slot` is a body slot name or
    /// `win<W>.<S>`, slot S of open container window W.
    UseWith {
        item: u16,
        slot: CarriedRef,
        target: u16,
        at: (i32, i32),
    },
    /// `usewith <type> dx dy <totype> tx ty`: use a map object on a map object
    /// (`CUseTwoObjects` with a map source).
    UseWithMap {
        item: u16,
        from: (i32, i32),
        target: u16,
        at: (i32, i32),
    },
    /// `useon <type> <slot> <label>`: use a carried object (as for `usewith`) on a
    /// creature from the battle list (`CUseOnCreature`).
    UseOn {
        item: u16,
        slot: CarriedRef,
        target: String,
    },
    /// `say <word>`: talk in the default channel.
    Say(String),
    /// `use <type> <slot>`: use a carried object (a body slot or `win<W>.<S>`).
    UseCarried {
        item: u16,
        slot: CarriedRef,
    },
    /// `yell`, `whisper`, `npcsay` (the 8.2 NPC channel) and `channelsay <id>` /
    /// `private <label>` talk.
    Talk {
        kind: TalkKind,
        text: String,
    },
    /// `openchannel <id>`, `closechannel <id>`.
    OpenChannel(u16),
    CloseChannel(u16),
    /// `channels`: ask for the channel list.
    RequestChannels,
    /// `closenpc`: close the NPC channel (8.2).
    CloseNpcChannel,
    /// `buy <type> <amount> [subtype] [ignorecap] [backpacks]`: buy from the open NPC shop.
    Buy {
        item: u16,
        amount: u8,
        subtype: u8,
        ignore_cap: bool,
        backpacks: bool,
    },
    /// `sell <type> <amount> [subtype] [equipped]`: sell to the open NPC shop.
    Sell {
        item: u16,
        amount: u8,
        subtype: u8,
        equipped: bool,
    },
    /// `lookshop <type> [subtype]`.
    LookShop {
        item: u16,
        subtype: u8,
    },
    /// `closeshop`.
    CloseShop,
    /// `party invite|join|revoke|pass <label>`, `party leave`, `party share on|off`.
    Party(PartyOp),
    /// `report name|statement|<n> <reason> <label> [comment [translation [statement]]]`:
    /// the 8.60 player rule-violation report (`0xF2`).
    Report {
        kind: u8,
        reason: u8,
        target: String,
        comment: String,
        translation: String,
        statement: u32,
    },
    /// `violation <label> <reason> <action> [comment [statement [ip]]]`: the gamemaster
    /// banishment form (`0xE7`, Ctrl+Y).
    Violation {
        target: String,
        reason: u8,
        action: u8,
        comment: String,
        statement: u32,
        ip: bool,
    },
    /// `bugreport <text...>`.
    BugReport(String),
    /// `rotate <type> dx dy`.
    Rotate {
        item: u16,
        at: (i32, i32),
    },
    /// `outfit <looktype> <head> <body> <legs> <feet> [addons]`.
    Outfit {
        look: u16,
        colors: [u8; 4],
        addons: u8,
    },
    /// `questlog`, `questline <id>`.
    QuestLog,
    QuestLine(u16),
    /// `vip add <label>`, `vip remove <label>`.
    VipAdd(String),
    VipRemove(String),
    /// `closetrade`.
    CloseTrade,
    /// `world item <type> dx dy [value]`: place an object; `value` is the amount of a
    /// cumulative object (default 0, as the oracle's `Create(.., 0)`).
    PlaceItem {
        item: u16,
        at: (i32, i32),
        value: u16,
    },
    /// `world clear`: remove a tile's top object.
    ClearTile {
        at: (i32, i32),
    },
    /// `world lua <code...>`: run a Lua chunk in the scripts' runtime (simulations only);
    /// `$<label>` is that creature's Lua id, e.g. `Player($p1):sendTutorial(3)`.
    Lua(String),
    /// `world refresh`: `RefreshSector` (`operate.c`) for every sector holding a
    /// `refresh` field, as `RefreshCylinders` reaches it.
    Refresh,
    /// `world raid <race> dx dy <spread> <min> <max> <lifetime> <radius> [message]`: an
    /// attack wave due this round (`TAttackWave` in `AttackWaveQueue`), run by the next
    /// `ProcessMonsterRaids`. `_` in the message is a space.
    Raid {
        race: String,
        at: (i32, i32),
        spread: u16,
        count: (u16, u16),
        lifetime: u32,
        radius: i32,
        message: Option<String>,
    },
}

/// How a `Talk` line is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TalkKind {
    Whisper,
    Yell,
    /// The 8.2 NPC channel (`TALK_TO_NPC`).
    Npc,
    Channel(u16),
    /// A private message to that player label.
    Private(String),
}

/// A `party` command; the label is the other player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartyOp {
    Invite(String),
    Join(String),
    Revoke(String),
    Pass(String),
    Leave,
    Share(bool),
}

/// Label of the pseudo-actor that runs map edits.
pub const WORLD: &str = "world";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub beat: u32,
    pub label: String,
    pub action: Action,
}

/// One `guild` line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuildLine {
    pub label: String,
    pub guild: String,
    pub rank: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scenario {
    pub name: String,
    pub seed: u32,
    /// `clock HH:MM`: the real time at round 0, in minutes past midnight (the minute
    /// arm's `GetRealTime`). Default 12:00.
    pub clock_minutes: u32,
    /// `world normal|nonpvp|enforced`: the 7.72 world type (`config.cc` `WorldType`).
    pub world: Option<tfs_rust_common::WorldType>,
    pub beats: u32,
    pub radius: i32,
    /// `origin <x> <y> <z>`: the arena centre on real map coordinates, so the position-bound
    /// `moveuse.dat` rules (oracle) and their Lua ports (Rust) apply there.
    pub origin: Option<(u16, u16, u8)>,
    pub holes: Vec<(i32, i32)>,
    /// `floor <dz>`: another grass arena of the same radius on the arena floor plus `dz`.
    pub floors: Vec<i32>,
    /// `hole dx dy dz`: no ground on that tile of a `floor`.
    pub holes_z: Vec<(i32, i32, i32)>,
    /// `pad X Y Z R`: a grass square of radius `R` at the absolute field `X,Y,Z`, for a
    /// destination outside the arena.
    pub pads: Vec<(u16, u16, u8, i32)>,
    /// `itemz <type> dx dy dz [value]`: like `item`, on another floor.
    pub items_z: Vec<(u16, i32, i32, i32, u16)>,
    pub actors: Vec<Actor>,
    pub commands: Vec<Command>,
    pub lags: Vec<(u32, u64)>,
    /// `item <type> dx dy [value]`: objects laid at setup.
    pub items: Vec<(u16, i32, i32, u16)>,
    /// `watch dx dy`: tiles whose object list is traced.
    pub watches: Vec<(i32, i32)>,
    /// `house dx0 dy0 dx1 dy1 <owner|-> [guest...]`: one house (id 1) on that rectangle.
    pub house: Option<HouseSpec>,
    /// `pz dx0 dy0 dx1 dy1`: protection-zone rectangles.
    pub pz: Vec<(i32, i32, i32, i32)>,
    /// `refresh dx0 dy0 dx1 dy1`: refresh fields on that rectangle.
    pub refresh: Vec<(i32, i32, i32, i32)>,
    /// `content <type> dx dy <inner> [value]`: an object created in the first `type`
    /// object on the field, at setup.
    pub contents: Vec<(u16, i32, i32, u16, u16)>,
    /// `home <label> <regen_seconds> <max>`: a monster home centred on its first monster.
    pub homes: Vec<Home>,
    /// `premium <player>`: the account is premium (7.72 `PREMIUM_ACCOUNT` right).
    pub premium: Vec<String>,
    /// `sex <player> female|male`: the character's sex (default male). Rust only.
    pub sexes: Vec<(String, i32)>,
    /// `town <id> <name> <dx> <dy>`: a town (`_` for a space) whose temple is that square.
    pub towns: Vec<(u32, String, i32, i32)>,
    /// `balance <player> <gold>`: the saved bank balance (`players.balance`). Rust only.
    pub balances: Vec<(String, u64)>,
    /// `quest <player> <nr> <value>`: saved quest values (7.72 `QuestValues`, storage keys).
    pub quests: Vec<(String, u32, i32)>,
    /// `group <player> <id>`: the TFS Rust group (`data/defs/groups.lua`). The oracle
    /// ignores it; give the 7.72 rights with `right`.
    pub groups: Vec<(String, i32)>,
    /// `account <player> <type>`: the TFS Rust account type (1 normal .. 5 god). Rust only.
    pub accounts: Vec<(String, u8)>,
    /// `guild <label> <guild> [rank] [title]`: the player's guild membership (`_` is a
    /// space, `-` an empty field).
    pub guilds: Vec<GuildLine>,
    /// `teledest DX DY X Y Z`: the teleport on arena field DX,DY gets map destination
    /// X,Y,Z (an OTBM teleport attribute). Rust only; 7.72 has the rule instead.
    pub tele_dests: Vec<(i32, i32, u16, u16, u8)>,
    /// `depotid DX DY N`: the locker on arena field DX,DY gets map depot id N (an OTBM
    /// attribute). Rust only; 7.72 names the depot number in its rule.
    pub depot_ids: Vec<(i32, i32, u16)>,
    /// `attr DX DY TYPE NAME VALUE`: the object of TYPE on arena field DX,DY gets the 7.72
    /// attribute NAME (`keynumber`, `keyholenumber`, `doorlevel`), as a map editor sets it.
    pub item_attrs: Vec<(i32, i32, u16, String, i64)>,
    /// `text DX DY TYPE TEXT`: the object of TYPE on arena field DX,DY carries TEXT
    /// (`_` is a space, `|` a line break), as a name door's list.
    pub item_texts: Vec<(i32, i32, u16, String)>,
    /// `murder <player> <seconds_ago>`: saved murder timestamps (`MurderTimestamps`).
    pub murders: Vec<(String, i64)>,
    /// `radius <monster> <r>`: the monster's own `TCreature::Radius`, measured from the
    /// tile it was created on.
    pub radii: Vec<(String, i32)>,
    /// `vocation <player> <name>`: Rust vocation id (1 sorcerer, 2 druid, 3 paladin, 4 knight).
    pub vocations: Vec<(String, i32)>,
    /// `level <player> <n> [progress]`.
    pub levels: Vec<(String, u32, u64)>,
    /// `hp <player> <cur> <max>`.
    pub hps: Vec<(String, i32, i32)>,
    /// `mana <player> <cur> <max>`.
    pub manas: Vec<(String, i32, i32)>,
    /// `stamina <player> <minutes>`: the stamina the player logs in with (default 2520).
    pub staminas: Vec<(String, u16)>,
    /// `stow <player> <type> [count]`: objects inside the container in the bag slot at
    /// login, in container order (the first line is slot 0).
    pub stows: Vec<(String, u16, u16)>,
    /// `bless <player> <mask>`: the blessings bit mask the player logs in with.
    pub blessings: Vec<(String, i8)>,
    /// `offline <player> <seconds>`: the player logged out that long ago (a relog after
    /// that much time offline: the login applies the offline stamina regeneration).
    pub offlines: Vec<(String, u64)>,
    /// `wire`: trace each player's plaintext output per beat (`"k":"wire"`).
    pub wire: bool,
    /// `minfo`: trace each monster's body objects, bag, level and fist experience and
    /// learning points when they change (`"k":"mi"`).
    pub minfo: bool,
    /// `learn <player> <words...>`: spells the player knows, by their words.
    pub learns: Vec<(String, String)>,
    /// `skill <player> <name> <value>`: skill levels the player logs in with.
    pub skills: Vec<SkillSet>,
    /// `equip <player> <slot> <type> [count]`: objects in inventory slots at login.
    pub gear: Vec<Gear>,
    /// `version 772|800|860`: server data, mechanics and client protocol (default 772).
    pub version: tfs_rust_common::ProtocolVersion,
    /// `expect ...` lines, checked by [`crate::runner::run_sim`].
    pub expects: Vec<crate::sim::Expect>,
}

/// Skills a parity player can be given, named as in the scenario file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillName {
    Fist,
    Club,
    Sword,
    Axe,
    Distance,
    Shielding,
    Fishing,
    Magic,
}

/// One lab house: tiles `rect` = (dx0, dy0, dx1, dy1), owner and guests by label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HouseSpec {
    pub rect: (i32, i32, i32, i32),
    pub owner: Option<String>,
    pub guests: Vec<String>,
}

impl HouseSpec {
    pub fn contains(&self, dx: i32, dy: i32) -> bool {
        (self.rect.0..=self.rect.2).contains(&dx) && (self.rect.1..=self.rect.3).contains(&dy)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillSet {
    pub label: String,
    pub skill: SkillName,
    pub value: u16,
    /// Skill tries (mana spent for magic) already gained past `value`.
    pub progress: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gear {
    pub label: String,
    /// 772 inventory slot, 1 (head) to 10 (ammo).
    pub slot: u8,
    pub item: u16,
    pub count: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home {
    pub label: String,
    pub regen_seconds: u32,
    pub max: u32,
}

impl Scenario {
    /// The player labels in login order.
    pub fn player_labels(&self) -> Vec<String> {
        self.actors
            .iter()
            .filter(|a| matches!(a.kind, ActorKind::Player))
            .map(|a| a.label.clone())
            .collect()
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut s = Self {
            name: String::new(),
            seed: 42,
            clock_minutes: 12 * 60,
            beats: 0,
            radius: 7,
            origin: None,
            holes: Vec::new(),
            floors: Vec::new(),
            holes_z: Vec::new(),
            pads: Vec::new(),
            items_z: Vec::new(),
            actors: Vec::new(),
            commands: Vec::new(),
            lags: Vec::new(),
            items: Vec::new(),
            watches: Vec::new(),
            house: None,
            pz: Vec::new(),
            refresh: Vec::new(),
            contents: Vec::new(),
            homes: Vec::new(),
            premium: Vec::new(),
            balances: Vec::new(),
            towns: Vec::new(),
            sexes: Vec::new(),
            quests: Vec::new(),
            groups: Vec::new(),
            accounts: Vec::new(),
            guilds: Vec::new(),
            tele_dests: Vec::new(),
            depot_ids: Vec::new(),
            item_attrs: Vec::new(),
            item_texts: Vec::new(),
            murders: Vec::new(),
            radii: Vec::new(),
            world: None,
            vocations: Vec::new(),
            levels: Vec::new(),
            hps: Vec::new(),
            manas: Vec::new(),
            staminas: Vec::new(),
            stows: Vec::new(),
            blessings: Vec::new(),
            offlines: Vec::new(),
            learns: Vec::new(),
            wire: false,
            minfo: false,
            skills: Vec::new(),
            gear: Vec::new(),
            version: tfs_rust_common::ProtocolVersion::V772,
            expects: Vec::new(),
        };
        for (nr, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("");
            let w: Vec<&str> = line.split_whitespace().collect();
            if w.is_empty() {
                continue;
            }
            if w[0] == "expect" {
                let e = crate::sim::Expect::parse(nr + 1, line.trim(), &w[1..])
                    .with_context(|| format!("line {}: `{}`", nr + 1, raw.trim()))?;
                s.expects.push(e);
                continue;
            }
            s.parse_line(&w)
                .with_context(|| format!("line {}: `{}`", nr + 1, raw.trim()))?;
        }
        if s.name.is_empty() {
            bail!("scenario has no `name`");
        }
        let setup_labels = s
            .skills
            .iter()
            .map(|k| &k.label)
            .chain(s.gear.iter().map(|g| &g.label))
            .chain(s.vocations.iter().map(|v| &v.0))
            .chain(s.levels.iter().map(|v| &v.0))
            .chain(s.hps.iter().chain(&s.manas).map(|v| &v.0))
            .chain(s.staminas.iter().map(|v| &v.0))
            .chain(s.stows.iter().map(|v| &v.0))
            .chain(s.blessings.iter().map(|v| &v.0))
            .chain(s.offlines.iter().map(|v| &v.0))
            .chain(s.learns.iter().map(|v| &v.0));
        for label in setup_labels {
            if !matches!(
                s.actor(label),
                Some(Actor {
                    kind: ActorKind::Player,
                    ..
                })
            ) {
                bail!("player setup line names `{label}`, not a player");
            }
        }
        for (label, ..) in &s.stows {
            if !s.gear.iter().any(|g| g.label == *label && g.slot == 3) {
                bail!("`stow` for `{label}` needs an `equip {label} bag <container>` line");
            }
        }
        for c in &s.commands {
            let world_edit = matches!(
                c.action,
                Action::PlaceItem { .. }
                    | Action::ClearTile { .. }
                    | Action::Refresh
                    | Action::Raid { .. }
                    | Action::Lua(_)
            );
            if world_edit != (c.label == WORLD) {
                bail!(
                    "beat {}: map edits go on `world`, packets on a player",
                    c.beat
                );
            }
            match s.actor(&c.label) {
                _ if world_edit => {}
                Some(Actor {
                    kind: ActorKind::Player,
                    ..
                }) => {}
                _ => bail!(
                    "command at beat {} names `{}`, not a player",
                    c.beat,
                    c.label
                ),
            }
            if c.beat == 0 || c.beat > s.beats {
                bail!("command beat {} is outside 1..={}", c.beat, s.beats);
            }
            if let Action::Attack(t) | Action::Follow(t) | Action::UseOn { target: t, .. } =
                &c.action
                && s.actor(t).is_none()
            {
                bail!("unknown target `{t}`");
            }
            if let Some(t) = c.action.player_target()
                && !matches!(
                    s.actor(t),
                    Some(Actor {
                        kind: ActorKind::Player,
                        ..
                    })
                )
            {
                bail!("beat {}: `{t}` is not a player", c.beat);
            }
        }
        for e in &s.expects {
            if e.to > s.beats {
                bail!(
                    "line {}: expect beat {} is past `beats {}`",
                    e.line,
                    e.to,
                    s.beats
                );
            }
            if let Some(label) = e.actor_label()
                && s.actor(label).is_none()
            {
                bail!("line {}: expect names unknown actor `{label}`", e.line);
            }
        }
        Ok(s)
    }

    pub fn actor(&self, label: &str) -> Option<&Actor> {
        self.actors.iter().find(|a| a.label == label)
    }

    /// Advance for `beat`: a `lag` override or one normal beat.
    pub fn delay_for(&self, beat: u32, beat_ms: u64) -> u64 {
        self.lags
            .iter()
            .rev()
            .find(|(b, _)| *b == beat)
            .map_or(beat_ms, |(_, ms)| *ms)
    }

    fn parse_line(&mut self, w: &[&str]) -> Result<()> {
        let int = |i: usize| -> Result<i32> { Ok(w[i].parse::<i32>()?) };
        match (w[0], w.len()) {
            ("name", 2) => self.name = w[1].to_string(),
            ("seed", 2) => self.seed = w[1].parse()?,
            ("clock", 2) => {
                let (h, m) = w[1]
                    .split_once(':')
                    .ok_or_else(|| anyhow!("clock wants HH:MM"))?;
                let (h, m): (u32, u32) = (h.parse()?, m.parse()?);
                if h > 23 || m > 59 {
                    bail!("clock out of range: {}", w[1]);
                }
                self.clock_minutes = h * 60 + m;
            }
            ("world", 2) => {
                self.world = Some(match w[1] {
                    "normal" => tfs_rust_common::WorldType::Pvp,
                    "nonpvp" => tfs_rust_common::WorldType::NoPvp,
                    "enforced" => tfs_rust_common::WorldType::PvpEnforced,
                    // The 8.53 names (`worldType` in config.lua takes them too).
                    "optional" => tfs_rust_common::WorldType::NoPvp,
                    "open" => tfs_rust_common::WorldType::Pvp,
                    "hardcore" => tfs_rust_common::WorldType::PvpEnforced,
                    other => bail!("bad world type {other}"),
                });
            }
            ("beats", 2) => self.beats = w[1].parse()?,
            ("arena", 2) => self.radius = int(1)?,
            ("origin", 4) => self.origin = Some((w[1].parse()?, w[2].parse()?, w[3].parse()?)),
            ("hole", 3) => self.holes.push((int(1)?, int(2)?)),
            ("hole", 4) => self.holes_z.push((int(1)?, int(2)?, int(3)?)),
            ("floor", 2) => self.floors.push(int(1)?),
            ("teledest", 6) => self.tele_dests.push((
                int(1)?,
                int(2)?,
                w[3].parse()?,
                w[4].parse()?,
                w[5].parse()?,
            )),
            ("depotid", 4) => self.depot_ids.push((int(1)?, int(2)?, w[3].parse()?)),
            ("attr", 6) => {
                let name = w[4].to_string();
                if !matches!(name.as_str(), "keynumber" | "keyholenumber" | "doorlevel") {
                    bail!("attr: unknown attribute `{name}`");
                }
                self.item_attrs
                    .push((int(1)?, int(2)?, w[3].parse()?, name, w[5].parse()?));
            }
            ("text", 5) => self.item_texts.push((
                int(1)?,
                int(2)?,
                w[3].parse()?,
                w[4].replace('_', " ").replace('|', "\n"),
            )),
            ("pad", 5) => self
                .pads
                .push((w[1].parse()?, w[2].parse()?, w[3].parse()?, int(4)?)),
            ("itemz", 5 | 6) => self.items_z.push((
                w[1].parse()?,
                int(2)?,
                int(3)?,
                int(4)?,
                w.get(5).map_or(Ok(0), |v| v.parse())?,
            )),
            ("on", 3) => {
                let dz = int(2)?;
                let Some(a) = self.actors.iter_mut().find(|a| a.label == w[1]) else {
                    bail!("`on` names unknown actor `{}`", w[1]);
                };
                a.dz = dz;
            }
            ("player", 4) => self.actors.push(Actor {
                label: w[1].to_string(),
                kind: ActorKind::Player,
                dx: int(2)?,
                dy: int(3)?,
                dz: 0,
            }),
            ("monster", 5 | 6) => self.actors.push(Actor {
                label: w[1].to_string(),
                kind: ActorKind::Monster {
                    race: w[2].to_string(),
                    home: w.get(5).map(std::string::ToString::to_string),
                },
                dx: int(3)?,
                dy: int(4)?,
                dz: 0,
            }),
            ("npc", 5) => self.actors.push(Actor {
                label: w[1].to_string(),
                kind: ActorKind::Npc {
                    file: w[2].to_string(),
                },
                dx: int(3)?,
                dy: int(4)?,
                dz: 0,
            }),
            ("home", 4) => self.homes.push(Home {
                label: w[1].to_string(),
                regen_seconds: w[2].parse()?,
                max: w[3].parse()?,
            }),
            ("lag", 3) => self.lags.push((w[1].parse()?, w[2].parse()?)),
            ("item", 4 | 5) => self.items.push((
                w[1].parse()?,
                int(2)?,
                int(3)?,
                w.get(4).map_or(Ok(0), |v| v.parse())?,
            )),
            ("watch", 3) => self.watches.push((int(1)?, int(2)?)),
            ("pz", 5) => self.pz.push((int(1)?, int(2)?, int(3)?, int(4)?)),
            ("refresh", 5) => self.refresh.push((int(1)?, int(2)?, int(3)?, int(4)?)),
            ("content", 5 | 6) => self.contents.push((
                w[1].parse()?,
                int(2)?,
                int(3)?,
                w[4].parse()?,
                w.get(5).map_or(Ok(0), |v| v.parse())?,
            )),
            ("house", n) if n >= 6 => {
                self.house = Some(HouseSpec {
                    rect: (int(1)?, int(2)?, int(3)?, int(4)?),
                    owner: (w[5] != "-").then(|| w[5].to_string()),
                    guests: w[6..]
                        .iter()
                        .map(std::string::ToString::to_string)
                        .collect(),
                });
            }
            ("premium", 2) => self.premium.push(w[1].to_string()),
            ("balance", 3) => self.balances.push((w[1].to_string(), w[2].parse()?)),
            ("sex", 3) => self.sexes.push((
                w[1].to_string(),
                match w[2] {
                    "female" => 0,
                    "male" => 1,
                    other => bail!("sex must be female or male, not `{other}`"),
                },
            )),
            ("town", 5) => {
                self.towns
                    .push((w[1].parse()?, w[2].replace('_', " "), int(3)?, int(4)?));
            }
            ("group", 3) => self.groups.push((w[1].to_string(), w[2].parse()?)),
            ("account", 3) => self.accounts.push((w[1].to_string(), w[2].parse()?)),
            ("guild", 3..=5) => {
                let field = |i: usize| {
                    w.get(i)
                        .filter(|f| **f != "-")
                        .map_or_default(|f| f.replace('_', " "))
                };
                self.guilds.push(GuildLine {
                    label: w[1].to_string(),
                    guild: field(2),
                    rank: field(3),
                    title: field(4),
                });
            }
            // A 7.72 right (`enums.hh` RIGHT) for the oracle; Rust takes `group`.
            ("right", 3) => {}
            ("quest", 4) => self
                .quests
                .push((w[1].to_string(), w[2].parse()?, w[3].parse()?)),
            ("murder", 3) => self.murders.push((w[1].to_string(), w[2].parse()?)),
            ("radius", 3) => self.radii.push((w[1].to_string(), int(2)?)),
            ("vocation", 3) => self.vocations.push((
                w[1].to_string(),
                match w[2] {
                    "sorcerer" => 1,
                    "druid" => 2,
                    "paladin" => 3,
                    "knight" => 4,
                    "master_sorcerer" => 5,
                    "elder_druid" => 6,
                    "royal_paladin" => 7,
                    "elite_knight" => 8,
                    other => bail!("unknown vocation `{other}`"),
                },
            )),
            ("wire", 1) => self.wire = true,
            ("version", 2) => {
                self.version = match w[1] {
                    "772" => tfs_rust_common::ProtocolVersion::V772,
                    "800" => tfs_rust_common::ProtocolVersion::V800,
                    "860" => tfs_rust_common::ProtocolVersion::V860,
                    other => bail!("version must be 772, 800 or 860, not `{other}`"),
                };
            }
            ("minfo", 1) => self.minfo = true,
            ("level", 3 | 4) => self.levels.push((
                w[1].to_string(),
                w[2].parse()?,
                w.get(3).map_or(Ok(0), |p| p.parse())?,
            )),
            ("hp", 4) => self.hps.push((w[1].to_string(), int(2)?, int(3)?)),
            ("mana", 4) => self.manas.push((w[1].to_string(), int(2)?, int(3)?)),
            ("stamina", 3) => self.staminas.push((w[1].to_string(), w[2].parse()?)),
            ("stow", 3 | 4) => self.stows.push((
                w[1].to_string(),
                w[2].parse()?,
                w.get(3).map_or(Ok(1), |n| n.parse())?,
            )),
            ("bless", 3) => self.blessings.push((w[1].to_string(), w[2].parse()?)),
            ("offline", 3) => self.offlines.push((w[1].to_string(), w[2].parse()?)),
            ("learn", n) if n >= 3 => self.learns.push((w[1].to_string(), w[2..].join(" "))),
            ("skill", 4 | 5) => self.skills.push(SkillSet {
                label: w[1].to_string(),
                skill: match w[2] {
                    "fist" => SkillName::Fist,
                    "club" => SkillName::Club,
                    "sword" => SkillName::Sword,
                    "axe" => SkillName::Axe,
                    "distance" => SkillName::Distance,
                    "shielding" => SkillName::Shielding,
                    "fishing" => SkillName::Fishing,
                    "magic" => SkillName::Magic,
                    other => bail!("unknown skill `{other}`"),
                },
                value: w[3].parse()?,
                progress: w.get(4).map_or(Ok(0), |p| p.parse())?,
            }),
            ("equip", 4 | 5) => self.gear.push(Gear {
                label: w[1].to_string(),
                slot: slot_nr(w[2])?,
                item: w[3].parse()?,
                count: w.get(4).map_or(Ok(0), |c| c.parse())?,
            }),
            ("at", n) if n >= 4 => self.commands.push(Command {
                beat: w[1].parse()?,
                label: w[2].to_string(),
                action: parse_action(&w[3..])?,
            }),
            _ => bail!("cannot parse directive"),
        }
        Ok(())
    }
}

/// A one-word text argument: `_` is a space, `-` (or nothing) is empty.
fn text_field(word: Option<&&str>) -> String {
    match word {
        None | Some(&"-") => String::new(),
        Some(t) => t.replace('_', " "),
    }
}

fn parse_action(w: &[&str]) -> Result<Action> {
    Ok(match (w[0], w.len()) {
        ("go", 2) => Action::Go(Dir::parse(w[1])?),
        ("turn", 2) => {
            let d = Dir::parse(w[1])?;
            if !d.is_cardinal() {
                bail!("turn needs n/e/s/w");
            }
            Action::Turn(d)
        }
        ("path", n) if n >= 2 => Action::Path(
            w[1..]
                .iter()
                .map(|d| Dir::parse(d))
                .collect::<Result<_>>()?,
        ),
        ("send", n) if n >= 2 => Action::Send(
            w[1..]
                .iter()
                .map(|t| SendTok::parse(t))
                .collect::<Result<_>>()?,
        ),
        ("pathraw", _) => Action::PathRaw(
            w[1..]
                .iter()
                .map(|b| b.parse::<u8>())
                .collect::<Result<_, _>>()?,
        ),
        ("stop", 1) => Action::Stop,
        ("cancel", 1) => Action::Cancel,
        ("logout", 1) => Action::Logout,
        ("relog", 1) => Action::Relog,
        ("attack", 2) => Action::Attack(w[1].to_string()),
        ("follow", 2) => Action::Follow(w[1].to_string()),
        ("tactics", 4) => Action::Tactics {
            fight: w[1].parse()?,
            chase: w[2].parse()?,
            secure: w[3].parse()?,
        },
        ("move", 6..=8) => {
            let n = |i: usize| -> Result<i32> { Ok(w[i].parse::<i32>()?) };
            Action::Move {
                item: w[1].parse()?,
                from: (n(2)?, n(3)?),
                to: (n(4)?, n(5)?),
                to_dz: 0,
                count: if w.len() >= 7 { w[6].parse()? } else { 1 },
                stack: if w.len() == 8 {
                    Some(w[7].parse()?)
                } else {
                    None
                },
            }
        }
        ("movez", 7) => {
            let n = |i: usize| -> Result<i32> { Ok(w[i].parse::<i32>()?) };
            Action::Move {
                item: w[1].parse()?,
                from: (n(2)?, n(3)?),
                to: (n(4)?, n(5)?),
                to_dz: n(6)?,
                count: 1,
                stack: None,
            }
        }
        ("take", 5 | 6) => Action::Take {
            item: w[1].parse()?,
            from: (w[2].parse()?, w[3].parse()?),
            slot: slot_nr(w[4])?,
            count: w.get(5).map_or(Ok(1), |n| n.parse())?,
        },
        ("drop", 5) => Action::Drop {
            item: w[1].parse()?,
            slot: carried_ref(w[2])?,
            to: (w[3].parse()?, w[4].parse()?),
        },
        ("shift", 4) => Action::Shift {
            item: w[1].parse()?,
            from: slot_nr(w[2])?,
            to: slot_nr(w[3])?,
        },
        ("moveinto", 5) => Action::MoveInto {
            item: w[1].parse()?,
            from: (w[2].parse()?, w[3].parse()?),
            window: w[4].parse()?,
        },
        ("use", 4) => Action::Use {
            item: w[1].parse()?,
            at: (w[2].parse()?, w[3].parse()?),
        },
        ("look", 5) => Action::Look {
            item: w[1].parse()?,
            at: (w[2].parse()?, w[3].parse()?),
            stack: w[4].parse()?,
        },
        ("usewith", 6) => Action::UseWith {
            item: w[1].parse()?,
            slot: carried_ref(w[2])?,
            target: w[3].parse()?,
            at: (w[4].parse()?, w[5].parse()?),
        },
        ("usewith", 7) => Action::UseWithMap {
            item: w[1].parse()?,
            from: (w[2].parse()?, w[3].parse()?),
            target: w[4].parse()?,
            at: (w[5].parse()?, w[6].parse()?),
        },
        ("useon", 4) => Action::UseOn {
            item: w[1].parse()?,
            slot: carried_ref(w[2])?,
            target: w[3].to_string(),
        },
        ("trade", 5) => Action::Trade {
            item: w[1].parse()?,
            at: (w[2].parse()?, w[3].parse()?),
            partner: w[4].to_string(),
        },
        ("accepttrade", 1) => Action::AcceptTrade,
        ("say", n) if n >= 2 => Action::Say(w[1..].join(" ")),
        ("use", 3) => Action::UseCarried {
            item: w[1].parse()?,
            slot: carried_ref(w[2])?,
        },
        ("whisper", n) if n >= 2 => Action::Talk {
            kind: TalkKind::Whisper,
            text: w[1..].join(" "),
        },
        ("yell", n) if n >= 2 => Action::Talk {
            kind: TalkKind::Yell,
            text: w[1..].join(" "),
        },
        ("npcsay", n) if n >= 2 => Action::Talk {
            kind: TalkKind::Npc,
            text: w[1..].join(" "),
        },
        ("channelsay", n) if n >= 3 => Action::Talk {
            kind: TalkKind::Channel(w[1].parse()?),
            text: w[2..].join(" "),
        },
        ("private", n) if n >= 3 => Action::Talk {
            kind: TalkKind::Private(w[1].to_string()),
            text: w[2..].join(" "),
        },
        ("openchannel", 2) => Action::OpenChannel(w[1].parse()?),
        ("closechannel", 2) => Action::CloseChannel(w[1].parse()?),
        ("channels", 1) => Action::RequestChannels,
        ("closenpc", 1) => Action::CloseNpcChannel,
        ("buy", 3..=6) => Action::Buy {
            item: w[1].parse()?,
            amount: w[2].parse()?,
            subtype: w.get(3).map_or(Ok(0), |v| v.parse())?,
            ignore_cap: w[3..].contains(&"ignorecap"),
            backpacks: w[3..].contains(&"backpacks"),
        },
        ("sell", 3..=5) => Action::Sell {
            item: w[1].parse()?,
            amount: w[2].parse()?,
            subtype: w
                .get(3)
                .filter(|v| **v != "equipped")
                .map_or(Ok(0), |v| v.parse())?,
            equipped: w[3..].contains(&"equipped"),
        },
        ("lookshop", 2 | 3) => Action::LookShop {
            item: w[1].parse()?,
            subtype: w.get(2).map_or(Ok(0), |v| v.parse())?,
        },
        ("closeshop", 1) => Action::CloseShop,
        ("party", 2 | 3) => Action::Party(match (w[1], w.get(2)) {
            ("invite", Some(l)) => PartyOp::Invite((*l).to_string()),
            ("join", Some(l)) => PartyOp::Join((*l).to_string()),
            ("revoke", Some(l)) => PartyOp::Revoke((*l).to_string()),
            ("pass", Some(l)) => PartyOp::Pass((*l).to_string()),
            ("leave", None) => PartyOp::Leave,
            ("share", Some(&"on")) => PartyOp::Share(true),
            ("share", Some(&"off")) => PartyOp::Share(false),
            _ => bail!("party invite|join|revoke|pass <label>, party leave, party share on|off"),
        }),
        ("report", 4..=7) => Action::Report {
            kind: match w[1] {
                "name" => 0,
                "statement" => 1,
                other => other.parse()?,
            },
            reason: w[2].parse()?,
            target: w[3].to_string(),
            comment: text_field(w.get(4)),
            translation: text_field(w.get(5)),
            statement: w.get(6).map_or(Ok(0), |v| v.parse())?,
        },
        ("violation", 4..=7) => Action::Violation {
            target: w[1].to_string(),
            reason: w[2].parse()?,
            action: w[3].parse()?,
            comment: text_field(w.get(4)),
            statement: w.get(5).map_or(Ok(0), |v| v.parse())?,
            ip: w.get(6).is_some_and(|v| *v == "1" || *v == "ip"),
        },
        ("bugreport", n) if n >= 2 => Action::BugReport(w[1..].join(" ")),
        ("rotate", 4) => Action::Rotate {
            item: w[1].parse()?,
            at: (w[2].parse()?, w[3].parse()?),
        },
        ("outfit", 6 | 7) => Action::Outfit {
            look: w[1].parse()?,
            colors: [w[2].parse()?, w[3].parse()?, w[4].parse()?, w[5].parse()?],
            addons: w.get(6).map_or(Ok(0), |v| v.parse())?,
        },
        ("questlog", 1) => Action::QuestLog,
        ("questline", 2) => Action::QuestLine(w[1].parse()?),
        ("vip", 3) if w[1] == "add" => Action::VipAdd(w[2].to_string()),
        ("vip", 3) if w[1] == "remove" => Action::VipRemove(w[2].to_string()),
        ("closetrade", 1) => Action::CloseTrade,
        ("item", 4 | 5) => Action::PlaceItem {
            item: w[1].parse()?,
            at: (w[2].parse()?, w[3].parse()?),
            value: w.get(4).map_or(Ok(0), |v| v.parse())?,
        },
        ("clear", 3) => Action::ClearTile {
            at: (w[1].parse()?, w[2].parse()?),
        },
        ("refresh", 1) => Action::Refresh,
        ("lua", n) if n >= 2 => Action::Lua(w[1..].join(" ")),
        ("raid", 9 | 10) => Action::Raid {
            race: w[1].to_string(),
            at: (w[2].parse()?, w[3].parse()?),
            spread: w[4].parse()?,
            count: (w[5].parse()?, w[6].parse()?),
            lifetime: w[7].parse()?,
            radius: w[8].parse()?,
            message: w.get(9).map(|m| m.replace('_', " ")),
        },
        _ => bail!("unknown command `{}`", w.join(" ")),
    })
}

impl Action {
    /// The other player a new-style command names (party, private talk, reports, VIP).
    pub fn player_target(&self) -> Option<&str> {
        match self {
            Self::Party(
                PartyOp::Invite(t) | PartyOp::Join(t) | PartyOp::Revoke(t) | PartyOp::Pass(t),
            )
            | Self::Talk {
                kind: TalkKind::Private(t),
                ..
            }
            | Self::Violation { target: t, .. }
            | Self::VipAdd(t)
            | Self::VipRemove(t) => Some(t),
            // `=<name>`: a report of a name that is no lab player (an NPC, a creature).
            Self::Report { target: t, .. } if !t.starts_with('=') => Some(t),
            _ => None,
        }
    }
}

/// A carried object as the client addresses it: the special coordinate
/// (0xFFFF, `y`, `z`) with `RNum` = `z`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarriedRef {
    pub y: u16,
    pub z: u8,
}

/// A body slot name, or `win<W>.<S>` for slot S of open container window W
/// (y = 0x40 + W, z = S; the oracle's `ParityCarriedRef`).
fn carried_ref(name: &str) -> Result<CarriedRef> {
    // `hotkey`: the 7.8 hotkey position (0xFFFF, 0, 0), a carried object found by type.
    if name == "hotkey" {
        return Ok(CarriedRef { y: 0, z: 0 });
    }
    if let Some(rest) = name.strip_prefix("win") {
        let (window, slot) = rest
            .split_once('.')
            .ok_or_else(|| anyhow::anyhow!("container ref `{name}` needs win<W>.<S>"))?;
        let window: u16 = window.parse()?;
        if window > 15 {
            bail!("container window `{window}` is above 15");
        }
        return Ok(CarriedRef {
            y: 0x40 + window,
            z: slot.parse()?,
        });
    }
    Ok(CarriedRef {
        y: u16::from(slot_nr(name)?),
        z: 0,
    })
}

/// Inventory slot number of a DSL slot name (the oracle's `ParitySlotNr`).
fn slot_nr(name: &str) -> Result<u8> {
    Ok(match name {
        "head" => 1,
        "neck" => 2,
        "bag" => 3,
        "torso" => 4,
        "right" => 5,
        "left" => 6,
        "legs" => 7,
        "feet" => 8,
        "finger" => 9,
        "ammo" => 10,
        other => bail!("unknown slot `{other}`"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_directive() {
        let s = Scenario::parse(
            "name t\nseed 7\nbeats 10\narena 5\nhole 1 2\nplayer p1 0 0\n\
             monster m1 rat 3 -1 # trailing comment\nat 1 p1 go ne\nat 2 p1 path e e s\n\
             at 3 p1 attack m1\nat 4 p1 tactics 1 1 0\nlag 5 1200\n",
        )
        .unwrap();
        assert_eq!(s.seed, 7);
        assert_eq!(s.holes, vec![(1, 2)]);
        assert_eq!(s.actors.len(), 2);
        assert_eq!(
            s.commands[1].action,
            Action::Path(vec![Dir::E, Dir::E, Dir::S])
        );
        assert_eq!(s.delay_for(5, 50), 1200);
        assert_eq!(s.delay_for(6, 50), 50);
    }

    #[test]
    fn parses_version_expectations_and_the_new_commands() {
        let s = Scenario::parse(
            "name t\nversion 860\nbeats 9\nplayer p1 0 0\nplayer p2 1 0\nnpc n1 rachel 2 0\n\
             at 1 p1 npcsay trade\nat 2 p1 buy 20266 3 0 ignorecap\nat 3 p1 party invite p2\n\
             at 4 p1 party share on\nat 5 p1 channelsay 4 hi all\nat 6 p1 use 20266 left\n\
             at 7 p1 report statement 3 p2 rude - 77\nexpect 2..4 p1 carries 20266 >= 3\n",
        )
        .unwrap();
        assert_eq!(s.version, tfs_rust_common::ProtocolVersion::V860);
        assert_eq!(s.expects.len(), 1);
        assert_eq!(
            s.commands[1].action,
            Action::Buy {
                item: 20266,
                amount: 3,
                subtype: 0,
                ignore_cap: true,
                backpacks: false
            }
        );
        assert_eq!(s.commands[3].action, Action::Party(PartyOp::Share(true)));
        assert!(Scenario::parse("name t\nversion 1098\n").is_err());
        assert!(Scenario::parse("name t\nbeats 2\nplayer p1 0 0\nexpect 3 p1 hp 1\n").is_err());
        assert!(Scenario::parse("name t\nbeats 2\nplayer p1 0 0\nexpect 1 p9 hp 1\n").is_err());
        assert!(
            Scenario::parse("name t\nbeats 2\nplayer p1 0 0\nat 1 p1 party invite p9\n").is_err()
        );
    }

    #[test]
    fn rejects_commands_for_monsters_and_unknown_targets() {
        assert!(Scenario::parse("name t\nbeats 3\nmonster m1 rat 0 0\nat 1 m1 stop\n").is_err());
        assert!(Scenario::parse("name t\nbeats 3\nplayer p1 0 0\nat 1 p1 attack x\n").is_err());
        assert!(Scenario::parse("name t\nbeats 3\nplayer p1 0 0\nat 4 p1 stop\n").is_err());
        assert!(
            Scenario::parse("name t\nbeats 3\nmonster m1 rat 0 0\nskill m1 sword 9\n").is_err()
        );
        assert!(Scenario::parse("name t\nbeats 3\nplayer p1 0 0\nequip p1 hat 3264\n").is_err());
    }
}
