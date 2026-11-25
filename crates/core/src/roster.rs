//! Champion and fuse names, bundled with the app.
use crate::ids::Guid;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A champion or fuse looked up in the roster. Ids the roster has never heard of stay usable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Named {
    Known { slug: String, name: String },
    Unknown(Guid),
}

#[derive(Debug, Clone)]
pub struct Roster {
    champions: HashMap<Guid, (String, String)>,
    fuses: HashMap<Guid, (String, String)>,
}

fn parse_table(root: &serde_json::Value, key: &str) -> HashMap<Guid, (String, String)> {
    let table = root
        .get(key)
        .and_then(|t| t.as_object())
        .unwrap_or_else(|| panic!("bundled roster.json: `{key}` is not an object"));
    table
        .iter()
        .map(|(id, entry)| {
            let id = Guid::parse(id)
                .unwrap_or_else(|| panic!("bundled roster.json: bad id `{id}` in `{key}`"));
            let field = |f: &str| {
                entry
                    .get(f)
                    .and_then(|v| v.as_str())
                    .unwrap_or_else(|| panic!("bundled roster.json: `{key}` entry without `{f}`"))
                    .to_string()
            };
            (id, (field("slug"), field("name")))
        })
        .collect()
}

impl Roster {
    /// The roster shipped inside the binary. A malformed file is a build-time mistake
    /// (a test covers it), so this panics with a clear message instead of returning an error.
    pub fn bundled() -> Roster {
        let root: serde_json::Value = serde_json::from_str(include_str!("../roster.json"))
            .expect("bundled roster.json is not valid JSON");
        Roster {
            champions: parse_table(&root, "champions"),
            fuses: parse_table(&root, "fuses"),
        }
    }

    pub fn champion(&self, id: &Guid) -> Named {
        Self::lookup(&self.champions, id)
    }

    pub fn fuse(&self, id: &Guid) -> Named {
        Self::lookup(&self.fuses, id)
    }

    /// Every champion as (slug, name), sorted by name.
    pub fn champions(&self) -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = self.champions.values().cloned().collect();
        all.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        all
    }

    /// Every fuse as (slug, name), sorted by name.
    pub fn fuses(&self) -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = self.fuses.values().cloned().collect();
        all.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        all
    }

    #[cfg(test)]
    pub fn champion_count(&self) -> usize {
        self.champions.len()
    }

    #[cfg(test)]
    pub fn fuse_count(&self) -> usize {
        self.fuses.len()
    }

    fn lookup(table: &HashMap<Guid, (String, String)>, id: &Guid) -> Named {
        match table.get(id) {
            Some((slug, name)) => Named::Known {
                slug: slug.clone(),
                name: name.clone(),
            },
            None => Named::Unknown(id.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `special` matcher in summary.rs is a prefix match on the slug.
    #[test]
    fn no_champion_slug_is_a_prefix_of_another() {
        let r = Roster::bundled();
        let slugs: Vec<String> = r
            .champions
            .values()
            .map(|(s, _)| s.replace('-', ""))
            .collect();
        for a in &slugs {
            for b in &slugs {
                assert!(
                    a == b || !b.starts_with(a.as_str()),
                    "{a} is a prefix of {b}"
                );
            }
        }
    }
}
