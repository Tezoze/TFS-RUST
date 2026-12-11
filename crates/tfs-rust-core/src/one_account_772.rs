//! One character per account online at a time.
//!
//! 772 reference: `communication.cc` `PerformRegistration`, query manager login code 13:
//! "You may only login with one character\nof your account at the same time."
//! (`LOGIN_MESSAGE_ERROR`, then the connection closes).
//!
//! `config.lua` `onePlayerOnlinePerAccount` (default `true`) turns the rule off.
//! Gamemaster accounts (account type 4 and up) are exempt.

use tfs_rust_db::LoadedPlayerData;

use crate::config::get_bool_or;
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;

/// `ACCOUNT_TYPE_GAMEMASTER` (`800src/enums.h`), the same line the waiting list uses.
const ACCOUNT_TYPE_GAMEMASTER: u8 = 4;

/// 772 login code 13 text (`communication.cc` `PerformRegistration`).
pub(crate) const ONE_CHARACTER_TEXT: &str =
    "You may only login with one character\nof your account at the same time.";

/// Whether a login of character `guid` on `account_id` must be refused because one of
/// `online` (`(account_id, guid)` of each character in the world) is another character
/// of that account. A character that is still in the world itself is a takeover of its
/// own body, never a second character.
pub(crate) fn second_character_online(
    enabled: bool,
    account_type: u8,
    account_id: u32,
    guid: u32,
    online: impl IntoIterator<Item = (u32, u32)>,
) -> bool {
    if !enabled || account_type >= ACCOUNT_TYPE_GAMEMASTER {
        return false;
    }
    online
        .into_iter()
        .any(|(other_account, other_guid)| other_account == account_id && other_guid != guid)
}

/// The refusal packet when `loaded` may not enter, else `None`. A body that stays in
/// the world after its connection dropped (logout block) still counts as online, as
/// the 772 query manager counts a character until it has left the game.
pub(crate) fn deny_login(world: &GameWorld, loaded: &LoadedPlayerData) -> Option<Vec<u8>> {
    let enabled = get_bool_or(&world.config, "onePlayerOnlinePerAccount", true).unwrap_or(true);
    let account_id = u32::try_from(loaded.player.account_id).unwrap_or(0);
    let guid = u32::try_from(loaded.player.id).unwrap_or(0);
    let online =
        world
            .creatures
            .player_ids()
            .iter()
            .filter_map(|cid| match world.creatures.get(*cid) {
                Some(CreatureKind::Player(p)) => Some((p.account_id, p.guid.get())),
                _ => None,
            });
    second_character_online(enabled, loaded.account_type, account_id, guid, online)
        .then(|| tfs_rust_net::protocol_login_out::build_game_login_error(ONE_CHARACTER_TEXT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_character_of_the_account_is_refused() {
        assert!(second_character_online(true, 1, 7, 20, [(7, 10)]));
    }

    #[test]
    fn other_accounts_and_the_same_character_are_let_in() {
        assert!(!second_character_online(true, 1, 7, 20, [(8, 10)]));
        assert!(!second_character_online(true, 1, 7, 20, [(7, 20)]));
        assert!(!second_character_online(true, 1, 7, 20, []));
    }

    #[test]
    fn gamemaster_accounts_are_exempt() {
        assert!(!second_character_online(true, 4, 7, 20, [(7, 10)]));
        assert!(!second_character_online(true, 6, 7, 20, [(7, 10)]));
        assert!(second_character_online(true, 3, 7, 20, [(7, 10)]));
    }

    #[test]
    fn the_config_switch_turns_the_rule_off() {
        assert!(!second_character_online(false, 1, 7, 20, [(7, 10)]));
    }
}
