//! Musa, a native Apple Music client. See PLAN.md.

pub mod api;
pub mod art;
pub mod library;
pub mod model;
pub mod musickit;
pub mod store;
pub mod sync;
pub mod theme;
pub mod view;

use std::path::PathBuf;
use std::sync::Arc;

use rune::{App, AppHandle, AppSpec, Chrome, ImageCache, TextEdit, Waker};

use art::Art;
use library::Library;
use model::Song;
use musickit::AuthStatus;

/// Where the app stands with the user's Apple Music account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Account {
    /// Not connected yet; holds what the system says about this app.
    Disconnected(AuthStatus),
    Connecting,
    Connected,
    Failed(String),
}

/// What the main pane shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nav {
    RecentlyAdded,
    Artists,
    Albums,
    Songs,
    /// Albums by one artist, by artist name.
    Artist(String),
    /// One album's tracks, by library album ID.
    Album(String),
    /// One playlist's tracks, by playlist ID.
    Playlist(String),
}

/// The tracks the main pane lists.
pub enum Tracks {
    /// Indices into the library's songs.
    Songs(Vec<u32>),
    /// A playlist's own track list, by playlist ID.
    Playlist(String),
}

pub struct State {
    pub account: Account,
    pub lib: Library,
    pub nav: Nav,
    pub search: TextEdit,
    pub tracks: Tracks,
    /// Album indices the grid shows.
    pub grid: Vec<u32>,
    /// Changes whenever `tracks` or `grid` do. Lists key their contents on it.
    pub rev: u64,
    /// The selected row of the track list, if any.
    pub selected: Option<usize>,
    pub art: Art,
    pub syncing: bool,
    pub sync_error: Option<String>,
    handle: AppHandle<State>,
}

impl State {
    fn new(boot: Boot, art_dir: PathBuf, handle: AppHandle<State>) -> Self {
        let Boot { lib, auth } = boot;
        let account = match auth {
            AuthStatus::Authorized => Account::Connected,
            status => Account::Disconnected(status),
        };
        let mut state = Self {
            account,
            lib,
            nav: Nav::RecentlyAdded,
            search: TextEdit::new(""),
            tracks: Tracks::Songs(Vec::new()),
            grid: Vec::new(),
            rev: 0,
            selected: None,
            art: Art::new(art_dir),
            syncing: false,
            sync_error: None,
            handle,
        };
        state.refresh();
        state
    }

    /// The search text, if the user is searching.
    pub fn query(&self) -> Option<&str> {
        let query = self.search.text.trim();
        (!query.is_empty()).then_some(query)
    }

    /// Opens `nav` and leaves search.
    pub fn go(&mut self, nav: Nav) {
        self.nav = nav;
        self.search = TextEdit::new("");
        self.refresh();
    }

    /// Recomputes what the main pane lists from the library, `nav` and the search text.
    pub fn refresh(&mut self) {
        let lib = &self.lib;
        let all = |n: usize| (0..n as u32).collect();
        self.tracks = match (self.query(), &self.nav) {
            (Some(query), _) => Tracks::Songs(lib.search(query)),
            (None, Nav::Songs) => Tracks::Songs(all(lib.songs.len())),
            (None, Nav::Album(id)) => Tracks::Songs(lib.album_songs(id).to_vec()),
            (None, Nav::Playlist(id)) => Tracks::Playlist(id.clone()),
            (None, _) => Tracks::Songs(Vec::new()),
        };
        self.grid = match &self.nav {
            Nav::Albums => all(lib.albums.len()),
            Nav::RecentlyAdded => lib.recent_albums.clone(),
            Nav::Artist(name) => lib.albums_by(name),
            _ => Vec::new(),
        };
        self.selected = None;
        self.rev += 1;
    }

    pub fn track_count(&self) -> usize {
        match &self.tracks {
            Tracks::Songs(indices) => indices.len(),
            Tracks::Playlist(id) => self.lib.playlist_tracks.get(id).map_or(0, Vec::len),
        }
    }

    pub fn track(&self, i: usize) -> Option<&Song> {
        match &self.tracks {
            Tracks::Songs(indices) => self.lib.songs.get(*indices.get(i)? as usize),
            Tracks::Playlist(id) => self.lib.playlist_tracks.get(id)?.get(i),
        }
    }

    /// Swaps in a freshly loaded library, keeping the user where they are.
    pub fn set_library(&mut self, lib: Library) {
        self.lib = lib;
        self.refresh();
    }

