//! Return values for operations (queryAdd, queryRemove, etc.)
// C++ reference: `src/enums.h:389-465`

/// Return value for operations, matching C++ ReturnValue enum
// C++ ref: `src/enums.h:389-465`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ReturnValue {
    NoError = 0,
    NotPossible,
    NotEnoughRoom,
    PlayerIsPzLocked,
    PlayerIsNotInvited,
    CannotThrow,
    ThereIsNoWay,
    DestinationOutOfReach,
    CreatureBlock,
    NotMoveable,
    DropTwoHandedItem,
    BothHandsNeedToBeFree,
    CanOnlyUseOneWeapon,
    NeedExchange,
    CannotBeDressed,
    PutThisObjectInYourHand,
    PutThisObjectInBothHands,
    TooFarAway,
    FirstGoDownStairs,
    FirstGoUpStairs,
    ContainerNotEnoughRoom,
    NotEnoughCapacity,
    CannotPickup,
    ThisIsImpossible,
    DepotIsFull,
    CreatureDoesNotExist,
    CannotUseThisObject,
    /// 772 `FEDUP` (`sending.cc:323`).
    YouAreFull,
    /// 772 `NOTTURNABLE` (`sending.cc:407`).
    CannotTurnThisObject,
    /// 772 `DESTROYED` (`sending.c:363`): the object a queued use or turn was bound to
    /// is gone. `SendResult` prints nothing.
    Destroyed,
    /// 772 `NOKEYMATCH` (`sending.cc:396`).
    KeyDoesNotMatch,
    PlayerWithThisNameIsNotOnline,
    NotRequiredLevelToUseRune,
    YouAreAlreadyTrading,
    ThisPlayerIsAlreadyTrading,
    YouMayNotLogoutDuringAFight,
    DirectPlayerShoot,
    NotEnoughLevel,
    NotEnoughMagicLevel,
    NotEnoughMana,
    NotEnoughSoul,
    YouAreExhausted,
    YouCannotUseObjectsThatFast,
    PlayerIsNotReachable,
    CanOnlyUseThisRuneOnCreatures,
    /// 7.72 `TOOMANYSLAVES` (`sending.cc:344`).
    CannotControlMoreCreatures,
    ActionNotPermittedInProtectionZone,
    YouMayNotAttackThisPlayer,
    YouMayNotAttackAPersonInProtectionZone,
    YouMayNotAttackAPersonWhileInProtectionZone,
    YouMayNotAttackThisCreature,
    YouCanOnlyUseItOnCreatures,
    CreatureIsNotReachable,
    TurnSecureModeToAttackUnmarkedPlayers,
    YouNeedPremiumAccount,
    YouNeedToLearnThisSpell,
    YourVocationCannotUseThisSpell,
    YouNeedAWeaponToUseThisSpell,
    PlayerIsPzLockedLeavePvpZone,
    PlayerIsPzLockedEnterPvpZone,
    ActionNotPermittedInANoPvpZone,
    YouCannotLogoutHere,
    YouNeedAMagicItemToCastSpell,
    CannotConjureItemHere,
    YouNeedToSplitYourSpears,
    NameIsTooAmbiguous,
    CanOnlyUseOneShield,
    NoPartyMembersInRange,
    YouAreNotTheOwner,
    NoSuchRaidExists,
    AnotherRaidIsAlreadyExecuting,
    TradePlayerFarAway,
    YouDontOwnThisHouse,
    TradePlayerAlreadyOwnsAHouse,
    TradePlayerHighestBidder,
    YouCannotTradeThisHouse,
    YouDontHaveRequiredProfession,
    CannotMoveItemIsNotStoreItem,
    ItemCannotBeMovedThere,
    YouCannotUseThisBed,
    TooManyParts,
    NotCumulable,
    NoMatch,
    /// 772 `TOOMANYOBJECTS` (`sending.cc:342`, `cract.cc:676-677`).
    TooManyTradeObjects,
    /// 772 `CREATURENOTEXISTING` (`sending.c` `SendResult`): no race by that name.
    CreatureNameDoesNotExist,
    /// 8.53 stacking: a character below the first on its square (`pvp_rules.rs`).
    TooCrowded,
}

impl ReturnValue {
    /// Check if the return value indicates success
    pub fn is_success(self) -> bool {
        matches!(self, Self::NoError)
    }

    /// Check if the return value indicates failure
    pub fn is_error(self) -> bool {
        !self.is_success()
    }

    /// A status code a script returned, as a `Result`: `NoError` is `Ok`.
    pub fn into_result(self) -> Result<(), Self> {
        if self.is_success() { Ok(()) } else { Err(self) }
    }

    /// The status code scripts see for a `Result`: `Ok` is `NoError`.
    pub fn from_result(result: Result<(), Self>) -> Self {
        result.err().unwrap_or(Self::NoError)
    }

