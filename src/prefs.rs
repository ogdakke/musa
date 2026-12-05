//! What Musa remembers between launches: how each list is sorted, what is pinned, the page
//! that was open and where the window was. One small JSON file.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortKey {
    Title,
    Artist,
    Album,
    /// When the song's album joined the library. Its natural order is newest first.
    Added,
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
    Title,
    Artist,
    Year,
    /// Newest first. The default.
    #[default]
    Added,
}

/// Something pinned to the top of the sidebar. Apple's API doesn't share Music's pins, so
/// Musa keeps its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pin {
    Playlist(String),
    Album(String),
}

/// Light or dark. Musa follows the system unless the user picks one in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }

    pub fn scheme(self) -> rune::ColorScheme {
        match self {
            Appearance::System => rune::ColorScheme::System,
            Appearance::Light => rune::ColorScheme::Light,
            Appearance::Dark => rune::ColorScheme::Dark,
        }
    }
}

/// A screen's top-left and size, in the desktop's physical pixels.
pub type Screen = ((i32, i32), (u32, u32));

/// The window's frame, its screen, and whether it filled the screen, in the desktop's physical
/// pixels: Rune's [`rune::WindowPlacement`], minus what doesn't outlive a launch.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub position: (i32, i32),
    pub content_size: (u32, u32),
    pub scale: f64,
    pub maximized: bool,
    pub full_screen: bool,
    /// The screen the window was on: its position and size.
    pub display: Option<Screen>,
}

impl Frame {
    /// The frame to keep, unless the window is minimized: its frame then is the Dock's.
    pub fn of(placement: &rune::WindowPlacement) -> Option<Self> {
        (!placement.minimized).then_some(Self {
            position: placement.position,
            content_size: placement.content_size,
            scale: placement.scale,
            maximized: placement.maximized,
            full_screen: placement.full_screen,
            display: placement.display,
        })
    }

    pub fn placement(&self) -> rune::WindowPlacement {
        rune::WindowPlacement {
            position: self.position,
            content_size: self.content_size,
            scale: self.scale,
            maximized: self.maximized,
            full_screen: self.full_screen,
            display: self.display,
            ..Default::default()
        }
    }

