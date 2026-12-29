//! Missions that take goods another mission gives. The game does not say so,
//! so the player does: which mission the goods come from, how many one run of
//! it gives and how many one turn-in takes. Mission runs and the session plan
//! then count the time and pay of those runs too. Nothing here reaches the game.
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use crate::keep::{Mutex, MutexGuard};
use std::{
    collections::BTreeMap,
};

/// More links than this are a mistake.
const MOST: usize = 200;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    /// The title of the mission the goods come from.
    pub from: String,
    /// How many one run of it gives.
    pub gives: u32,
    /// How many one turn-in takes.
    pub needs: u32,
}
#[derive(Clone, Serialize, Deserialize)]
struct Book {
    /// By the title of the mission that takes the goods.
    #[serde(default)]
    links: BTreeMap<String, Link>,
}
/// Without a record yet, the pair the player named first.
impl Default for Book {
    fn default() -> Self {
        let link = Link { from: "Retake Boarded Vessel".into(), gives: 3, needs: 5 };
        Self { links: BTreeMap::from([("Living Vanduul Sample".into(), link)]) }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    title: String,
    /// None takes the link away.
    link: Option<Link>,
}
pub struct Links {
    path: Option<String>,
    book: Mutex<Book>,
}
impl Links {
    pub fn open(mock: bool) -> Self {
        Self::at((!mock).then(|| ".local/links-live.json".to_owned()))
    }
    fn at(path: Option<String>) -> Self {
        let book = path.as_ref().map(crate::store::get).unwrap_or_default();
        Self { path, book: Mutex::new(book) }
    }
    fn lock(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap()
    }
    pub fn all(&self) -> BTreeMap<String, Link> {
        self.lock().links.clone()
    }
    pub fn edit(&self, edit: Edit) -> Result<(), StatusCode> {
        let mut book = self.lock();
        let mut next = book.clone();
        if let Some(link) = edit.link {
            let named = |t: &str| !t.trim().is_empty() && t.len() <= 200;
            let count = |n: u32| (1..=1000).contains(&n);
            if !named(&edit.title) || !named(&link.from) || !count(link.gives) || !count(link.needs) {
                return Err(StatusCode::BAD_REQUEST);
            }
            // One step only: a mission that gives goods takes none itself.
            if edit.title == link.from
                || next.links.contains_key(&link.from)
                || next.links.values().any(|l| l.from == edit.title)
            {
                return Err(StatusCode::CONFLICT);
            }
            next.links.insert(edit.title, link);
            if next.links.len() > MOST {
                return Err(StatusCode::BAD_REQUEST);
            }
        } else {
            next.links.remove(&edit.title);
        }
        if let Some(path) = &self.path {
            let text = serde_json::to_vec(&next).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            crate::store::put(path, text).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        *book = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn set(title: &str, from: &str, gives: u32, needs: u32) -> Edit {
        Edit { title: title.into(), link: Some(Link { from: from.into(), gives, needs }) }
    }
    #[test]
    fn a_link_is_one_step_and_stays_gone() {
        let dir = std::env::temp_dir().join(format!("dogleg-links-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = Some(dir.join("links.json").to_string_lossy().into_owned());
        let links = Links::at(path.clone());
        let first = Link { from: "Retake Boarded Vessel".into(), gives: 3, needs: 5 };
        assert_eq!(links.all(), BTreeMap::from([("Living Vanduul Sample".to_owned(), first)]));
        assert_eq!(links.edit(set("A", "A", 1, 1)), Err(StatusCode::CONFLICT));
        assert_eq!(links.edit(set("A", "Living Vanduul Sample", 1, 1)), Err(StatusCode::CONFLICT));
        assert_eq!(links.edit(set("Retake Boarded Vessel", "A", 1, 1)), Err(StatusCode::CONFLICT));
        assert_eq!(links.edit(set("A", "B", 0, 1)), Err(StatusCode::BAD_REQUEST));
        assert_eq!(links.edit(set(" ", "B", 1, 1)), Err(StatusCode::BAD_REQUEST));
        links.edit(set("A", "Retake Boarded Vessel", 2, 7)).unwrap();
        links.edit(Edit { title: "Living Vanduul Sample".into(), link: None }).unwrap();
        // The first pair does not come back on the next start.
        let again = Links::at(path).all();
        assert_eq!(again.keys().collect::<Vec<_>>(), ["A"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