    /// Map a Lua EventCallback ReturnValue integer onto [`ReturnValue`].
    ///
    /// TFS `lua_tointeger` of `nil`/`true`/`false` is 0 (`RETURNVALUE_NOERROR`).
    pub fn from_script_int(v: i32) -> Self {
        match v {
            0 => Self::NoError,
            2 => Self::NotEnoughRoom,
            9 => Self::NotMoveable,
            _ if v < 0 => Self::NoError,
            _ => Self::NotPossible,
        }
    }

    /// Player-visible text — C++ `getReturnMessage` (`src/tools.cpp` ~1015–1234).
    pub fn description(self) -> &'static str {
        match self {
            Self::NoError => "No error.",
            Self::DestinationOutOfReach => "Destination is out of range.",
            Self::NotMoveable => "You cannot move this object.",
            Self::DropTwoHandedItem => "Drop the double-handed object first.",
            // L8 — 772 `sending.cc:304-308` uses "have to be" not "need to be".
            Self::BothHandsNeedToBeFree => "Both hands have to be free.",
            Self::CannotBeDressed => "You cannot dress this object there.",
            Self::PutThisObjectInYourHand => "Put this object in your hand.",
            Self::PutThisObjectInBothHands => "Put this object in both hands.",
            Self::CanOnlyUseOneWeapon => "You may only use one weapon.",
            Self::TooFarAway => "You are too far away.",
            Self::FirstGoDownStairs => "First go downstairs.",
            Self::FirstGoUpStairs => "First go upstairs.",
            // 772 `TOOHEAVY` (`sending.cc:300`).
            Self::NotEnoughCapacity => "This object is too heavy.",
            Self::ContainerNotEnoughRoom => "You cannot put more objects in this container.",
            Self::NeedExchange | Self::NotEnoughRoom => "There is not enough room.",
            Self::CannotPickup => "You cannot take this object.",
            Self::CannotThrow => "You cannot throw there.",
            Self::ThereIsNoWay => "There is no way.",
            Self::ThisIsImpossible => "This is impossible.",
            // 772 `ENTERPROTECTIONZONE` (`sending.cc:336`).
            Self::PlayerIsPzLocked => {
                "Characters who attacked other players may not enter a protection zone."
            }
            Self::PlayerIsNotInvited => "You are not invited.",
            Self::CreatureDoesNotExist => "Creature does not exist.",
            Self::CreatureNameDoesNotExist => "A creature with this name does not exist.",
            Self::TooCrowded => crate::pvp_rules::TOO_CROWDED,
            Self::DepotIsFull => "You cannot put more items in this depot.",
            Self::CannotUseThisObject => "You cannot use this object.",
            Self::YouAreFull => "You are full.",
            Self::CannotTurnThisObject => "You cannot turn this object.",
            Self::Destroyed => "",
            Self::KeyDoesNotMatch => "The key does not match.",
            Self::PlayerWithThisNameIsNotOnline => "A player with this name is not online.",
            // 772 `LOWMAGICLEVEL` (`sending.cc:324` `CheckRuneLevel`).
            Self::NotRequiredLevelToUseRune => "Your magic level is too low.",
            Self::YouAreAlreadyTrading => "You are already trading. Finish this trade first.",
            // 772 `PARTNERTRADING` (`sending.cc:341`).
            Self::ThisPlayerIsAlreadyTrading => "This person is already trading.",
            Self::YouMayNotLogoutDuringAFight => {
                "You may not logout during or immediately after a fight!"
            }
            Self::DirectPlayerShoot => "You are not allowed to shoot directly on players.",
            Self::NotEnoughLevel => "Your level is too low.",
            Self::NotEnoughMagicLevel => "You do not have enough magic level.",
            Self::NotEnoughMana => "You do not have enough mana.",
            // 772 `sending.cc:346` NOTENOUGHSOULPOINTS; TFS 1.4.2 omits "points".
            Self::NotEnoughSoul => "You do not have enough soulpoints.",
            Self::YouAreExhausted => "You are exhausted.",
            Self::YouCannotUseObjectsThatFast => "You cannot use objects that fast.",
            // 772 `sending.cc:330` NOCREATURE.
            Self::CannotControlMoreCreatures => "You cannot control more creatures.",
            Self::CanOnlyUseThisRuneOnCreatures => "You can only use this rune on creatures.",
            Self::PlayerIsNotReachable => "Player is not reachable.",
            Self::CreatureIsNotReachable => "Creature is not reachable.",
            Self::ActionNotPermittedInProtectionZone => {
                "This action is not permitted in a protection zone."
            }
            Self::YouMayNotAttackThisPlayer => "You may not attack this person.",
            Self::YouMayNotAttackThisCreature => "You may not attack this creature.",
            Self::YouMayNotAttackAPersonInProtectionZone => {
                "You may not attack a person in a protection zone."
            }
            Self::YouMayNotAttackAPersonWhileInProtectionZone => {
                "You may not attack a person while you are in a protection zone."
            }
            Self::YouCanOnlyUseItOnCreatures => "You can only use it on creatures.",
            Self::TurnSecureModeToAttackUnmarkedPlayers => {
                "Turn secure mode off if you really want to attack unmarked players."
            }
            Self::YouNeedPremiumAccount => "You need a premium account.",
            Self::YouNeedToLearnThisSpell => "You must learn this spell first.",
            Self::YourVocationCannotUseThisSpell => {
                "You have the wrong vocation to cast this spell."
            }
            Self::YouNeedAWeaponToUseThisSpell => "You need to equip a weapon to use this spell.",
            Self::PlayerIsPzLockedLeavePvpZone => {
                "You can not leave a pvp zone after attacking another player."
            }
            Self::PlayerIsPzLockedEnterPvpZone => {
                "You can not enter a pvp zone after attacking another player."
            }
            Self::ActionNotPermittedInANoPvpZone => {
                "This action is not permitted in a non pvp zone."
            }
            // 772 `CQuitGame` (`receiving.cc:102`).
            Self::YouCannotLogoutHere => "You may not logout here!",
            // 7.72 `MAGICITEM` (`sending.cc:324`).
            Self::YouNeedAMagicItemToCastSpell => "A magic item is necessary to cast this spell.",
            Self::CannotConjureItemHere => "You cannot conjure items here.",
            Self::YouNeedToSplitYourSpears => "You need to split your spears first.",
            Self::NameIsTooAmbiguous => "Playername is ambiguous.",
            Self::CanOnlyUseOneShield => "You may use only one shield.",
            Self::NoPartyMembersInRange => "No party members in range.",
            Self::YouAreNotTheOwner => "You are not the owner.",
            Self::NoSuchRaidExists => "No such raid exists.",
            Self::AnotherRaidIsAlreadyExecuting => "Another raid is already executing.",
            Self::TradePlayerFarAway => "Trade player is too far away.",
            Self::YouDontOwnThisHouse => "You don't own this house.",
            Self::TradePlayerAlreadyOwnsAHouse => "Trade player already owns a house.",
            Self::TradePlayerHighestBidder => {
                "Trade player is currently the highest bidder of an auctioned house."
            }
            Self::YouCannotTradeThisHouse => "You can not trade this house.",
            Self::YouDontHaveRequiredProfession => "You don't have the required profession.",
            Self::CannotMoveItemIsNotStoreItem => {
                "You cannot move this item into your Store inbox as it was not bought in the Store."
            }
            Self::ItemCannotBeMovedThere => "This item cannot be moved there.",
            Self::YouCannotUseThisBed => {
                "This bed can't be used, but Premium Account players can rent houses and sleep in beds there to regain health and mana."
            }
            Self::TooManyParts => "There are too many parts.",
            Self::NotCumulable => "This object is not stackable.",
            Self::NoMatch => "This object does not match.",
            Self::TooManyTradeObjects => "You can only trade up to 100 objects at one time.",
            // `RETURNVALUE_NOTPOSSIBLE`, `RETURNVALUE_CREATUREBLOCK`, etc. — `tools.cpp` default.
            Self::NotPossible | Self::CreatureBlock => "Sorry, not possible.",
        }
    }
}

