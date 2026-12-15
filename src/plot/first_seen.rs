//! Adding category names to a list in first-seen order without scanning the list.

use std::collections::{HashMap, HashSet};

/// Remembers the names already in a category list, so a builder can add the names it
/// reads in first-seen order with one hash lookup each. Checking the list itself with
/// `Vec::contains` makes a builder quadratic in the number of distinct names.
///
/// Built from the list as it stands, so names a caller put there earlier count as seen.
pub(crate) struct FirstSeen {
    seen: HashSet<String>,
}

impl FirstSeen {
    pub(crate) fn new(existing: &[String]) -> Self {
        FirstSeen {
            seen: existing.iter().cloned().collect(),
        }
    }

    /// Push `name` onto `list` unless it has been seen.
    pub(crate) fn add(&mut self, list: &mut Vec<String>, name: &str) {
        if !self.seen.contains(name) {
            self.seen.insert(name.to_string());
            list.push(name.to_string());
        }
    }
}

/// Index of the first occurrence of each name in `list`, the value `position` would give.
pub(crate) fn first_index(list: &[String]) -> HashMap<&str, usize> {
    let mut map = HashMap::with_capacity(list.len());
    for (i, name) in list.iter().enumerate() {
        map.entry(name.as_str()).or_insert(i);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_first_seen_order_and_existing_names() {
        let mut list = vec!["b".to_string()];
        let mut seen = FirstSeen::new(&list);
        for n in ["a", "b", "c", "a", "c", "d"] {
            seen.add(&mut list, n);
        }
        assert_eq!(list, ["b", "a", "c", "d"]);
    }

    #[test]
    fn first_index_keeps_the_first_of_repeated_names() {
        let list: Vec<String> = ["x", "y", "x"].iter().map(|s| s.to_string()).collect();
        let m = first_index(&list);
        assert_eq!((m["x"], m["y"], m.len()), (0, 1, 2));
    }
}
