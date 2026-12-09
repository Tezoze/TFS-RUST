//! The data a `moveuse.dat` condition or action carries, as the core ports read it.
//!
//! Parameter meanings follow `moveuse.cc` `CheckCondition` (`:86-373`) and
//! `ExecuteAction` (`:946-1493`). Coordinates are absolute map positions; relative
//! offsets (`*Rel`) are signed.

/// `ItemRuleEventType` (`moveuse.hh`): which `moveuse.dat` section a rule belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MoveUseKind {
    Use,
    MultiUse,
    Movement,
    Collision,
    Separation,
}

impl MoveUseKind {
    /// `Use` and `MultiUse` delete one piece of a stack, the others the whole stack
    /// (`moveuse.cc:1393-1396`).
    #[must_use]
    pub fn is_use_event(self) -> bool {
        matches!(self, Self::Use | Self::MultiUse)
    }
}

/// An object an event knows about: an item or a creature, by slotmap ffi key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MoveUseObject {
    #[default]
    None,
    Item(u64),
    Creature(u64),
}

/// `GetEventObject` numbers (`moveuse.cc:52-66`): 0 none, 1 `Obj1`, 2 `Obj2`, 3 `User`,
/// 4 `Temp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveUseRef {
    None,
    Obj1,
    Obj2,
    User,
    Temp,
}

impl MoveUseRef {
    /// From the Lua constant (`ItemRules.OBJ1` = 1 ...).
    #[must_use]
    pub fn from_number(n: i64) -> Option<Self> {
        Some(match n {
            0 => Self::None,
            1 => Self::Obj1,
            2 => Self::Obj2,
            3 => Self::User,
            4 => Self::Temp,
            _ => return None,
        })
    }
}

/// The objects of one `HandleEvent` call, plus the rule's `Temp`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MoveUseObjects {
    pub user: MoveUseObject,
    pub obj1: MoveUseObject,
    pub obj2: MoveUseObject,
    pub temp: MoveUseObject,
}

impl MoveUseObjects {
    /// `GetEventObject`.
    #[must_use]
    pub fn get(&self, r: MoveUseRef) -> MoveUseObject {
        match r {
            MoveUseRef::None => MoveUseObject::None,
            MoveUseRef::Obj1 => self.obj1,
            MoveUseRef::Obj2 => self.obj2,
            MoveUseRef::User => self.user,
            MoveUseRef::Temp => self.temp,
        }
    }
}

/// `Compare` operators (`moveuse.cc:68-84`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveUseCompare {
    Less,
    Greater,
    Equal,
    NotEqual,
    LessEqual,
    GreaterEqual,
}

impl MoveUseCompare {
    /// `<`, `>`, `=`, `<>`/`!=`/`N`, `<=`/`L`, `>=`/`G`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim() {
            "<" => Self::Less,
            ">" => Self::Greater,
            "=" | "==" => Self::Equal,
            "<>" | "!=" | "~=" | "N" => Self::NotEqual,
            "<=" | "L" => Self::LessEqual,
            ">=" | "G" => Self::GreaterEqual,
            _ => return None,
        })
    }

    #[must_use]
    pub fn compare(self, a: i64, b: i64) -> bool {
        match self {
            Self::Less => a < b,
            Self::Greater => a > b,
            Self::Equal => a == b,
            Self::NotEqual => a != b,
            Self::LessEqual => a <= b,
            Self::GreaterEqual => a >= b,
        }
    }
}

type Pos = (u16, u16, u8);
type Rel = (i32, i32, i32);

/// One `CheckCondition` case (`moveuse.cc:86-360`). Conditions that find an object
/// (`IsObjectThere`, `IsPlayerThere`, `IsCreatureThere`, `IsObjectInInventory`) set `Temp`.
#[derive(Clone, Debug, PartialEq)]
pub enum MoveUseCondition {
    IsPosition {
        obj: MoveUseRef,
        pos: Pos,
    },
    IsType {
        obj: MoveUseRef,
        type_id: u16,
    },
    IsCreature {
        obj: MoveUseRef,
    },
    IsPlayer {
        obj: MoveUseRef,
    },
    /// `HasFlag (Obj,Flag)`: the object type's `objects.srv` flag, by name.
    HasFlag {
        obj: MoveUseRef,
        flag: String,
    },
    HasInstanceAttribute {
        obj: MoveUseRef,
        attribute: String,
        op: MoveUseCompare,
        value: i32,
    },
    IsPeaceful {
        obj: MoveUseRef,
    },
    MayLogout {
        obj: MoveUseRef,
    },
    HasProfession {
        obj: MoveUseRef,
        profession: i32,
    },
    HasLevel {
        obj: MoveUseRef,
        op: MoveUseCompare,
        value: i32,
    },
    /// `HasRight (Obj,RIGHT)`: a player right, by name.
    HasRight {
        obj: MoveUseRef,
        right: String,
    },
    HasQuestValue {
        obj: MoveUseRef,
        quest: u32,
        op: MoveUseCompare,
        value: i32,
    },
    /// `TestSkill (Obj,Skill,Difficulty,Probability)`: skill by name.
    TestSkill {
        obj: MoveUseRef,
        skill: String,
        difficulty: i32,
        probability: i32,
    },
    CountObjects {
        obj: MoveUseRef,
        op: MoveUseCompare,
        value: i32,
    },
    CountObjectsOnMap {
        pos: Pos,
        op: MoveUseCompare,
        value: i32,
    },
    IsObjectThere {
        pos: Pos,
        type_id: u16,
    },
    IsCreatureThere {
        pos: Pos,
    },
    IsPlayerThere {
        pos: Pos,
    },
    IsObjectInInventory {
        obj: MoveUseRef,
        type_id: u16,
        count: i32,
    },
    IsProtectionZone {
        obj: MoveUseRef,
    },
    IsHouse {
        obj: MoveUseRef,
    },
    IsHouseOwner {
        obj: MoveUseRef,
        creature: MoveUseRef,
    },
    IsDressed {
        obj: MoveUseRef,
    },
    /// `random(1,100) <= percent`.
    Random {
        percent: i32,
    },
}

