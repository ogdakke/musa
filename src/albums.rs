//! Whole albums from Apple Music. An album page lists every track of the album, whether or
//! not the library holds it. The lists are kept in one file, so a page that was opened before,
//! or that a sync fetched ahead, draws from disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::home::Item;
use crate::model::Song;

/// Albums kept at most.
const MAX: usize = 6000;

/// One album as the catalogue has it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Full {
    /// The catalogue's album: id, name, artist and cover.
    pub item: Item,
    pub genre: String,
    pub release_date: String,
    /// Every track, in album order. Empty when the catalogue doesn't have the album, which
    /// is remembered so it isn't asked for again.
    pub tracks: Vec<Song>,
}

/// Whole albums by id. An album sits under its catalogue id, and under its library id when
/// it was fetched for a library album.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Albums {
    map: HashMap<String, Full>,
}

/// One writer at a time for the file.
static FILE: Mutex<()> = Mutex::new(());

impl Albums {
    pub fn default_path() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join("Library/Application Support/Musa/albums.json")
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

    /// The album under `id`, if it is here and the catalogue has it.
    pub fn get(&self, id: &str) -> Option<&Full> {
        self.map.get(id).filter(|full| !full.tracks.is_empty())
    }

    /// Whether `id` was fetched, found or not. A stub wasn't.
    pub fn knows(&self, id: &str) -> bool {
        self.map
            .get(id)
            .is_some_and(|full| full.item.id.is_empty() || !full.tracks.is_empty())
    }

    /// The album's name, artist and cover, known from a fetch or from a page that links to it.
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.map
            .get(id)
            .map(|full| &full.item)
            .filter(|item| !item.id.is_empty())
    }

    /// Remembers an album another page links to, so its own page has a header at once. Its
    /// tracks come when the page is opened. Not written to disk.
    pub fn stub(&mut self, item: &Item) {
        if !self.map.contains_key(&item.id) && self.map.len() < MAX {
            let full = Full {
                item: item.clone(),
                ..Full::default()
            };
            self.map.insert(item.id.clone(), full);
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Keeps `full` under `key` and under its catalogue id. When full, another album gives
    /// up its place.
    pub fn insert(&mut self, key: &str, full: Full) {
        while self.map.len() + 2 > MAX {
            let Some(old) = self.map.keys().next().cloned() else {
                break;
            };
            self.map.remove(&old);
        }
        if !full.item.id.is_empty() && full.item.id != key {
            self.map.insert(full.item.id.clone(), full.clone());
        }
        self.map.insert(key.to_owned(), full);
    }
}

/// Adds `entries` to the file at `path`. Blocking: call it off the UI thread.
pub fn store(path: &Path, entries: &[(String, Full)]) {
    let _guard = FILE.lock().unwrap_or_else(|poison| poison.into_inner());
    let mut albums = Albums::load(path);
    // Stubs live in memory only.
    albums
        .map
        .retain(|_, full| full.item.id.is_empty() || !full.tracks.is_empty());
    for (key, full) in entries {
        albums.insert(key, full.clone());
    }
    albums.save(path);
}

/// The tracks an album page lists: the whole album, with the library's own copy of a song
/// wherever the library has it. Library songs the catalogue's list lacks follow at the end.
pub fn merge(full: &Full, mine: &[&Song]) -> Vec<Song> {
    let mut used = vec![false; mine.len()];
    let mut tracks: Vec<Song> = Vec::with_capacity(full.tracks.len());
    for track in &full.tracks {
        let same = |song: &&Song| {
            (!song.catalog_id.is_empty() && song.catalog_id == track.id)
                || (song.disc_no.max(1) == track.disc_no.max(1)
                    && song.track_no == track.track_no
                    && song.name.eq_ignore_ascii_case(&track.name))
        };
        let found = (0..mine.len()).find(|&i| !used[i] && same(&mine[i]));
        tracks.push(match found {
            Some(i) => {
                used[i] = true;
                mine[i].clone()
            }
            None => track.clone(),
        });
    }
    tracks.extend(
        (0..mine.len())
            .filter(|&i| !used[i])
            .map(|i| mine[i].clone()),
    );
    tracks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, catalog: &str, name: &str, no: u32) -> Song {
        Song {
            id: id.to_owned(),
            catalog_id: catalog.to_owned(),
            name: name.to_owned(),
            track_no: no,
            ..Song::default()
        }
    }

    #[test]
    fn a_merged_album_has_every_track_and_the_librarys_copies() {
        let full = Full {
            tracks: vec![
                song("1", "1", "One", 1),
                song("2", "2", "Two", 2),
                song("3", "3", "Three", 3),
            ],
            ..Full::default()
        };
        let mine = [song("i.b", "2", "Two", 2), song("i.x", "", "Bonus", 9)];
        let refs: Vec<&Song> = mine.iter().collect();
        let ids: Vec<String> = merge(&full, &refs).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["1", "i.b", "3", "i.x"]);
    }

    #[test]
    fn an_album_the_catalogue_lacks_is_known_but_not_given() {
        let mut albums = Albums::default();
        albums.insert("l.1", Full::default());
        assert!(albums.knows("l.1"));
        assert!(albums.get("l.1").is_none());
    }
}
