//! Take what players left off a live map, by comparing it with a clean reference map.
//!
//! An object that is also on the reference field stays. Loose items without a match go,
//! and so do corpses, spills and everything loose in a house. Ground, walls and other
//! fixed objects always stay: where the maps differ there, the live map is the older
//! original. What could be either is kept and put on the review list.

use std::collections::{HashMap, HashSet};

use super::types::ObjectTypes;
use super::{Attrs, Object, Pos, SectorMap};

/// How far a reference item may have been dragged and still be put back.
const DRAG_RANGE: u16 = 2;

/// Loose types CipSoft also used as decoration, by `objects.srv` name. Kept for review.
const MAYBE_DECORATION: &[&str] = &[
    "a grave flower",
    "a skull",
    "a bone",
    "a pile of bones",
    "a used candelabrum",
    "wooden trash",
];

/// `(type)` that `conversion.lst` knows but `objects.srv` lacks, and players carry.
const FOOTBALL: u16 = 2990;

/// 7.5 has one water type. 7.7 uses six, and only those can be fished.
const OLD_WATER: u16 = 618;
const WATER: std::ops::RangeInclusive<u16> = 4597..=4602;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Action {
    /// Not on the clean map.
    Removed,
    /// Put back where the reference map has it.
    Moved,
    /// Put back into its reference state (door closed, hole filled, crate repaired).
    Reset,
    /// Player text wiped.
    TextCleared,
    /// On the clean map, but may be player litter.
    Review,
    /// The reference map has this loose item and the live map did not. Not added.
    Missing,
}

#[derive(Debug, Clone)]
pub struct Change {
    pub action: Action,
    pub why: &'static str,
    pub pos: Pos,
    pub id: u16,
    pub detail: String,
}

pub struct Cleaner<'a> {
    pub types: &'a ObjectTypes,
    /// The clean map.
    pub reference: &'a SectorMap,
    /// House fields.
    pub houses: &'a HashSet<Pos>,
    /// Review types to remove after all.
    pub drop: &'a HashSet<u16>,
}

