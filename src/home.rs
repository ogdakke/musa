//! Home: what Apple Music recommends to this account. The shelves and the tracks of every
//! album and playlist on them are kept in one file, so Home draws, opens and plays from disk
//! like the rest of the app. A sync replaces the shelves and fetches only tracks it lacks.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::api;
use crate::model::Song;

/// Albums and playlists a shelf shows at most.
pub const SHELF_ITEMS: usize = 12;
/// Track lists fetched at once.
const AT_ONCE: usize = 6;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Album,
    Playlist,
}

/// An album or a playlist from the Apple Music catalogue.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub kind: Kind,
    pub id: String,
    pub name: String,
    /// The artist of an album, the curator of a playlist.
    pub by: String,
    pub artwork: String,
}

/// A titled row of items, such as "New Releases for You".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub title: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub shelves: Vec<Shelf>,
    /// The tracks of each item on a shelf, by item id.
    pub tracks: HashMap<String, Vec<Song>>,
}

impl Home {
    pub fn default_path() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join("Library/Application Support/Musa/home.json")
    }

    /// Reads `path`. A missing or unreadable file gives an empty Home. Blocking.
    pub fn load(path: &std::path::Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Writes `path`. Blocking.
    pub fn save(&self, path: &std::path::Path) {
        let Ok(json) = serde_json::to_vec(self) else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Write beside the target and rename, so a half-written file is never read.
        let partial = path.with_extension("part");
        if std::fs::write(&partial, json).is_ok() {
            let _ = std::fs::rename(&partial, path);
        }
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.shelves
            .iter()
            .flat_map(|shelf| &shelf.items)
            .find(|item| item.id == id)
    }

    pub fn tracks_of(&self, id: &str) -> &[Song] {
        self.tracks.get(id).map_or(&[], Vec::as_slice)
    }
}

/// Today's shelves, with the tracks of everything on them. An album's tracks that `old`
/// already has are kept, so a second sync fetches only what is new. A playlist's are fetched
/// every time: Apple changes its playlists, some daily. The old list stands in if that fails. An item whose tracks can't be fetched stays on
/// its shelf with none, and is tried again next time.
pub fn refresh(client: &api::Client, old: Home) -> Result<Home, api::Error> {
    let shelves = client.recommendations()?;
    let mut old_tracks = old.tracks;
    let mut tracks: HashMap<String, Vec<Song>> = HashMap::new();
    let mut missing: Vec<&Item> = Vec::new();
    for item in shelves.iter().flat_map(|shelf| &shelf.items) {
        if tracks.contains_key(&item.id) || missing.iter().any(|m| m.id == item.id) {
            continue;
        }
        match old_tracks
            .get(&item.id)
            .filter(|songs| !songs.is_empty() && item.kind == Kind::Album)
        {
            Some(_) => {
                let songs = old_tracks.remove(&item.id).unwrap_or_default();
                tracks.insert(item.id.clone(), songs);
            }
            None => missing.push(item),
        }
    }
    for batch in missing.chunks(AT_ONCE) {
        let fetched: Vec<(String, Vec<Song>)> = std::thread::scope(|scope| {
            let jobs: Vec<_> = batch
                .iter()
                .map(|item| scope.spawn(|| client.catalog_tracks(item.kind, &item.id)))
                .collect();
            batch
                .iter()
                .zip(jobs)
                .filter_map(|(item, job)| Some((item.id.clone(), job.join().ok()?.ok()?)))
                .collect()
        });
        tracks.extend(fetched);
    }
    // What couldn't be fetched keeps the list it had.
    for item in missing {
        if !tracks.contains_key(&item.id)
            && let Some(songs) = old_tracks.remove(&item.id)
        {
            tracks.insert(item.id.clone(), songs);
        }
    }
    Ok(Home { shelves, tracks })
}
