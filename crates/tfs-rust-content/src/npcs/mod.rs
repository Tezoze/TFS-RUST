//! Immutable NPC definition database — Lua `NpcType` / `NpcDialogue` registrations.
//!
//! Domain: TFS-style NPC content (`npc.cpp` / `NpcType`) under `data/npc/scripts/`.
//! 772 outcomes preserved later via importer → these types; runtime matching in NPC-4+.
//!
//! C++ reference (metadata shape): `tibia-game-master` `.npc` Name/Sex/Race/Outfit/Home/Radius/
//! GoStrength + `Behaviour`; TFS domain: `NpcType` appearance/movement/shop/parameters.

mod blessing;
mod dialogue;
mod shop;
mod span;
mod travel;
mod validate;

pub use blessing::Blessing;
pub use dialogue::{
    DialogueAction, DialogueExpr, DialoguePolicy, DialoguePredicate, DialogueProgram,
    DialogueProperty, DialogueRule, DialogueSituation, ExprOp, NpcCallbackId, NpcCustomVars,
    ServiceDiscount, ServiceKind, ServiceOffer, ServicePurse, SessionVar,
};
pub use shop::{NpcDestination, NpcShopDefinition, NpcShopItem, NpcShopMessages};
pub use span::SourceSpan;
pub use travel::TravelMoves;
pub use validate::{NpcValidateError, validate_pending_definitions};

use std::collections::HashMap;
use std::sync::Arc;

/// Typed NPC definition id (index into [`NpcDatabase::by_id`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NpcTypeId(pub u32);

impl NpcTypeId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Outfit / look for an NPC (TFS `npc:appearance` / 772 Outfit tuple).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpcAppearance {
    pub look_type: u16,
    pub look_head: u8,
    pub look_body: u8,
    pub look_legs: u8,
    pub look_feet: u8,
    pub look_addons: u8,
    pub look_type_ex: u16,
    pub look_mount: u16,
}

impl Default for NpcAppearance {
    fn default() -> Self {
        Self {
            look_type: 136,
            look_head: 0,
            look_body: 0,
            look_legs: 0,
            look_feet: 0,
            look_addons: 0,
            look_type_ex: 0,
            look_mount: 0,
        }
    }
}

/// Idle movement / home radius (772 Radius; `speed` is the 772 GoStrength —
/// the single source of truth for NPC walk speed, fed into `CreatureBase::speed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpcMovement {
    pub radius: u16,
    pub speed: u16,
}

impl Default for NpcMovement {
    fn default() -> Self {
        Self {
            radius: 0,
            speed: Self::USUAL_SPEED,
        }
    }
}

impl NpcMovement {
    /// `GoStrength` of most NPCs of 7.72.
    pub const USUAL_SPEED: u16 = 10;

    /// TFS files have the finished speed, `2 * GoStrength + 80` (`crmain.cc:445`); 100 is usual.
    pub fn from_tfs_speed(speed: u16) -> u16 {
        speed.saturating_sub(80) / 2
    }
}

/// Optional voice line for idle chatter (TFS voices).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpcVoice {
    pub text: String,
    pub interval_ms: u32,
    pub chance: u32,
}

/// Named custom Lua callback slot (opaque id; RegistryKey on LuaRuntime).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpcCallbackSlot {
    pub name: String,
    pub id: NpcCallbackId,
}

/// Immutable NPC type definition.
#[derive(Debug, Clone)]
pub struct NpcDefinition {
    pub id: NpcTypeId,
    pub name: String,
    pub appearance: NpcAppearance,
    pub health_max: u32,
    pub movement: NpcMovement,
    /// Speech bubble id (TFS); `0` = none.
    pub speech_bubble: u8,
    /// Sex: 0 female / 1 male (772 Sex); unused until spawn.
    pub sex: u8,
    /// Race id (772 Race).
    pub race: u16,
    pub parameters: HashMap<String, String>,
    pub voices: Vec<NpcVoice>,
    pub dialogue: Option<DialogueProgram>,
    pub shop: Option<NpcShopDefinition>,
    pub destinations: Vec<NpcDestination>,
    /// Custom predicate callbacks by name.
    pub custom_predicates: Vec<NpcCallbackSlot>,
    /// Custom action callbacks by name.
    pub custom_actions: Vec<NpcCallbackSlot>,
    /// Optional lifecycle callbacks (NPC-7).
    pub on_appear: Option<NpcCallbackId>,
    pub on_disappear: Option<NpcCallbackId>,
    pub on_move: Option<NpcCallbackId>,
    pub on_say: Option<NpcCallbackId>,
    pub on_think: Option<NpcCallbackId>,
    /// TFS-style callbacks about OTHER creatures near the NPC.
    pub on_creature_appear: Option<NpcCallbackId>,
    pub on_creature_disappear: Option<NpcCallbackId>,
    pub on_creature_move: Option<NpcCallbackId>,
}