/// One `ExecuteAction` case (`moveuse.cc:946-1493`). Actions that make or find an object
/// (`Create*`, `Change*` on the map) set `Temp`.
#[derive(Clone, Debug, PartialEq)]
pub enum MoveUseAction {
    CreateOnMap {
        pos: Pos,
        type_id: u16,
        value: i32,
    },
    Create {
        obj: MoveUseRef,
        type_id: u16,
        value: i32,
    },
    /// `MonsterOnMap ([x,y,z],Race)`; the generator writes the race's monster name.
    MonsterOnMap {
        pos: Pos,
        monster: String,
    },
    Monster {
        obj: MoveUseRef,
        monster: String,
    },
    EffectOnMap {
        pos: Pos,
        effect: u8,
    },
    Effect {
        obj: MoveUseRef,
        effect: u8,
    },
    TextOnMap {
        pos: Pos,
        text: String,
        radius: i32,
    },
    Text {
        obj: MoveUseRef,
        text: String,
        radius: i32,
    },
    ChangeOnMap {
        pos: Pos,
        old_type: u16,
        new_type: u16,
        value: i32,
    },
    Change {
        obj: MoveUseRef,
        new_type: u16,
        value: i32,
    },
    ChangeRel {
        obj: MoveUseRef,
        rel: Rel,
        old_type: u16,
        new_type: u16,
        value: i32,
    },
    SetAttribute {
        obj: MoveUseRef,
        attribute: String,
        value: i32,
    },
    ChangeAttribute {
        obj: MoveUseRef,
        attribute: String,
        amount: i32,
    },
    SetQuestValue {
        obj: MoveUseRef,
        quest: u32,
        value: i32,
    },
    /// `Damage (Attacker,Victim,DamageType,Amount)`, `DAMAGE_*` bits (`enums.hh:148`).
    Damage {
        attacker: MoveUseRef,
        victim: MoveUseRef,
        damage_type: i32,
        amount: i32,
    },
    SetStart {
        obj: MoveUseRef,
        pos: Pos,
    },
    WriteName {
        writer: MoveUseRef,
        format: String,
        target: MoveUseRef,
    },
    WriteText {
        text: String,
        obj: MoveUseRef,
    },
    Logout {
        obj: MoveUseRef,
    },
    MoveAllOnMap {
        from: Pos,
        to: Pos,
    },
    MoveAll {
        obj: MoveUseRef,
        to: Pos,
    },
    MoveAllRel {
        obj: MoveUseRef,
        rel: Rel,
    },
    MoveTopOnMap {
        pos: Pos,
        type_id: u16,
        to: Pos,
    },
    MoveTop {
        obj: MoveUseRef,
        to: Pos,
    },
    MoveTopRel {
        obj: MoveUseRef,
        rel: Rel,
    },
    Move {
        obj: MoveUseRef,
        to: Pos,
    },
    MoveRel {
        obj: MoveUseRef,
        reference: MoveUseRef,
        rel: Rel,
    },
    Retrieve {
        obj: MoveUseRef,
        from_rel: Rel,
        to_rel: Rel,
    },
    DeleteAllOnMap {
        pos: Pos,
    },
    DeleteTopOnMap {
        pos: Pos,
        type_id: u16,
    },
    DeleteOnMap {
        pos: Pos,
        type_id: u16,
    },
    Delete {
        obj: MoveUseRef,
    },
    DeleteInInventory {
        obj: MoveUseRef,
        type_id: u16,
        value: i32,
    },
    Description {
        obj: MoveUseRef,
        creature: MoveUseRef,
    },
    LoadDepot {
        pos: Pos,
        type_id: u16,
        creature: MoveUseRef,
        depot: i32,
    },
    SaveDepot {
        pos: Pos,
        type_id: u16,
        creature: MoveUseRef,
        depot: i32,
    },
    SendMail {
        obj: MoveUseRef,
    },
}
