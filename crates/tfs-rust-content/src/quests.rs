//! `data/XML/quests.xml`: the "questlog has been updated" storage index and the
//! 8.0 quest log window (`0xF0` / `0xF1`).
//!
//! C++ reference: `800src/quests.cpp` `Quests::loadFromXml`, `Quests::isQuestStorage`,
//! `Quest::isStarted` / `isCompleted`, `Mission::isStarted` / `isCompleted` /
//! `getName` / `getDescription`. 7.72 has no quest log; only the 8.0 codec uses the window.

use std::collections::BTreeMap;
use std::path::Path;

use roxmltree::Document;
use tfs_rust_common::error::{Result, TfsRustError};

#[derive(Debug, Clone, Default)]
pub struct QuestCatalog {
    starts: Vec<(u32, i32)>,
    missions: Vec<MissionSpan>,
    /// Every `<quest>` in file order; ids are 1-based (`Quests::loadFromXml` `++id`).
    quests: Vec<QuestDef>,
}

#[derive(Debug, Clone)]
struct QuestDef {
    id: u16,
    name: String,
    start_storage: u32,
    start_value: i32,
    missions: Vec<MissionDef>,
}

#[derive(Debug, Clone)]
struct MissionDef {
    name: String,
    storage_id: u32,
    start: i32,
    end: i32,
    ignore_end: bool,
    /// `description` attribute; when set, `missionstate` children are ignored.
    main_description: String,
    states: BTreeMap<i32, String>,
}

/// One line of the quest log window (`ProtocolGame::sendQuestLog`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestLogEntry {
    pub id: u16,
    pub name: String,
    pub completed: bool,
}

/// One started mission of a quest line (`ProtocolGame::sendQuestLine`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestMissionEntry {
    pub name: String,
    pub description: String,
}

impl MissionDef {
    /// `Mission::isStarted`. `value` is `None` when the player has no such storage key.
    fn is_started(&self, value: Option<i32>) -> bool {
        let Some(value) = value else {
            return false;
        };
        value >= self.start && (self.ignore_end || value <= self.end)
    }

    /// `Mission::isCompleted`.
    fn is_completed(&self, value: Option<i32>) -> bool {
        match value {
            Some(v) if self.ignore_end => v >= self.end,
            Some(v) => v == self.end,
            None => false,
        }
    }

    /// `Mission::getName`.
    fn display_name(&self, value: Option<i32>) -> String {
        if self.is_completed(value) {
            format!("{} (completed)", self.name)
        } else {
            self.name.clone()
        }
    }

    /// `Mission::getDescription`. A missing key reads as 0 there (`int32_t value`
    /// left as the storage default), but the mission only shows once started.
    fn description(&self, value: Option<i32>) -> String {
        let value = value.unwrap_or(-1);
        if !self.main_description.is_empty() {
            return self
                .main_description
                .replace("|STATE|", &value.to_string())
                .replace("\\n", "\n");
        }
        for current in (self.start..=self.end).rev() {
            let hit = if self.ignore_end {
                value >= current
            } else {
                value == current
            };
            if hit && let Some(text) = self.states.get(&current) {
                return text.clone();
            }
        }
        "An error has occurred, please contact a gamemaster.".to_string()
    }
}

#[derive(Debug, Clone)]
struct MissionSpan {
    storage_id: u32,
    start: i32,
    end: i32,
    /// `mission` `description` attribute was empty, so any in-range write qualifies.
    main_description_empty: bool,
}