impl NpcDefinition {
    /// `GetRaceUnpushable`: nobody pushes an NPC of such a race, a djinn for example. The race
    /// numbers are those of the 7.72 monster files with the flag `Unpushable`.
    pub fn race_unpushable(&self) -> bool {
        #[rustfmt::skip]
        const UNPUSHABLE: &[u16] = &[
            2, 3, 4, 6, 8, 9, 10, 11, 12, 16, 17, 18, 19, 20, 22, 23, 24, 26, 29, 34, 35, 37, 38,
            39, 40, 41, 42, 46, 48, 49, 51, 54, 55, 57, 58, 59, 63, 64, 65, 66, 67, 68, 70, 71,
            72, 73, 75, 77, 78, 79, 80, 83, 84, 85, 86, 87, 88, 89, 90, 91, 93, 95, 96, 97, 98,
            99, 100, 101, 103, 104, 107, 108, 109, 110, 113, 116, 117, 118, 119, 120, 121, 123,
            125, 201, 202, 203, 204, 205, 206, 207, 208, 209, 210, 211, 218, 219, 220, 221, 222,
            224, 225, 229, 230, 231, 232, 233, 234,
        ];
        UNPUSHABLE.binary_search(&self.race).is_ok()
    }
}

/// Frozen NPC registry: name → id → `Arc<NpcDefinition>`.
#[derive(Debug, Default, Clone)]
pub struct NpcDatabase {
    by_id: Vec<Arc<NpcDefinition>>,
    by_name: HashMap<String, NpcTypeId>,
}

impl NpcDatabase {
    /// Empty database.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of registered NPC types.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// Lookup by spawn/definition name (case-insensitive).
    pub fn get_by_name(&self, name: &str) -> Option<&Arc<NpcDefinition>> {
        let id = *self.by_name.get(&name.to_ascii_lowercase())?;
        self.get(id)
    }

    /// Lookup by typed id.
    pub fn get(&self, id: NpcTypeId) -> Option<&Arc<NpcDefinition>> {
        self.by_id.get(id.index())
    }

    /// Iterate all definitions in id order.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<NpcDefinition>> {
        self.by_id.iter()
    }

    /// Build from already-validated definitions (used by [`validate::validate_pending_definitions`]).
    pub(crate) fn from_validated(defs: Vec<NpcDefinition>) -> Self {
        let mut by_id = Vec::with_capacity(defs.len());
        let mut by_name = HashMap::with_capacity(defs.len());
        for def in defs {
            let key = def.name.to_ascii_lowercase();
            let id = def.id;
            by_name.insert(key, id);
            by_id.push(Arc::new(def));
        }
        Self { by_id, by_name }
    }
}

/// Intermediate definition before id assignment / freeze (Lua drain → validate).
#[derive(Debug, Clone, Default)]
pub struct PendingNpcDefinition {
    pub name: String,
    pub source_file: String,
    pub appearance: NpcAppearance,
    pub health_max: u32,
    pub movement: NpcMovement,
    pub speech_bubble: u8,
    pub sex: u8,
    pub race: u16,
    pub parameters: HashMap<String, String>,
    pub voices: Vec<NpcVoice>,
    pub dialogue: Option<DialogueProgram>,
    pub shop: Option<NpcShopDefinition>,
    pub destinations: Vec<NpcDestination>,
    pub custom_predicates: Vec<NpcCallbackSlot>,
    pub custom_actions: Vec<NpcCallbackSlot>,
    pub on_appear: Option<NpcCallbackId>,
    pub on_disappear: Option<NpcCallbackId>,
    pub on_move: Option<NpcCallbackId>,
    pub on_say: Option<NpcCallbackId>,
    pub on_think: Option<NpcCallbackId>,
    /// TFS-style callbacks about OTHER creatures near the NPC.
    pub on_creature_appear: Option<NpcCallbackId>,
    pub on_creature_disappear: Option<NpcCallbackId>,
    pub on_creature_move: Option<NpcCallbackId>,
}
