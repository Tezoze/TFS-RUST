//! Names of the script events a creature takes part in.

/// The names given to `creature:registerEvent` (TFS `Creature::eventsList`), each once and in
/// the order they were added: the scripts run in that order.
#[derive(Debug, Clone, Default)]
pub struct ScriptEventNames(Vec<String>);

impl ScriptEventNames {
    pub fn from_names(names: &[String]) -> Self {
        let mut events = Self::default();
        for name in names {
            events.insert(name.clone());
        }
        events
    }

    /// `false` when the name was there already.
    pub fn insert(&mut self, name: String) -> bool {
        if self.0.contains(&name) {
            return false;
        }
        self.0.push(name);
        true
    }

    /// `false` when the name was not there.
    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.0.len();
        self.0.retain(|n| n != name);
        self.0.len() != before
    }

    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_kept_once_and_in_order() {
        let mut names = ScriptEventNames::default();
        assert!(names.insert("b".into()));
        assert!(names.insert("a".into()));
        assert!(!names.insert("b".into()));
        assert_eq!(names.as_slice(), ["b", "a"]);
        assert!(names.remove("b"));
        assert!(!names.remove("b"));
        assert_eq!(names.as_slice(), ["a"]);
    }
}
