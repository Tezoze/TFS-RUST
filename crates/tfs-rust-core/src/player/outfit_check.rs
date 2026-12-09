//! 7.72 `TPlayer::CheckOutfit` (`crplayer.cc:1175-1210`): at login a player whose
//! saved outfit is outside the outfit range of their sex gets the base outfit of
//! that sex in the default colours.

use tfs_rust_common::PlayerSex;

use crate::creature::Outfit;

/// Default colours `CheckOutfit` gives a reset outfit (head, body, legs, feet).
const DEFAULT_COLORS: [i32; 4] = [78, 69, 58, 76];

/// Account type from which a player counts as a gamemaster (`AccountType::GameMaster`).
const GAMEMASTER_ACCOUNT_TYPE: u8 = 4;

/// Apply `CheckOutfit` to a 7.72 player's outfit.
///
/// The gamemaster branch (`GAMEMASTER_OUTFIT` right forces outfit 75) has no
/// counterpart right in the data pack's groups, so gamemaster accounts keep the
/// outfit they saved.
pub(crate) fn check_outfit(outfit: &mut Outfit, sex: PlayerSex, account_type: u8) {
    if account_type >= GAMEMASTER_ACCOUNT_TYPE {
        return;
    }
    let (first, last) = match sex {
        PlayerSex::Male => (128, 134),
        PlayerSex::Female => (136, 142),
    };
    if (first..=last).contains(&outfit.look_type) {
        return;
    }
    outfit.look_type = first;
    let [head, body, legs, feet] = DEFAULT_COLORS;
    outfit.look_head = head;
    outfit.look_body = body;
    outfit.look_legs = legs;
    outfit.look_feet = feet;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outfit(look_type: i32) -> Outfit {
        Outfit {
            look_type,
            look_head: 1,
            look_body: 2,
            look_legs: 3,
            look_feet: 4,
            look_addons: 0,
            look_type_ex: 0,
        }
    }

    #[test]
    fn keeps_outfit_in_range() {
        let mut o = outfit(130);
        check_outfit(&mut o, PlayerSex::Male, 1);
        assert_eq!((o.look_type, o.look_head), (130, 1));
    }

    #[test]
    fn resets_outfit_out_of_range() {
        let mut o = outfit(0);
        check_outfit(&mut o, PlayerSex::Male, 1);
        assert_eq!(
            (
                o.look_type,
                o.look_head,
                o.look_body,
                o.look_legs,
                o.look_feet
            ),
            (128, 78, 69, 58, 76)
        );
        let mut o = outfit(128);
        check_outfit(&mut o, PlayerSex::Female, 1);
        assert_eq!(o.look_type, 136);
    }

    #[test]
    fn gamemaster_keeps_outfit() {
        let mut o = outfit(75);
        check_outfit(&mut o, PlayerSex::Male, 5);
        assert_eq!(o.look_type, 75);
    }
}