impl QuestCatalog {
    pub fn load(path: &Path) -> Result<Self> {
        let xml = std::fs::read_to_string(path).map_err(|e| TfsRustError::Content {
            file: path.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;
        Self::parse(&xml).map_err(|message| TfsRustError::Content {
            file: path.to_string_lossy().into_owned(),
            message,
        })
    }

    pub fn parse(xml: &str) -> std::result::Result<Self, String> {
        let doc = Document::parse(xml).map_err(|e| e.to_string())?;
        let mut catalog = Self::default();
        let Some(root) = doc.descendants().find(|n| n.has_tag_name("quests")) else {
            return Ok(catalog);
        };
        for quest in root.children().filter(|n| n.has_tag_name("quest")) {
            let mut def = QuestDef {
                id: u16::try_from(catalog.quests.len() + 1).unwrap_or(u16::MAX),
                name: quest.attribute("name").unwrap_or("").to_string(),
                start_storage: attr_u32(quest, "startstorageid").unwrap_or(0),
                start_value: attr_i32(quest, "startstoragevalue").unwrap_or(0),
                missions: Vec::new(),
            };
            for mission in quest.children().filter(|n| n.has_tag_name("mission")) {
                let main_description = mission.attribute("description").unwrap_or("").to_string();
                let states = if main_description.is_empty() {
                    mission
                        .children()
                        .filter(|n| n.has_tag_name("missionstate"))
                        .filter_map(|n| {
                            Some((
                                attr_i32(n, "id")?,
                                n.attribute("description").unwrap_or("").to_string(),
                            ))
                        })
                        .collect()
                } else {
                    BTreeMap::new()
                };
                def.missions.push(MissionDef {
                    name: mission.attribute("name").unwrap_or("").to_string(),
                    storage_id: attr_u32(mission, "storageid").unwrap_or(0),
                    start: attr_i32(mission, "startvalue").unwrap_or(0),
                    end: attr_i32(mission, "endvalue").unwrap_or(0),
                    ignore_end: matches!(
                        mission.attribute("ignoreendvalue"),
                        Some("true" | "1" | "yes")
                    ),
                    main_description,
                    states,
                });
            }
            catalog.quests.push(def);
            if let (Some(id), Some(value)) = (
                attr_u32(quest, "startstorageid"),
                attr_i32(quest, "startstoragevalue"),
            ) {
                catalog.starts.push((id, value));
            }
            for mission in quest.children().filter(|n| n.has_tag_name("mission")) {
                let Some(storage_id) = attr_u32(mission, "storageid") else {
                    continue;
                };
                let Some(start) = attr_i32(mission, "startvalue") else {
                    continue;
                };
                let Some(end) = attr_i32(mission, "endvalue") else {
                    continue;
                };
                let description = mission.attribute("description").unwrap_or("");
                catalog.missions.push(MissionSpan {
                    storage_id,
                    start,
                    end,
                    main_description_empty: description.is_empty(),
                });
            }
        }
        Ok(catalog)
    }

    /// `ProtocolGame::sendQuestLog`: every started quest, in file order.
    /// `storage` returns `None` for a key the player does not have.
    pub fn quest_log(&self, storage: impl Fn(u32) -> Option<i32>) -> Vec<QuestLogEntry> {
        self.quests
            .iter()
            .filter(|q| storage(q.start_storage).is_some_and(|v| v >= q.start_value))
            .map(|q| QuestLogEntry {
                id: q.id,
                name: q.name.clone(),
                completed: q
                    .missions
                    .iter()
                    .all(|m| m.is_completed(storage(m.storage_id))),
            })
            .collect()
    }

    /// `Game::playerShowQuestLine` + `ProtocolGame::sendQuestLine`: the started
    /// missions of quest `id`, or `None` when no quest has that id.
    pub fn quest_line(
        &self,
        id: u16,
        storage: impl Fn(u32) -> Option<i32>,
    ) -> Option<Vec<QuestMissionEntry>> {
        let quest = self.quests.iter().find(|q| q.id == id)?;
        Some(
            quest
                .missions
                .iter()
                .filter_map(|m| {
                    let value = storage(m.storage_id);
                    m.is_started(value).then(|| QuestMissionEntry {
                        name: m.display_name(value),
                        description: m.description(value),
                    })
                })
                .collect(),
        )
    }

    /// `Quests::isQuestStorage` (`800src/quests.cpp`).
    pub fn is_quest_storage(&self, key: u32, value: i32, old_value: i32) -> bool {
        if self
            .starts
            .iter()
            .any(|(id, start)| *id == key && *start == value)
        {
            return true;
        }
        for mission in &self.missions {
            if mission.storage_id != key || value < mission.start || value > mission.end {
                continue;
            }
            if mission.main_description_empty
                || old_value < mission.start
                || old_value > mission.end
            {
                return true;
            }
        }
        false
    }
}

fn attr_u32(node: roxmltree::Node, name: &str) -> Option<u32> {
    node.attribute(name)?.parse().ok()
}

fn attr_i32(node: roxmltree::Node, name: &str) -> Option<i32> {
    node.attribute(name)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_quest_storage_matches_cpp() {
        let xml = r#"
            <quests>
                <quest name="Example" startstorageid="1001" startstoragevalue="1">
                    <mission name="M" storageid="1001" startvalue="1" endvalue="3">
                        <missionstate id="1" description="a" />
                    </mission>
                    <mission name="Described" storageid="9" startvalue="4" endvalue="5" description="main" />
                </quest>
            </quests>
        "#;
        let catalog = QuestCatalog::parse(xml).expect("parse");
        assert!(catalog.is_quest_storage(1001, 1, 0));
        assert!(catalog.is_quest_storage(1001, 2, 2));
        assert!(!catalog.is_quest_storage(1001, 9, 0));
        assert!(catalog.is_quest_storage(9, 4, 0));
        assert!(!catalog.is_quest_storage(9, 4, 4));
    }

    #[test]
    fn quest_log_and_line_follow_800src() {
        let xml = r#"
            <quests>
                <quest name="Example" startstorageid="1001" startstoragevalue="1">
                    <mission name="M1" storageid="1001" startvalue="1" endvalue="3" ignoreendvalue="true">
                        <missionstate id="1" description="one" />
                        <missionstate id="3" description="three" />
                    </mission>
                    <mission name="M2" storageid="2002" startvalue="4" endvalue="5" description="at |STATE|" />
                </quest>
                <quest name="Unstarted" startstorageid="7" startstoragevalue="1" />
            </quests>
        "#;
        let catalog = QuestCatalog::parse(xml).expect("parse");
        let storage = |vals: &'static [(u32, i32)]| {
            move |k: u32| vals.iter().find(|(key, _)| *key == k).map(|(_, v)| *v)
        };

        assert!(catalog.quest_log(storage(&[])).is_empty());

        let s = storage(&[(1001, 2)]);
        assert_eq!(
            catalog.quest_log(s),
            vec![QuestLogEntry {
                id: 1,
                name: "Example".into(),
                completed: false
            }]
        );
        assert_eq!(
            catalog.quest_line(1, s).expect("quest"),
            vec![QuestMissionEntry {
                name: "M1".into(),
                description: "one".into()
            }]
        );

        let s = storage(&[(1001, 9), (2002, 5)]);
        assert!(catalog.quest_log(s)[0].completed);
        assert_eq!(
            catalog.quest_line(1, s).expect("quest"),
            vec![
                QuestMissionEntry {
                    name: "M1 (completed)".into(),
                    description: "three".into()
                },
                QuestMissionEntry {
                    name: "M2 (completed)".into(),
                    description: "at 5".into()
                },
            ]
        );
        assert!(catalog.quest_line(9, s).is_none());
    }
}