    /// Whether the screen the window was on is still connected, where it was. A frame saved
    /// on a screen since unplugged or moved would open the window out of reach.
    pub fn screen_still_there(&self, screens: &[Screen]) -> bool {
        self.display
            .is_some_and(|display| screens.contains(&display))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Sort of each song list, by list: "songs", "search", "album", "playlist:<id>".
    pub sorts: HashMap<String, Sort>,
    pub album_sort: AlbumSort,
    /// In the order they were pinned.
    pub pins: Vec<Pin>,
    /// The list playback last started from, for "Show in". None after playing from search.
    pub playing_from: Option<crate::Nav>,
    /// The page on screen when Musa last ran. Launch reopens it.
    pub page: Option<crate::Nav>,
    /// How far down that page was scrolled, in points. Written on quit.
    pub page_scroll: f32,
    /// Whether the Playing Next panel showed.
    pub queue_open: bool,
    /// Where the window was. Kept up to date as it moves, written on quit.
    pub window: Option<Frame>,
    /// Light, dark, or the system's. Chosen in Settings.
    pub appearance: Appearance,
    /// When the library last synced with Apple Music, in seconds since 1970.
    pub synced_at: Option<u64>,
    /// The account's country, from its Apple Music storefront.
    pub storefront: Option<String>,
    /// The user disconnected Musa from Apple Music. Launch doesn't sync until they connect.
    pub disconnected: bool,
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

    /// These prefs, never written and opening on the default page. For screenshots, which
    /// must neither start where the user left off nor change where they did.
    pub fn detached(self) -> Self {
        Self {
            path: None,
            page: None,
            page_scroll: 0.0,
            queue_open: false,
            window: None,
            ..self
        }
    }

    /// The next sort after a click on a column: its natural order, then reversed, then the
    /// list's own order again. `current` is how the list is sorted now, saved or by default.
    pub fn cycle(&mut self, list: &str, key: SortKey, current: Option<Sort>) {
        match current {
            Some(Sort {
                key: now,
                descending: false,
            }) if now == key => {
                self.sorts.insert(
                    list.to_owned(),
                    Sort {
                        key,
                        descending: true,
                    },
                );
            }
            Some(Sort {
                key: now,
                descending: true,
            }) if now == key => {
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
        let Some((path, json)) = self.encoded() else {
            return;
        };
        let _ = rune::task::spawn("prefs", move || write(&path, &json, "part"));
    }

    /// Writes the file before returning. Only for quitting, when a task may not get to run.
    pub fn save_now(&self) {
        if let Some((path, json)) = self.encoded() {
            write(&path, &json, "quit.part");
        }
    }

    fn encoded(&self) -> Option<(PathBuf, Vec<u8>)> {
        let path = self.path.clone()?;
        let json = serde_json::to_vec_pretty(self).ok()?;
        Some((path, json))
    }
}

/// Writes `json` beside `path` and moves it into place, so a crash never leaves half a file.
/// `partial` is the extension of the file written first.
fn write(path: &std::path::Path, json: &[u8], partial: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let partial = path.with_extension(partial);
    if std::fs::write(&partial, json).is_ok() {
        let _ = std::fs::rename(&partial, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_cycles_up_down_and_back_to_the_lists_own_order() {
        let mut prefs = Prefs::in_memory();
        let click = |prefs: &mut Prefs, key| {
            let current = prefs.sorts.get("songs").copied();
            prefs.cycle("songs", key, current);
        };
        click(&mut prefs, SortKey::Artist);
        assert_eq!(
            prefs.sorts["songs"],
            Sort {
                key: SortKey::Artist,
                descending: false
            }
        );
        click(&mut prefs, SortKey::Artist);
        assert_eq!(
            prefs.sorts["songs"],
            Sort {
                key: SortKey::Artist,
                descending: true
            }
        );
        click(&mut prefs, SortKey::Artist);
        assert!(!prefs.sorts.contains_key("songs"));
        click(&mut prefs, SortKey::Artist);
        click(&mut prefs, SortKey::Time);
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
        prefs.cycle("playlist:p.1", SortKey::Album, None);
        prefs.album_sort = AlbumSort::Year;
        prefs.page = Some(crate::Nav::Playlist("p.1".into()));
        prefs.page_scroll = 320.0;
        prefs.queue_open = true;
        prefs.window = Frame::of(&rune::WindowPlacement {
            position: (-1200, 40),
            content_size: (2360, 1520),
            scale: 2.0,
            display: Some(((-2560, 0), (2560, 1440))),
            ..Default::default()
        });
        let read: Prefs = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert_eq!(read, prefs);
    }

    #[test]
    fn prefs_from_before_pages_were_kept_still_load() {
        let read: Prefs = serde_json::from_str(r#"{"album_sort":"Year"}"#).unwrap();
        assert_eq!(read.album_sort, AlbumSort::Year);
        assert_eq!(read.page, None);
        assert!(!read.queue_open);
    }

    #[test]
    fn detached_prefs_keep_sorts_but_open_on_the_default_page() {
        let mut prefs = Prefs::load(PathBuf::from("/nonexistent/prefs.json"));
        prefs.cycle("songs", SortKey::Artist, None);
        prefs.page = Some(crate::Nav::Albums);
        prefs.queue_open = true;
        let detached = prefs.detached();
        assert!(detached.sorts.contains_key("songs"));
        assert_eq!(detached.page, None);
        assert!(!detached.queue_open);
        assert_eq!(detached.path, None);
    }

    #[test]
    fn a_minimized_window_keeps_the_frame_it_had() {
        let minimized = rune::WindowPlacement {
            minimized: true,
            ..Default::default()
        };
        assert_eq!(Frame::of(&minimized), None);
    }

    #[test]
    fn a_frame_on_a_screen_since_unplugged_is_not_restored() {
        let side = ((-2560, 0), (2560, 1440));
        let main = ((0, 0), (3024, 1964));
        let frame = Frame::of(&rune::WindowPlacement {
            display: Some(side),
            ..Default::default()
        })
        .unwrap();
        assert!(frame.screen_still_there(&[main, side]));
        assert!(!frame.screen_still_there(&[main]));
    }
}