impl std::fmt::Display for ReturnValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.description())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_return_value_success() {
        assert!(ReturnValue::NoError.is_success());
        assert!(!ReturnValue::NotPossible.is_success());
    }

    #[test]
    fn test_return_value_display() {
        let rv = ReturnValue::NotEnoughCapacity;
        assert_eq!(rv.to_string(), "This object is too heavy.");
    }

    /// Inventory / equip cancel text — `getReturnMessage` in `src/tools.cpp`.
    #[test]
    fn inventory_cancel_messages_match_tools_cpp() {
        assert_eq!(
            ReturnValue::CannotBeDressed.description(),
            "You cannot dress this object there."
        );
        assert_eq!(
            ReturnValue::NeedExchange.description(),
            "There is not enough room."
        );
        assert_eq!(
            ReturnValue::PutThisObjectInYourHand.description(),
            "Put this object in your hand."
        );
        assert_eq!(
            ReturnValue::DropTwoHandedItem.description(),
            "Drop the double-handed object first."
        );
        assert_eq!(
            ReturnValue::CanOnlyUseOneShield.description(),
            "You may use only one shield."
        );
        assert_eq!(
            ReturnValue::NotEnoughCapacity.description(),
            "This object is too heavy."
        );
        assert_eq!(
            ReturnValue::CreatureBlock.description(),
            "Sorry, not possible."
        );
    }

    /// Lua `RETURNVALUE_*` codes (`sendCancelMessage`) show the same text as native
    /// (`sending.cc:300` capacity, `receiving.cc:102` logout refusal).
    #[test]
    fn lua_return_value_codes_match_native_text() {
        use tfs_rust_lua::userdata::player::return_value_message;
        for (code, rv) in [
            (21, ReturnValue::NotEnoughCapacity),
            (30, ReturnValue::YouMayNotLogoutDuringAFight),
            (55, ReturnValue::YouCannotLogoutHere),
        ] {
            assert_eq!(return_value_message(code), rv.description(), "code {code}");
        }
    }
}
