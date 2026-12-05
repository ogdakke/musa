//! What Musa remembers between launches: how each list is sorted. One small JSON file.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortKey {
    Title,
    Artist,
    Album,
    Time,
}

/// A song list's order. No sort means the list's own order: playlist order, track order, or the
/// library's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sort {
    pub key: SortKey,
    pub descending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AlbumSort {
    #[default]
    Title,
    Artist,
    Year,
    Added,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Sort of each song list, by list: "songs", "search", "album", "playlist:<id>".
    pub sorts: HashMap<String, Sort>,
    pub album_sort: AlbumSort,
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl Prefs {
    pub fn default_path() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join("Library/Application Support/Musa/prefs.json")
    }

    /// Reads `path`. A missing or unreadable file gives the defaults. Blocking.
    pub fn load(path: PathBuf) -> Self {
        let mut prefs: Prefs = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        prefs.path = Some(path);
        prefs
    }

    /// Prefs that are never written, for tests.
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// The next sort after a click on a column: ascending, then descending, then the list's own
    /// order again.
    pub fn cycle(&mut self, list: &str, key: SortKey) {
        match self.sorts.get(list).copied() {
            Some(Sort {
                key: current,
                descending: false,
            }) if current == key => {
                self.sorts.insert(
                    list.to_owned(),
                    Sort {
                        key,
                        descending: true,
                    },
                );
            }
            Some(Sort {
                key: current,
                descending: true,
            }) if current == key => {
                self.sorts.remove(list);
            }
            _ => {
                self.sorts.insert(
                    list.to_owned(),
                    Sort {
                        key,
                        descending: false,
                    },
                );
            }
        }
    }

    /// Writes the file on a task thread. The UI thread never touches the disk.
    pub fn save(&self) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let Ok(json) = serde_json::to_vec_pretty(self) else {
            return;
        };
        let _ = rune::task::spawn("prefs", move || {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let partial = path.with_extension("part");
            if std::fs::write(&partial, json).is_ok() {
                let _ = std::fs::rename(&partial, &path);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_cycles_up_down_and_back_to_the_lists_own_order() {
        let mut prefs = Prefs::in_memory();
        prefs.cycle("songs", SortKey::Artist);
        assert_eq!(
            prefs.sorts["songs"],
            Sort {
                key: SortKey::Artist,
                descending: false
            }
        );
        prefs.cycle("songs", SortKey::Artist);
        assert_eq!(
            prefs.sorts["songs"],
            Sort {
                key: SortKey::Artist,
                descending: true
            }
        );
        prefs.cycle("songs", SortKey::Artist);
        assert!(!prefs.sorts.contains_key("songs"));
        prefs.cycle("songs", SortKey::Artist);
        prefs.cycle("songs", SortKey::Time);
        assert_eq!(
            prefs.sorts["songs"],
            Sort {
                key: SortKey::Time,
                descending: false
            }
        );
    }

    #[test]
    fn prefs_survive_a_round_trip_through_json() {
        let mut prefs = Prefs::in_memory();
        prefs.cycle("playlist:p.1", SortKey::Album);
        prefs.album_sort = AlbumSort::Year;
        let read: Prefs = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert_eq!(read, prefs);
    }
}
