//! House access lists and invite/door gates.
//!
//! Domain: TFS `house.cpp` `House` / `Door` / `AccessList`.
//! Outcomes: door use gate matches TFS/TVP `Door::canUse` (owner/subowner or per-door list).

use std::collections::HashSet;
use tfs_rust_common::PlayerGuid;

/// C++ `GUEST_LIST` — `house.h`.
pub const GUEST_LIST: u32 = 0x100;
/// C++ `SUBOWNER_LIST` — `house.h`.
pub const SUBOWNER_LIST: u32 = 0x101;

/// C++ `AccessHouseLevel_t` — `house.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AccessHouseLevel {
    NotInvited = 0,
    Guest = 1,
    SubOwner = 2,
    Owner = 3,
}

/// C++ `AccessList` — player GUID set + `*` allow-everyone (`house.cpp` `parseList` / `isInList`).
/// Guild ranks are ignored until guild house lists are wired (lines with `@` are skipped).
#[derive(Debug, Clone, Default)]
pub struct AccessList {
    pub player_guids: HashSet<PlayerGuid>,
    pub allow_everyone: bool,
    /// Original text for `getAccessList` / save round-trip.
    pub raw: String,
}

impl AccessList {
    /// Collect lowercase player name candidates from a list blob (no DB).
    pub fn candidate_names(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        for (i, line) in text.lines().enumerate() {
            if i >= 100 {
                break;
            }
            let line = line.trim().trim_matches('\t');
            if line.is_empty() || line.starts_with('#') || line.len() > 100 {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            if lower.contains('@') || lower.contains('!') || lower.contains('?') {
                continue;
            }
            if lower == "*" || lower.contains('*') {
                continue;
            }
            out.push(lower);
        }
        out
    }

    /// C++ `AccessList::parseList` — resolve player names via `resolve` (name → guid).
    pub fn parse_list(text: &str, mut resolve: impl FnMut(&str) -> Option<u32>) -> Self {
        let mut list = Self {
            raw: text.to_string(),
            ..Self::default()
        };
        if text.is_empty() {
            return list;
        }
        for (i, line) in text.lines().enumerate() {
            if i >= 100 {
                break;
            }
            let line = line.trim().trim_matches('\t');
            if line.is_empty() || line.starts_with('#') || line.len() > 100 {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            if lower.contains('@') {
                // Guild / guild-rank — deferred (no-op until guild house lists).
                continue;
            }
            if lower == "*" {
                list.allow_everyone = true;
                continue;
            }
            if lower.contains('!') || lower.contains('*') || lower.contains('?') {
                continue;
            }
            if let Some(guid) = resolve(&lower) {
                list.player_guids.insert(PlayerGuid::new(guid));
            }
        }
        list
    }

    /// C++ `AccessList::isInList` (player GUID path; guild ranks omitted).
    pub fn is_in_list(&self, player_guid: PlayerGuid) -> bool {
        self.allow_everyone || self.player_guids.contains(&player_guid)
    }
}

/// `CheckAccessRight` (`houses.cc:99`).
///
/// `1` allow, `-1` deny, `0` the line does not apply. `guild` is `(rank, guild name)`.
pub fn check_access_right(rule: &str, player_name: &str, guild: Option<(&str, &str)>) -> i8 {
    let (negate, rule) = match rule.strip_prefix('!') {
        Some(rest) => (true, rest),
        None => (false, rule),
    };
    if rule.is_empty() {
        return 0;
    }
    let matched = if rule.contains('@') {
        let Some((rank, guild_name)) = guild.filter(|(_, name)| !name.is_empty()) else {
            return 0;
        };
        let help = if rank.is_empty() {
            format!("@{guild_name}")
        } else {
            format!("{rank}@{guild_name}")
        };
        match_house_string(rule, &help)
    } else {
        match_house_string(rule, player_name)
    };
    if !matched {
        0
    } else if negate {
        -1
    } else {
        1
    }
}

/// `MatchString` (`strings.c:385`): `*` any run, `?` exactly one character, anything
/// else one character under `toLower`. The corpus fills an edit-distance table and
/// accepts a zero cost; that zero-cost set is the plain wildcard language, matched here
/// greedily in O(pattern × text) (a line of stars must not stall a step onto a house).
fn match_house_string(pattern: &str, text: &str) -> bool {
    let (mut p, mut t) = (0, 0);
    // Pattern index just past the last `*`, and the text index its run ends at.
    let mut star: Option<(usize, usize)> = None;
    while let Some(tc) = text[t..].chars().next() {
        match pattern[p..].chars().next() {
            Some('*') => {
                p += 1;
                star = Some((p, t));
                continue;
            }
            Some(pc) if pc == '?' || fold_case(pc) == fold_case(tc) => {
                p += pc.len_utf8();
                t += tc.len_utf8();
                continue;
            }
            _ => {}
        }
        // Mismatch: let the last star swallow one more character, or fail.
        let Some((star_p, star_t)) = star else {
            return false;
        };
        let next_t = star_t + text[star_t..].chars().next().map_or(1, char::len_utf8);
        star = Some((star_p, next_t));
        p = star_p;
        t = next_t;
    }
    pattern[p..].bytes().all(|b| b == b'*')
}

/// `toLower` (`mudinc.c:84`): `A-Z` and Latin-1 `0xC0..=0xDE` move down by 32.
fn fold_case(c: char) -> char {
    match c {
        'A'..='Z' | '\u{C0}'..='\u{DE}' => char::from_u32(u32::from(c) + 32).unwrap_or(c),
        _ => c,
    }
}

/// `MayOpenDoor` line scan (`houses.cc:586`). First deny wins, else the first allow.
pub fn door_text_allows(text: &str, player_name: &str, guild: Option<(&str, &str)>) -> bool {
    if text.is_empty() {
        return false;
    }
    for line in text.split('\n') {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let rule = truncate_guest_line(line);
        match check_access_right(rule, player_name, guild) {
            -1 => return false,
            1 => return true,
            _ => {}
        }
    }
    false
}

fn truncate_guest_line(line: &str) -> &str {
    const MAX_HOUSE_GUEST_NAME: usize = 100;
    if line.len() >= MAX_HOUSE_GUEST_NAME {
        let mut end = MAX_HOUSE_GUEST_NAME - 1;
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        &line[..end]
    } else {
        line
    }
}

/// A player as `CheckAccessRight` sees them: the character id for `IsOwner`, the name
/// for name rules and `(rank, guild)` for `@` rules.
#[derive(Debug, Clone, Copy)]
pub struct HouseVisitor<'a> {
    pub guid: PlayerGuid,
    pub name: &'a str,
    pub guild: Option<(&'a str, &'a str)>,
}

impl<'a> HouseVisitor<'a> {
    pub fn of(player: &'a crate::creature::Player) -> Self {
        let social = &player.social;
        Self {
            guid: player.guid,
            name: &player.base.name,
            guild: (!social.guild_name.is_empty())
                .then_some((social.guild_rank.as_str(), social.guild_name.as_str())),
        }
    }
}

/// The entries `ChangeGuests` / `ChangeSubowners` (`houses.c:340-358`, `:399-417`) keep:
/// at most `max` lines that are neither empty nor `#` comments, each cut to 59 bytes.
pub(crate) fn stored_list_entries(text: &str, max: usize) -> impl Iterator<Item = &str> {
    text.split('\n')
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .take(max)
        .map(|l| truncate_bytes(l, 59))
}

/// The stored form of a guest or subowner list: its [`stored_list_entries`], one per line.
pub(crate) fn stored_list_text(text: &str, max: usize) -> String {
    let mut out = String::with_capacity(text.len());
    for entry in stored_list_entries(text, max) {
        out.push_str(entry);
        out.push('\n');
    }
    out
}

/// `IsSubowner` / `IsGuest` (`houses.c:166-210`): the stored entries in order, the first
/// one that applies decides.
pub fn list_allows(text: &str, max: usize, visitor: &HouseVisitor<'_>) -> bool {
    for rule in stored_list_entries(text, max) {
        match check_access_right(rule, visitor.name, visitor.guild) {
            -1 => return false,
            1 => return true,
            _ => {}
        }
    }
    false
}

/// At most 10 subowner and 100 guest lines (`ChangeSubowners`, `ChangeGuests`).
pub const MAX_SUBOWNER_LINES: usize = 10;
pub const MAX_GUEST_LINES: usize = 100;

fn truncate_bytes(line: &str, max: usize) -> &str {
    if line.len() <= max {
        return line;
    }
    let mut end = max;
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    &line[..end]
}

#[derive(Debug, Clone, Default)]
pub struct HouseAccess {
    pub owner_guid: Option<PlayerGuid>,
    /// Cached `House::ownerName` / corpus `THouse::OwnerName` (look text, boot `getNameByGuid`).
    pub owner_name: String,
    pub subowners: HashSet<PlayerGuid>,
    pub guests: HashSet<PlayerGuid>,
    /// Guest-list `*` — everyone is invited (`AccessList::allowEveryone` on guest list).
    pub guests_allow_everyone: bool,
    /// Guest list raw text (`House::getAccessList` / `house_lists` round-trip).
    pub guest_list_raw: String,
    /// Subowner list raw text.
    pub subowner_list_raw: String,
}

/// C++ `House::canEditAccessList` — `house.cpp` (~312).
pub fn can_edit_access_list(level: AccessHouseLevel, list_id: u32) -> bool {
    match level {
        AccessHouseLevel::Owner => true,
        AccessHouseLevel::SubOwner => list_id == GUEST_LIST,
        AccessHouseLevel::NotInvited | AccessHouseLevel::Guest => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_list_skips_comments_and_guild() {
        let list = AccessList::parse_list("# comment\n@guild\nalice", |n| {
            if n == "alice" { Some(1) } else { None }
        });
        assert!(list.is_in_list(PlayerGuid::new(1)));
        assert_eq!(list.player_guids.len(), 1);
    }

    #[test]
    fn subowner_edits_guests_only() {
        assert!(can_edit_access_list(AccessHouseLevel::Owner, GUEST_LIST));
        assert!(can_edit_access_list(AccessHouseLevel::Owner, SUBOWNER_LIST));
        assert!(can_edit_access_list(AccessHouseLevel::Owner, 3));
        assert!(can_edit_access_list(AccessHouseLevel::SubOwner, GUEST_LIST));
        assert!(!can_edit_access_list(
            AccessHouseLevel::SubOwner,
            SUBOWNER_LIST
        ));
        assert!(!can_edit_access_list(AccessHouseLevel::Guest, GUEST_LIST));
    }

    #[test]
    fn door_text_matches_name_and_deny() {
        assert!(door_text_allows("alice\n", "Alice", None));
        assert!(!door_text_allows("!alice\nalice\n", "Alice", None));
        assert!(door_text_allows("# note\n!bob\n*a*\n", "Alice", None));
        assert!(!door_text_allows("", "Alice", None));
    }

    /// `MatchString` (`strings.c:385`) as the corpus writes it: the edit-distance table.
    fn corpus_match_string(pattern: &str, text: &str) -> bool {
        let s: Vec<char> = text.chars().collect();
        let pat: Vec<char> = pattern.chars().collect();
        let mut d = vec![vec![0u32; pat.len() + 1]; s.len() + 1];
        for (i, row) in d.iter_mut().enumerate() {
            row[0] = i as u32;
        }
        for j in 1..=pat.len() {
            let c = pat[j - 1];
            let (edit, del, ins) = match c {
                '*' => (0, 0, 0),
                '?' => (0, 1, 1),
                _ => (1, 1, 1),
            };
            d[0][j] = d[0][j - 1] + del;
            for i in 1..=s.len() {
                let edit2 = if fold_case(s[i - 1]) == fold_case(c) {
                    0
                } else {
                    edit
                };
                d[i][j] = (d[i - 1][j] + ins)
                    .min(d[i][j - 1] + del)
                    .min(d[i - 1][j - 1] + edit2);
            }
        }
        d[s.len()][pat.len()] == 0
    }

    fn all_strings(alphabet: &[char], max_len: usize) -> Vec<String> {
        let mut out = vec![String::new()];
        let mut frontier = vec![String::new()];
        for _ in 0..max_len {
            let mut next = Vec::new();
            for s in &frontier {
                for &c in alphabet {
                    let mut grown = s.clone();
                    grown.push(c);
                    next.push(grown);
                }
            }
            out.extend(next.iter().cloned());
            frontier = next;
        }
        out
    }

    #[test]
    fn match_string_agrees_with_corpus_table_exhaustively() {
        let patterns = all_strings(&['a', 'B', '*', '?', 'Ä'], 4);
        let texts = all_strings(&['A', 'b', 'ä', '*', '?'], 4);
        for pattern in &patterns {
            for text in &texts {
                assert_eq!(
                    match_house_string(pattern, text),
                    corpus_match_string(pattern, text),
                    "pattern {pattern:?} text {text:?}"
                );
            }
        }
    }

    #[test]
    fn match_string_cases() {
        for (pattern, text, want) in [
            ("alice", "Alice", true),
            ("ALICE", "alice", true),
            ("alice", "alic", false),
            ("alice", "alicee", false),
            ("*", "", true),
            ("*", "Anyone", true),
            ("a*", "Alice", true),
            ("*e", "Alice", true),
            ("*li*", "Alice", true),
            ("*x*", "Alice", false),
            ("a?ice", "Alice", true),
            ("a?ice", "Aice", false),
            ("?", "", false),
            ("a**e", "Alice", true),
        ] {
            assert_eq!(
                match_house_string(pattern, text),
                want,
                "{pattern} / {text}"
            );
        }
    }

    #[test]
    fn many_stars_do_not_stall() {
        // A 59-byte guest line of stars against a long name that fails at the end.
        let pattern = format!("{}x", "*".repeat(58));
        let name = "a".repeat(30);
        let start = std::time::Instant::now();
        assert!(!match_house_string(&pattern, &name));
        assert!(match_house_string(&pattern, &format!("{name}x")));
        assert!(start.elapsed() < std::time::Duration::from_millis(200));
    }
}