/// What to do with an object the reference field has no match for.
enum Verdict {
    Keep,
    Review(&'static str),
    Remove(&'static str),
    /// Loose: look for its reference spot nearby, else remove or review.
    Loose(&'static str, bool),
    /// Expired into another type.
    Become(u16),
}

impl Cleaner<'_> {
    fn is(&self, id: u16, flag: &str) -> bool {
        self.types.has(id, flag)
    }

    fn takeable(&self, id: u16) -> bool {
        self.is(id, "Take") || id == FOOTBALL
    }

    /// Players can move it.
    fn loose(&self, id: u16) -> bool {
        self.takeable(id) || (self.types.get(id).is_some() && !self.is(id, "Unmove"))
    }

    fn writable(&self, id: u16) -> bool {
        self.is(id, "Write") || self.is(id, "WriteOnce")
    }

    fn near_house(&self, (x, y, z): Pos) -> bool {
        (x.saturating_sub(1)..=x.saturating_add(1)).any(|x| {
            (y.saturating_sub(1)..=y.saturating_add(1)).any(|y| self.houses.contains(&(x, y, z)))
        })
    }

    fn verdict(&self, id: u16, house: bool) -> Verdict {
        let decoration = MAYBE_DECORATION.contains(&self.types.name(id));
        if self.is(id, "Corpse") {
            return Verdict::Remove("corpse");
        }
        if self.is(id, "LiquidPool") {
            return Verdict::Remove("spill");
        }
        if self.loose(id) {
            return if house {
                Verdict::Loose("house contents", false)
            } else if self.takeable(id) {
                Verdict::Loose(
                    if decoration {
                        "loose item, maybe decoration"
                    } else {
                        "loose item"
                    },
                    decoration,
                )
            } else {
                Verdict::Loose("movable object", true)
            };
        }
        if let Some(end) = self.expires_into(id) {
            return if end == 0 {
                Verdict::Remove("expired")
            } else {
                Verdict::Become(end)
            };
        }
        if decoration {
            return Verdict::Review("debris");
        }
        Verdict::Keep
    }

    /// The type a temporary object ends as, `0` when it vanishes. `None` for objects that
    /// do not expire or only cycle (growing wheat).
    fn expires_into(&self, id: u16) -> Option<u16> {
        let mut now = id;
        for _ in 0..8 {
            match self.types.get(now)?.expire_target {
                Some(0) => return Some(0),
                Some(t) => now = t,
                None => return (now != id).then_some(now),
            }
            if now == id {
                return None;
            }
        }
        None
    }

    fn water(&self, map: &mut SectorMap) {
        for (pos, field) in map.iter_mut() {
            let Some(ground) = field.objects.first_mut().filter(|o| o.id == OLD_WATER) else {
                continue;
            };
            let reference = self
                .reference
                .get(pos)
                .and_then(|f| f.objects.first())
                .map(|o| o.id);
            ground.id = match reference {
                Some(id) if id == OLD_WATER || WATER.contains(&id) => id,
                _ => {
                    let h = u32::from(pos.0)
                        .wrapping_mul(0x9E37_79B1)
                        .wrapping_add(u32::from(pos.1).wrapping_mul(0x85EB_CA77));
                    WATER.start() + ((h >> 16) % 6) as u16
                }
            };
        }
    }

    /// Clean `map` in place and return every change.
    pub fn clean(&self, map: &mut SectorMap) -> Vec<Change> {
        let mut log = Vec::new();

        // Loose reference objects without a match on their own field, by type.
        let mut wanted: HashMap<u16, Vec<(Pos, Object)>> = HashMap::new();
        // Loose live objects without a match on their own field.
        let mut strays: Vec<(Pos, Object, &'static str, bool)> = Vec::new();

        let mut positions: Vec<Pos> = map.keys().copied().collect();
        positions.sort_unstable_by_key(|(x, y, z)| (*z, *y, *x));
        for &pos in &positions {
            let Some(field) = map.get_mut(&pos) else {
                continue;
            };
            let mut reference: Vec<Option<&Object>> = self
                .reference
                .get(&pos)
                .map_or_default(|f| f.objects.iter().map(Some).collect());
            let mut take = |matches: &dyn Fn(u16) -> bool| {
                reference
                    .iter_mut()
                    .find(|r| r.is_some_and(|r| matches(r.id)))
                    .and_then(Option::take)
            };
            let house = self.near_house(pos);
            let live = std::mem::take(&mut field.objects);
            // Exact matches first, so another state of a neighbour cannot claim them.
            let matched: Vec<Option<&Object>> =
                live.iter().map(|o| take(&|id| id == o.id)).collect();
            for (o, same) in live.into_iter().zip(matched) {
                if let Some(r) = same {
                    field.objects.push(self.merge(o, r, pos, &mut log));
                    continue;
                }
                let state = (!self.is(o.id, "Bank") || self.is(o.id, "Expire"))
                    .then(|| take(&|id| self.types.same_thing(o.id, id)))
                    .flatten();
                if let Some(r) = state {
                    log.push(Change {
                        action: Action::Reset,
                        why: "other state",
                        pos,
                        id: o.id,
                        detail: format!("{} {}", r.id, self.types.name(r.id)),
                    });
                    field.objects.push(r.clone());
                    continue;
                }
                match self.verdict(o.id, house) {
                    Verdict::Keep => field.objects.push(self.fixed(o, pos, &mut log)),
                    Verdict::Review(why) => {
                        if self.review(&o, pos, why, &mut log) {
                            field.objects.push(o);
                        }
                    }
                    Verdict::Remove(why) => log.push(self.change(Action::Removed, why, pos, &o)),
                    Verdict::Loose(why, review) => strays.push((pos, o, why, review)),
                    Verdict::Become(id) => {
                        log.push(Change {
                            action: Action::Reset,
                            why: "expired",
                            pos,
                            id: o.id,
                            detail: format!("{id} {}", self.types.name(id)),
                        });
                        field.objects.push(Object::new(id));
                    }
                }
            }
            for r in reference.into_iter().flatten() {
                if self.loose(r.id) {
                    wanted.entry(r.id).or_default().push((pos, r.clone()));
                }
            }
        }

        for (pos, o, why, review) in strays {
            let spots = wanted.get_mut(&o.id);
            let nearest = spots.and_then(|spots| {
                let (i, d) = spots
                    .iter()
                    .enumerate()
                    .filter(|(_, (p, _))| p.2 == pos.2)
                    .map(|(i, (p, _))| (i, p.0.abs_diff(pos.0).max(p.1.abs_diff(pos.1))))
                    .min_by_key(|(_, d)| *d)?;
                (d <= DRAG_RANGE).then(|| spots.swap_remove(i))
            });
            if let Some((home, r)) = nearest {
                let mut c = self.change(Action::Moved, why, pos, &o);
                c.detail = format!("to {},{},{}", home.0, home.1, home.2);
                log.push(c);
                map.entry(home).or_default().objects.push(r);
            } else if review {
                if self.review(&o, pos, why, &mut log) {
                    let o = self.fixed(o, pos, &mut log);
                    map.entry(pos).or_default().objects.push(o);
                }
            } else {
                log.push(self.change(Action::Removed, why, pos, &o));
            }
        }
        for (pos, r) in wanted.into_values().flatten() {
            log.push(self.change(Action::Missing, "only on the reference map", pos, &r));
        }
        // Last: fished-out water has expired into the old type by now.
        self.water(map);
        for field in map.values_mut() {
            field.objects.sort_by_key(|o| self.types.stack_rank(o.id));
        }
        log.sort_by_key(|c| (c.action, c.id, c.pos));
        log
    }

    fn change(&self, action: Action, why: &'static str, pos: Pos, o: &Object) -> Change {
        Change {
            action,
            why,
            pos,
            id: o.id,
            detail: describe(o),
        }
    }

    /// Log an object for review. `false` when its type is on the drop list.
    fn review(&self, o: &Object, pos: Pos, why: &'static str, log: &mut Vec<Change>) -> bool {
        let keep = !self.drop.contains(&o.id);
        let action = if keep {
            Action::Review
        } else {
            Action::Removed
        };
        log.push(self.change(action, why, pos, o));
        keep
    }

    /// A live object that is on the reference field too. Loose items take the reference
    /// values; fixed objects keep their own, minus what players can change.
    fn merge(&self, mut o: Object, r: &Object, pos: Pos, log: &mut Vec<Change>) -> Object {
        if self.loose(o.id) {
            for c in &o.contents {
                if !r.contents.iter().any(|r| r.id == c.id) {
                    log.push(self.change(Action::Removed, "container contents", pos, c));
                }
            }
            return r.clone();
        }
        if !self.is(o.id, "Chest") {
            o.contents = self.contents(std::mem::take(&mut o.contents), &r.contents, pos, log);
        }
        if (self.writable(o.id) || self.is(o.id, "NameDoor")) && o.text() != r.text() {
            log.push(self.change(Action::TextCleared, "player text", pos, &o));
            o.attrs_mut().text = r.text().map(<[u8]>::to_vec);
        }
        if self.is(o.id, "LiquidContainer") {
            o.attrs_mut().subtype = r.attrs().and_then(|a| a.subtype);
        }
        o
    }

    /// A kept object the reference field does not have.
    fn fixed(&self, mut o: Object, pos: Pos, log: &mut Vec<Change>) -> Object {
        if !self.is(o.id, "Chest") {
            o.contents = self.contents(std::mem::take(&mut o.contents), &[], pos, log);
        }
        if o.text().is_some() && (self.writable(o.id) || self.is(o.id, "NameDoor")) {
            log.push(self.change(Action::TextCleared, "player text", pos, &o));
            o.attrs_mut().text = None;
        }
        o
    }

    /// Contents of a container that stays: what the reference has too, plus printed books,
    /// which players cannot write.
    fn contents(
        &self,
        live: Vec<Object>,
        reference: &[Object],
        pos: Pos,
        log: &mut Vec<Change>,
    ) -> Vec<Object> {
        let mut reference: Vec<Option<&Object>> = reference.iter().map(Some).collect();
        let mut out = Vec::new();
        for o in live {
            let same = reference
                .iter_mut()
                .find(|r| r.is_some_and(|r| r.id == o.id))
                .and_then(Option::take);
            if let Some(r) = same {
                out.push(r.clone());
            } else if o.text().is_some() && !self.writable(o.id) {
                if self.review(&o, pos, "book in a container", log) {
                    out.push(o);
                }
            } else {
                log.push(self.change(Action::Removed, "container contents", pos, &o));
            }
        }
        for r in reference.into_iter().flatten() {
            log.push(self.change(Action::Missing, "container contents", pos, r));
        }
        out
    }
}

/// Amount, text and contents of an object on one line.
pub fn describe(o: &Object) -> String {
    let mut parts = Vec::new();
    if let Some(Attrs { subtype, text, .. }) = o.attrs() {
        if let Some(n) = subtype {
            parts.push(format!("x{n}"));
        }
        if let Some(t) = text {
            let t: String = t.iter().map(|b| char::from(*b)).collect();
            parts.push(format!("{t:?}"));
        }
    }
    if !o.contents.is_empty() {
        let inside: Vec<String> = o
            .contents
            .iter()
            .map(|c| format!("{} {}", c.id, describe(c)).trim_end().to_string())
            .collect();
        parts.push(format!("[{}]", inside.join(", ")));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::super::Field;
    use super::*;

    const SRV: &str = "\
TypeID = 100
Flags = {Bank,Unmove}
TypeID = 101
Name = \"a sword\"
Flags = {Take}
TypeID = 102
Flags = {Container,Unmove}
TypeID = 103
Flags = {Corpse,Expire}
TypeID = 104
Flags = {NameDoor,Unmove}
Attributes = {ChangeTarget=105}
TypeID = 105
Flags = {NameDoor,Unmove}
TypeID = 106
Name = \"a skull\"
Flags = {Take}
TypeID = 107
Flags = {Unmove}
TypeID = 108
Flags = {Text,Take}
TypeID = 109
Flags = {Unmove,Expire}
Attributes = {ExpireTarget=107}
TypeID = 110
Flags = {Chest,Unmove}
TypeID = 618
Flags = {Bank,Unmove}
TypeID = 620
Flags = {Bank,Unmove,Expire}
Attributes = {ExpireTarget=618}
";
    const AT: Pos = (100, 100, 7);

    fn field(ids: &[u16]) -> Field {
        Field {
            objects: ids.iter().map(|id| Object::new(*id)).collect(),
            ..Field::default()
        }
    }

    fn run_with(
        live: Vec<(Pos, Field)>,
        reference: Vec<(Pos, Field)>,
        houses: &[Pos],
        drop: &[u16],
    ) -> (SectorMap, Vec<Change>) {
        let types = ObjectTypes::parse(SRV);
        let mut map: SectorMap = live.into_iter().collect();
        let log = Cleaner {
            types: &types,
            reference: &reference.into_iter().collect(),
            houses: &houses.iter().copied().collect(),
            drop: &drop.iter().copied().collect(),
        }
        .clean(&mut map);
        (map, log)
    }

    fn run(live: &[u16], reference: &[u16]) -> (Vec<u16>, Vec<Action>) {
        let (map, log) = run_with(
            vec![(AT, field(live))],
            vec![(AT, field(reference))],
            &[],
            &[],
        );
        (ids(&map, AT), log.iter().map(|c| c.action).collect())
    }

    fn ids(map: &SectorMap, pos: Pos) -> Vec<u16> {
        map[&pos].objects.iter().map(|o| o.id).collect()
    }

    #[test]
    fn litter_goes_and_reference_items_stay() {
        // Two swords, one of them on the reference map.
        let (left, log) = run(&[100, 101, 103, 101], &[100, 101]);
        assert_eq!(left, [100, 101]);
        assert_eq!(log, [Action::Removed, Action::Removed]);
    }

    #[test]
    fn fixed_objects_only_the_old_map_has_stay() {
        assert_eq!(run(&[100, 107], &[100]), (vec![100, 107], vec![]));
    }

    #[test]
    fn states_go_back_to_the_reference() {
        assert_eq!(run(&[100, 105], &[100, 104]).0, [100, 104]);
        // Without a reference, a temporary object becomes what it expires into.
        assert_eq!(run(&[100, 109], &[100]).0, [100, 107]);
    }

    #[test]
    fn dragged_item_goes_home_once() {
        let near = (101, 102, 7);
        let (map, log) = run_with(
            vec![(AT, field(&[100, 101, 101])), (near, field(&[100]))],
            vec![(AT, field(&[100])), (near, field(&[100, 101]))],
            &[],
            &[],
        );
        assert_eq!(ids(&map, AT), [100]);
        assert_eq!(ids(&map, near), [100, 101]);
        let actions: Vec<Action> = log.iter().map(|c| c.action).collect();
        assert_eq!(actions, [Action::Removed, Action::Moved]);
    }

    #[test]
    fn decoration_is_reviewed_outside_and_removed_in_houses() {
        assert_eq!(
            run(&[100, 106], &[100]),
            (vec![100, 106], vec![Action::Review])
        );
        for (houses, drop) in [(&[AT][..], &[][..]), (&[][..], &[106][..])] {
            let (map, log) = run_with(vec![(AT, field(&[100, 106]))], vec![], houses, drop);
            assert_eq!(ids(&map, AT), [100]);
            assert_eq!(log[0].action, Action::Removed);
        }
    }

    #[test]
    fn door_names_are_wiped_and_chest_contents_kept() {
        let mut live = field(&[100]);
        let text = |t: &str| Attrs {
            text: Some(t.into()),
            ..Attrs::default()
        };
        live.objects.push(Object::with(104, text("zic horus")));
        let mut chest = Object::new(110);
        chest.contents.push(Object::new(101));
        live.objects.push(chest);
        let mut shelf = Object::new(102);
        shelf.contents.push(Object::new(101));
        shelf.contents.push(Object::with(108, text("Printed")));
        live.objects.push(shelf);
        let (map, _) = run_with(vec![(AT, live)], vec![], &[], &[]);
        let o = &map[&AT].objects;
        assert_eq!(o[1].text(), None);
        assert_eq!(o[2].contents.len(), 1);
        assert_eq!(o[3].contents.len(), 1);
        assert_eq!(o[3].contents[0].id, 108);
    }

    #[test]
    fn old_water_becomes_fishable() {
        let (left, _) = run(&[618], &[4600]);
        assert_eq!(left, [4600]);
        assert!(WATER.contains(&run(&[618], &[]).0[0]));
        assert_eq!(run(&[618], &[618]).0, [618]);
        // Fished out (620) expires into 618 first.
        assert_eq!(run(&[620], &[4600]).0, [4600]);
    }
}