    /// Asks for consent if needed, then syncs. Also the retry after a failed sync. The dialog blocks, so this runs on a task thread.
    pub fn connect(&mut self) {
        if self.account == Account::Connecting {
            return;
        }
        self.account = Account::Connecting;
        self.sync_error = None;
        let handle = self.handle.clone();
        let spawned = rune::task::spawn("connect", move || {
            let account = match musickit::request_authorization() {
                Ok(AuthStatus::Authorized) => Account::Connected,
                Ok(status) => Account::Disconnected(status),
                Err(err) => Account::Failed(err),
            };
            let connected = account == Account::Connected;
            handle.update(move |s, _| s.account = account);
            if connected {
                start_sync(handle);
            }
        });
        if let Err(err) = spawned {
            self.account = Account::Failed(err.to_string());
        }
    }
}

fn setup(s: &mut State, waker: Waker) {
    let handle = s.handle.clone();
    let landed: art::Landed = Arc::new(move |key, path| {
        handle.update(move |s, _| {
            s.art.touch();
            s.art.land(key, path);
        });
    });
    s.art.start(ImageCache::new(waker), landed);
}

type Scene = (&'static str, fn(&mut State));

/// Named states for screenshots and benchmarks: `musa --snap out.png --scene songs`.
const SCENES: &[Scene] = &[
    ("songs", |s| s.go(Nav::Songs)),
    ("albums", |s| s.go(Nav::Albums)),
    ("artists", |s| s.go(Nav::Artists)),
    ("playlist", |s| {
        if let Some(id) = s.lib.playlists.first().map(|p| p.id.clone()) {
            s.go(Nav::Playlist(id));
        }
    }),
    ("album", |s| {
        if let Some(id) = s
            .lib
            .recent_albums
            .first()
            .map(|&i| s.lib.albums[i as usize].id.clone())
        {
            s.go(Nav::Album(id));
        }
    }),
    ("search", |s| {
        s.search = TextEdit::new("love");
        s.refresh();
    }),
];

/// What the app needs before its first frame. Gathered off the main thread: reading the cache
/// and asking MusicKit both take tens of milliseconds.
pub struct Boot {
    pub lib: Library,
    pub auth: AuthStatus,
}

/// The app, drawing `boot()`'s library. `boot` runs once, before the first frame.
pub fn app(boot: impl FnOnce() -> Boot + 'static, art_dir: PathBuf) -> App<State> {
    let spec = AppSpec {
        // The system font, as the design system asks: SF Pro on the Mac. Never bundled.
        families: (".AppleSystemUIFont, .SF NS, Helvetica Neue", "ui-monospace"),
        setup: Some(setup),
        scenes: SCENES,
        min_size: Some((720.0, 480.0)),
        ..AppSpec::new("Musa", (1180.0, 760.0), || unreachable!(), view::view)
    };
    let chrome = Chrome {
        full_size_content: true,
        traffic_lights: Some((14.0, 14.0)),
        drag_regions: true,
    };
    let app = App::new(spec).chrome(chrome);
    let handle = app.handle();
    app.init(move || State::new(boot(), art_dir, handle))
}

/// Refreshes the cache from Apple Music on a background thread and swaps the result in. Does
/// nothing unless the user has connected.
pub fn start_sync(handle: AppHandle<State>) {
    let _ = std::thread::Builder::new()
        .name("sync".into())
        .spawn(move || {
            if musickit::auth_status() != AuthStatus::Authorized {
                return;
            }
            handle.update(|s, _| s.syncing = true);
            let result = run_sync(&handle);
            handle.update(move |s, _| {
                s.syncing = false;
                s.sync_error = result.err().map(|e| e.to_string());
            });
        });
}

fn run_sync(handle: &AppHandle<State>) -> Result<(), sync::SyncError> {
    let client = api::Client::new();
    let mut store = store::Store::open(&sync::cache_path())?;
    let publish = |store: &store::Store| -> Result<(), sync::SyncError> {
        let lib = sync::load_library(store)?;
        handle.update(move |s, _| s.set_library(lib));
        Ok(())
    };
    sync::sync_library(&client, &mut store)?;
    publish(&store)?;
    let mut fetched = 0;
    sync::sync_playlist_tracks(&client, &mut store, |_| fetched += 1)?;
    if fetched > 0 {
        publish(&store)?;
    }
    Ok(())
}
