//! Artist pages from Apple Music: the picture, top songs, the latest release, albums and
//! singles. Kept in one file by artist name, so a page seen before, or fetched ahead by a
//! sync, draws from disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::home::Item;
use crate::model::Song;

/// Artists kept at most.
const MAX: usize = 4000;

/// How old an artist page gets before opening it fetches it again: a day. New releases show
/// up on the page by the next day.
const REFRESH_AFTER: u64 = 24 * 60 * 60;

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// An album, single or EP on an artist page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Release {
    pub item: Item,
    pub release_date: String,
    pub tracks: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    /// The catalogue's artist id. Empty when the catalogue doesn't have the artist, which is
    /// remembered so it isn't asked for again.
    pub id: String,
    pub name: String,
    pub artwork: String,
    pub top: Vec<Song>,
    pub latest: Option<Release>,
    pub albums: Vec<Release>,
    pub singles: Vec<Release>,
    /// When the page was fetched, in seconds since 1970. 0 for pages saved before this was
    /// kept, which count as old.
    pub fetched: u64,
}

impl Page {
    /// Everything on the page that opens as an album.
    pub fn releases(&self) -> impl Iterator<Item = &Release> {
        self.latest.iter().chain(&self.albums).chain(&self.singles)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Artists {
    map: HashMap<String, Page>,
}

static FILE: Mutex<()> = Mutex::new(());

fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

impl Artists {
    pub fn default_path() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join("Library/Application Support/Musa/artists.json")
    }

    /// Reads `path`. A missing or unreadable file gives none. Blocking.
    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self, path: &Path) {
        let Ok(json) = serde_json::to_vec(self) else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let partial = path.with_extension("part");
        if std::fs::write(&partial, json).is_ok() {
            let _ = std::fs::rename(&partial, path);
        }
    }

    /// The page of the artist called `name`, if it is here and the catalogue has them.
    pub fn get(&self, name: &str) -> Option<&Page> {
        self.map.get(&key(name)).filter(|page| !page.id.is_empty())
    }

    /// Whether `name` was fetched, found or not.
    pub fn knows(&self, name: &str) -> bool {
        self.map.contains_key(&key(name))
    }

    /// Whether the page, or the word that Apple has no such artist, was fetched within
    /// `REFRESH_AFTER`. An older one still shows, and is fetched again when opened.
    pub fn fresh(&self, name: &str) -> bool {
        self.map
            .get(&key(name))
            .is_some_and(|page| now().saturating_sub(page.fetched) < REFRESH_AFTER)
    }

    /// Keeps a page just fetched.
    pub fn insert(&mut self, name: &str, mut page: Page) {
        if page.fetched == 0 {
            page.fetched = now();
        }
        while self.map.len() >= MAX {
            let Some(old) = self.map.keys().next().cloned() else {
                break;
            };
            self.map.remove(&old);
        }
        self.map.insert(key(name), page);
    }
}

/// Adds `entries` to the file at `path`. Blocking: call it off the UI thread.
pub fn store(path: &Path, entries: &[(String, Page)]) {
    let _guard = FILE.lock().unwrap_or_else(|poison| poison.into_inner());
    let mut artists = Artists::load(path);
    for (name, page) in entries {
        artists.insert(name, page.clone());
    }
    artists.save(path);
}

/// The top songs on screen, kept in the order they were drawn. A longer list, all of them
/// after the artist page's ten, adds its other songs after them. Apple's ranking moves from
/// one fetch to the next, and a list shouldn't reshuffle under the pointer. Apple's order
/// shows the next time Musa opens.
pub fn keep_order(shown: &[Song], fresh: Vec<Song>) -> Vec<Song> {
    if fresh.len() <= shown.len() {
        return shown.to_vec();
    }
    let id = |song: &Song| {
        if song.catalog_id.is_empty() {
            song.id.clone()
        } else {
            song.catalog_id.clone()
        }
    };
    let seen: std::collections::HashSet<String> = shown.iter().map(id).collect();
    let mut top = shown.to_vec();
    top.extend(fresh.into_iter().filter(|song| !seen.contains(&id(song))));
    top
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Song {
        Song {
            id: id.into(),
            catalog_id: id.into(),
            ..Song::default()
        }
    }

    #[test]
    fn top_songs_on_screen_keep_their_order() {
        let shown = [song("a"), song("b"), song("c")];
        let fresh = vec![song("c"), song("d"), song("a"), song("b"), song("e")];
        let ids: Vec<String> = keep_order(&shown, fresh)
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(ids, ["a", "b", "c", "d", "e"]);
        // A refetch of the same length changes nothing on screen.
        let same = keep_order(&shown, vec![song("c"), song("x"), song("a")]);
        assert_eq!(same, shown);
    }

    #[test]
    fn an_artist_is_found_whatever_the_case_of_the_name() {
        let mut artists = Artists::default();
        let page = Page {
            id: "1".into(),
            ..Page::default()
        };
        artists.insert("Yana", page);
        assert!(artists.get(" yana ").is_some());
        artists.insert("Nobody", Page::default());
        assert!(artists.knows("nobody") && artists.get("nobody").is_none());
    }
}
