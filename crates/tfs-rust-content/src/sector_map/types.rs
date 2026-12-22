//! Object type flags and targets from `objects.srv`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use tfs_rust_common::error::Result;

use super::read_file;

/// Attributes naming the type an object turns into when used, unlocked, rotated,
/// destroyed or expired.
const TARGETS: &[&str] = &[
    "ChangeTarget",
    "KeydoorTarget",
    "NamedoorTarget",
    "LeveldoorTarget",
    "QuestdoorTarget",
    "RotateTarget",
    "ExpireTarget",
    "DestroyTarget",
];

/// How many state changes [`ObjectTypes::same_thing`] follows.
const MAX_STATES: usize = 5;

#[derive(Debug, Default, Clone)]
pub struct ObjectType {
    pub name: String,
    flags: HashSet<String>,
    targets: Vec<u16>,
    /// `Some(0)`: the object disappears.
    pub expire_target: Option<u16>,
}

#[derive(Debug, Default)]
pub struct ObjectTypes(HashMap<u16, ObjectType>);

impl ObjectTypes {
    pub fn load(path: &Path) -> Result<Self> {
        Ok(Self::parse(&String::from_utf8_lossy(&read_file(path)?)))
    }

    pub fn parse(text: &str) -> Self {
        let mut out: HashMap<u16, ObjectType> = HashMap::new();
        let mut id = None;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            if key.trim() == "TypeID" {
                id = value.split_whitespace().next().and_then(|v| v.parse().ok());
                if let Some(id) = id {
                    out.insert(id, ObjectType::default());
                }
                continue;
            }
            let Some(t) = id.and_then(|id| out.get_mut(&id)) else {
                continue;
            };
            let list = || {
                value
                    .trim_matches(['{', '}'])
                    .split(',')
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
            };
            match key.trim() {
                "Name" => t.name = value.trim_matches('"').to_string(),
                "Flags" => t.flags = list().map(str::to_string).collect(),
                "Attributes" => {
                    for (k, v) in list().filter_map(|a| a.split_once('=')) {
                        let Ok(v) = v.parse::<u16>() else { continue };
                        if k == "ExpireTarget" {
                            t.expire_target = Some(v);
                        }
                        if v != 0 && TARGETS.contains(&k) {
                            t.targets.push(v);
                        }
                    }
                }
                _ => {}
            }
        }
        Self(out)
    }

    pub fn has(&self, id: u16, flag: &str) -> bool {
        self.0.get(&id).is_some_and(|t| t.flags.contains(flag))
    }

    pub fn get(&self, id: u16) -> Option<&ObjectType> {
        self.0.get(&id)
    }

    pub fn name(&self, id: u16) -> &str {
        self.0.get(&id).map_or("", |t| t.name.as_str())
    }

    fn leads_to(&self, from: u16, to: u16) -> bool {
        let mut seen = vec![from];
        let mut edge = vec![from];
        for _ in 0..MAX_STATES {
            let mut next = Vec::new();
            for id in edge {
                for &t in self.0.get(&id).map_or(&[][..], |t| &t.targets) {
                    if t == to {
                        return true;
                    }
                    if !seen.contains(&t) {
                        seen.push(t);
                        next.push(t);
                    }
                }
            }
            edge = next;
        }
        false
    }

    /// Whether one type is another state of the other: an open and a closed door, a dug
    /// and a filled hole, a crate and its debris.
    pub fn same_thing(&self, a: u16, b: u16) -> bool {
        a == b || self.leads_to(a, b) || self.leads_to(b, a)
    }

    /// Stack place of a type: 7.7 sector files list ground, borders, bottom objects and
    /// top objects before everything else.
    pub fn stack_rank(&self, id: u16) -> u8 {
        ["Bank", "Clip", "Bottom", "Top"]
            .iter()
            .position(|f| self.has(id, f))
            .map_or(4, |r| r as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRV: &str = "\
TypeID      = 10 # closed
Name        = \"a closed door\"
Flags       = {ChangeUse,Unmove}
Attributes  = {ChangeTarget=11}

TypeID      = 11
Name        = \"an open door\"
Flags       = {ChangeUse,Unmove}

TypeID      = 12
Flags       = {Bank}
Attributes  = {Waypoints=11,ExpireTarget=0}
";

    #[test]
    fn reads_flags_names_and_targets() {
        let t = ObjectTypes::parse(SRV);
        assert!(t.has(10, "Unmove") && !t.has(10, "Bank"));
        assert_eq!(t.name(11), "an open door");
        assert!(t.same_thing(10, 11) && t.same_thing(11, 10));
        assert!(!t.same_thing(11, 12), "Waypoints is not a target");
        assert_eq!(t.get(12).and_then(|t| t.expire_target), Some(0));
        assert_eq!((t.stack_rank(12), t.stack_rank(10)), (0, 4));
    }
}
