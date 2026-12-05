//! Musa, a native Apple Music client. See PLAN.md.

pub mod api;
pub mod art;
pub mod home;
pub mod library;
pub mod menus;
pub mod model;
pub mod musickit;
pub mod player;
pub mod prefs;
pub mod queue;
pub mod store;
pub mod sync;
pub mod theme;
pub mod view;

use std::path::PathBuf;
use std::sync::Arc;

use rune::{App, AppHandle, AppSpec, Chrome, ImageCache, Key, KeyEvent, TextEdit, Tx, Waker};

use art::Art;
use library::Library;
use model::Song;
use musickit::AuthStatus;
use player::Player;
use prefs::{AlbumSort, Pin, Prefs, Sort, SortKey};
use queue::Section;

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
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Nav {
    /// Apple Music's recommendations.
    Home,
    /// An album or a playlist from Home, by catalogue id.
    Remote(String),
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
    /// Every playlist, as a grid.
    Playlists,
}

/// The tracks the main pane lists, filtered and sorted.
pub enum Tracks {
    /// Indices into the library's songs.
    Songs(Vec<u32>),
    /// Indices into one playlist's own track list.
    Playlist { id: String, order: Vec<u32> },
    /// Indices into the tracks of an album or playlist from Home.
    Remote { id: String, order: Vec<u32> },
}

/// What a right-click menu acts on.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// A row of the track list on screen.
    Track(usize),
    /// A search result from the Apple Music catalogue.
    Catalog(usize),
    /// A playlist, by id.
    Playlist(String),
    /// An album or a playlist from Home, by catalogue id.
    Remote(String),
    /// An album, by id.
    Album(String),
    /// The song that is playing.
    Playing,
}

/// One row of the queue panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum QueueRow {
    Head(QueueHead),
    Current,
    Entry(Section, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueHead {
    NowPlaying,
    Next,
    Later,
    History,
}

pub struct State {
    pub account: Account,
    pub lib: Library,
    pub home: home::Home,
    pub nav: Nav,
    pub search: TextEdit,
    /// Narrows the list on screen. Cleared on leaving the view.
    pub filter: TextEdit,
    pub tracks: Tracks,
    /// Album indices the grid shows.
    pub grid: Vec<u32>,
    /// Artist indices the Artists view shows.
    pub artist_rows: Vec<u32>,
    pub prefs: Prefs,
    /// Changes whenever `tracks` or `grid` do. Lists key their contents on it.
    pub rev: u64,
    /// Bumped when the pane shows something else, so its scroll starts at the top. Filtering
    /// and sorting keep the pane, and with it the filter field's focus.
    pub page: u64,
    /// The selected row of the track list, if any.
    pub selected: Option<usize>,
    pub player: Player,
    /// Whether the queue panel shows.
    pub queue_open: bool,
    /// The open right-click menu and where it opened.
    /// Songs from the Apple Music catalogue that match the search, and the search they are for.
    pub catalog: Vec<Song>,
    pub catalog_term: String,
    /// The newest search asked of the catalogue. Older answers are dropped.
    search_seq: Arc<std::sync::atomic::AtomicU64>,
    /// Whether the app can reach Apple Music. Off in tests and outside the bundle.
    pub online: bool,
    /// Whether the sidebar was used last, so the arrow keys move through it.
    pub side_active: bool,
    /// Where the scrubber is while it is dragged, in seconds.
    pub scrub: Option<f32>,
    /// Counts up while a song plays. The now-playing bars take their heights from it.
    pub beat: u64,
    /// Whether the track list was the last thing used. Its selection is red while it is and
    /// grey once the user is somewhere else.
    pub list_active: bool,
    /// Drag state of the Up Next list.
    pub sortable: rune_kit::SortableState,
    pub art: Art,
    pub syncing: bool,
    pub sync_error: Option<String>,
    handle: AppHandle<State>,
}

impl State {
    fn new(boot: Boot, art_dir: PathBuf, handle: AppHandle<State>) -> Self {
        let Boot {
            lib,
            auth,
            prefs,
            player,
            home,
        } = boot;
        let account = match auth {
            AuthStatus::Authorized => Account::Connected,
            status => Account::Disconnected(status),
        };
        let mut state = Self {
            account,
            lib,
            home,
            nav: Nav::RecentlyAdded,
            search: TextEdit::new(""),
            filter: TextEdit::new(""),
            tracks: Tracks::Songs(Vec::new()),
            grid: Vec::new(),
            artist_rows: Vec::new(),
            prefs,
            rev: 0,
            page: 0,
            selected: None,
            player,
            queue_open: false,
            catalog: Vec::new(),
            catalog_term: String::new(),
            search_seq: Arc::default(),
            online: false,
            side_active: false,
            scrub: None,
            beat: 0,
            list_active: false,
            sortable: rune_kit::SortableState::default(),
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

    /// Opens `nav`, leaving search and any filter.
    pub fn go(&mut self, nav: Nav) {
        self.nav = nav;
        self.search = TextEdit::new("");
        self.catalog.clear();
        self.catalog_term.clear();
        self.filter = TextEdit::new("");
        self.page += 1;
        self.list_active = false;
        self.side_active = false;
        self.refresh();
    }

    /// The name the track list on screen keeps its sort under.
    pub fn list_key(&self) -> String {
        match (self.query(), &self.nav) {
            (Some(_), _) => "search".to_owned(),
            (None, Nav::Playlist(id)) => format!("playlist:{id}"),
            (None, Nav::Album(_)) => "album".to_owned(),
            (None, Nav::Remote(_)) => "remote".to_owned(),
            (None, _) => "songs".to_owned(),
        }
    }

    /// How the track list on screen is sorted, if it isn't in its own order.
    pub fn sort(&self) -> Option<Sort> {
        let list = self.list_key();
        let newest_first = Sort {
            key: SortKey::Added,
            descending: false,
        };
        self.prefs
            .sorts
            .get(&list)
            .copied()
            // Songs and playlists open newest first. An album keeps its track order.
            .or((list == "songs" || list.starts_with("playlist:")).then_some(newest_first))
    }

    /// Sorts the track list by `key` in its natural order. From the sort menu.
    pub fn set_sort(&mut self, key: SortKey) {
        let list = self.list_key();
        self.prefs.sorts.insert(
            list,
            Sort {
                key,
                descending: false,
            },
        );
        self.prefs.save();
        self.page += 1;
        self.refresh();
    }

    /// Flips the track list's order. An album page in track order has nothing to flip.
    pub fn reverse_sort(&mut self) {
        let Some(sort) = self.sort() else { return };
        let list = self.list_key();
        self.prefs.sorts.insert(
            list,
            Sort {
                descending: !sort.descending,
                ..sort
            },
        );
        self.prefs.save();
        self.page += 1;
        self.refresh();
    }

    /// Plays the track list from the top, shuffled or not.
    pub fn play_all(&mut self, shuffle: bool) {
        self.player.queue.shuffle = shuffle;
        self.play_track(0);
    }

    /// A click on a column heading: sorts by it, flips it, then goes back to the list's order.
    pub fn sort_by(&mut self, key: SortKey) {
        let list = self.list_key();
        let current = self.sort();
        self.prefs.cycle(&list, key, current);
        self.prefs.save();
        // A new order starts at the top.
        self.page += 1;
        self.refresh();
    }

    pub fn sort_albums(&mut self, sort: AlbumSort) {
        self.prefs.album_sort = sort;
        self.prefs.save();
        // A new order starts at the top.
        self.page += 1;
        self.refresh();
    }

    /// Recomputes what the main pane lists from the library, `nav`, the search and filter text
    /// and the saved sort.
    pub fn refresh(&mut self) {
        let lib = &self.lib;
        let all = |n: usize| (0..n as u32).collect::<Vec<u32>>();
        let words = library::words(&self.filter.text);
        let sort = self.sort();
        let songs = |mut indices: Vec<u32>| {
            lib.filter(&mut indices, &words);
            if let Some(sort) = sort {
                lib.sort(&mut indices, sort);
            }
            Tracks::Songs(indices)
        };
        self.tracks = match (self.query(), &self.nav) {
            (Some(query), _) => songs(lib.search(query)),
            (None, Nav::Songs) => songs(all(lib.songs.len())),
            (None, Nav::Album(id)) => songs(lib.album_songs(id).to_vec()),
            (None, Nav::Playlist(id)) => {
                let tracks = lib.playlist_tracks.get(id).map_or(&[][..], Vec::as_slice);
                let mut order = all(tracks.len());
                order.retain(|&i| library::song_matches(&tracks[i as usize], &words));
                if let Some(sort) = sort {
                    library::sort_tracks(&mut order, tracks, sort);
                }
                Tracks::Playlist {
                    id: id.clone(),
                    order,
                }
            }
            (None, Nav::Remote(id)) => {
                let tracks = self.home.tracks_of(id);
                let mut order = all(tracks.len());
                order.retain(|&i| library::song_matches(&tracks[i as usize], &words));
                if let Some(sort) = sort {
                    library::sort_tracks(&mut order, tracks, sort);
                }
                Tracks::Remote {
                    id: id.clone(),
                    order,
                }
            }
            (None, _) => Tracks::Songs(Vec::new()),
        };
        let albums = |mut indices: Vec<u32>, sort: Option<AlbumSort>| {
            lib.arrange_albums(&mut indices, &words, sort);
            indices
        };
        self.grid = match &self.nav {
            Nav::Albums => albums(all(lib.albums.len()), Some(self.prefs.album_sort)),
            Nav::RecentlyAdded => albums(lib.recent_albums.clone(), None),
            Nav::Artist(name) => albums(lib.albums_by(name), Some(self.prefs.album_sort)),
            _ => Vec::new(),
        };
        self.artist_rows = match self.nav {
            Nav::Artists => lib.filter_artists(&words),
            // The grid of playlists shares the list.
            Nav::Playlists => lib.filter_playlists(&words),
            _ => Vec::new(),
        };
        self.selected = None;
        self.rev += 1;
    }

    pub fn track_count(&self) -> usize {
        match &self.tracks {
            Tracks::Songs(indices) => indices.len(),
            Tracks::Playlist { order, .. } | Tracks::Remote { order, .. } => order.len(),
        }
    }

    /// The day track `i` on screen was added. Empty for playlist tracks.
    pub fn track_added(&self, i: usize) -> &str {
        match &self.tracks {
            Tracks::Songs(indices) => indices.get(i).map_or("", |&song| self.lib.song_added(song)),
            // Apple gives no date for a playlist track.
            Tracks::Playlist { .. } | Tracks::Remote { .. } => "",
        }
    }

    pub fn track(&self, i: usize) -> Option<&Song> {
        match &self.tracks {
            Tracks::Songs(indices) => self.lib.songs.get(*indices.get(i)? as usize),
            Tracks::Playlist { id, order } => self
                .lib
                .playlist_tracks
                .get(id)?
                .get(*order.get(i)? as usize),
            Tracks::Remote { id, order } => self.home.tracks_of(id).get(*order.get(i)? as usize),
        }
    }

    /// The songs a menu or a double-click acts on.
    pub(crate) fn songs_of(&self, target: &Target) -> Vec<Song> {
        match target {
            Target::Track(i) => self.track(*i).cloned().into_iter().collect(),
            Target::Catalog(i) => self.catalog.get(*i).cloned().into_iter().collect(),
            Target::Remote(id) => self.home.tracks_of(id).to_vec(),
            Target::Playing => self.player.current().cloned().into_iter().collect(),
            Target::Playlist(id) => self
                .lib
                .playlist_tracks
                .get(id)
                .cloned()
                .unwrap_or_default(),
            Target::Album(id) => self
                .lib
                .album_songs(id)
                .iter()
                .filter_map(|&i| self.lib.songs.get(i as usize))
                .cloned()
                .collect(),
        }
    }

    /// Plays row `i` of the track list and lines up the rows after it, up to the queue's cap.
    pub fn play_track(&mut self, i: usize) {
        let count = self.track_count();
        if i >= count {
            return;
        }
        // A short list goes in whole, so shuffle and Repeat All cover all of it.
        let (from, start) = if count <= queue::LIST_CAP {
            (0, i)
        } else {
            (i, 0)
        };
        let songs: Vec<Song> = (from..count.min(from + queue::LIST_CAP))
            .filter_map(|n| self.track(n))
            .cloned()
            .collect();
        let source = match &self.nav {
            _ if self.query().is_some() => "Search".to_owned(),
            Nav::Album(id) => self
                .lib
                .album(id)
                .map(|album| album.name.clone())
                .unwrap_or_default(),
            Nav::Playlist(id) => self
                .lib
                .playlist(id)
                .map(|list| list.name.clone())
                .unwrap_or_default(),
            Nav::Remote(id) => self
                .home
                .item(id)
                .map(|item| item.name.clone())
                .unwrap_or_default(),
            _ => view::page_title(self),
        };
        // Search results come and go, so there is nothing to show the song in later.
        self.set_playing_from(self.query().is_none().then(|| self.nav.clone()));
        self.player.play_list(songs, start, source);
    }

    /// Remembers the list playback started from, for "Show in".
    fn set_playing_from(&mut self, nav: Option<Nav>) {
        if self.prefs.playing_from != nav {
            self.prefs.playing_from = nav;
            self.prefs.save();
        }
    }

    /// The list the playing song came from, if it can still be shown.
    pub fn playing_from(&self) -> Option<&Nav> {
        self.player.current()?;
        self.prefs.playing_from.as_ref().filter(|nav| match nav {
            Nav::Album(id) => self.lib.album(id).is_some(),
            Nav::Playlist(id) => self.lib.playlist(id).is_some(),
            Nav::Remote(id) => self.home.item(id).is_some(),
            _ => true,
        })
    }

    /// "Show in": opens the list the playing song came from, with the song selected and in
    /// view.
    pub fn show_playing(&mut self, tx: &mut Tx) {
        let (Some(nav), Some(id)) = (
            self.playing_from().cloned(),
            self.player.current().map(|song| song.id.clone()),
        ) else {
            return;
        };
        self.go(nav);
        let row =
            (0..self.track_count()).find(|&i| self.track(i).is_some_and(|song| song.id == id));
        if let Some(row) = row {
            self.selected = Some(row);
            self.list_active = true;
            tx.scroll_into_view(format!("track-{row}"));
        }
    }

    /// Plays what a menu was opened on.
    pub fn play(&mut self, target: &Target) {
        match target {
            Target::Track(_) | Target::Playing => {}
            Target::Catalog(_) => self.set_playing_from(None),
            Target::Album(id) => self.set_playing_from(Some(Nav::Album(id.clone()))),
            Target::Playlist(id) => self.set_playing_from(Some(Nav::Playlist(id.clone()))),
            Target::Remote(id) => self.set_playing_from(Some(Nav::Remote(id.clone()))),
        }
        match target {
            Target::Playing => {}
            Target::Track(i) => self.play_track(*i),
            Target::Catalog(i) => self
                .player
                .play_list(self.catalog.clone(), *i, "Apple Music"),
            Target::Remote(id) => {
                let name = self
                    .home
                    .item(id)
                    .map(|item| item.name.clone())
                    .unwrap_or_default();
                self.player.play_list(self.songs_of(target), 0, name);
            }
            Target::Playlist(id) => {
                let name = self
                    .lib
                    .playlist(id)
                    .map(|list| list.name.clone())
                    .unwrap_or_default();
                self.player.play_list(self.songs_of(target), 0, name);
            }
            Target::Album(id) => {
                let name = self
                    .lib
                    .album(id)
                    .map(|album| album.name.clone())
                    .unwrap_or_default();
                self.player.play_list(self.songs_of(target), 0, name);
            }
        }
    }

    pub fn play_next(&mut self, target: &Target) {
        self.player.play_next(self.songs_of(target));
    }

    pub fn play_last(&mut self, target: &Target) {
        self.player.play_last(self.songs_of(target));
    }

    /// What pinning `target` would pin. Songs can't be pinned.
    pub fn pin_of(target: &Target) -> Option<Pin> {
        match target {
            Target::Album(id) => Some(Pin::Album(id.clone())),
            Target::Playlist(id) => Some(Pin::Playlist(id.clone())),
            Target::Track(_) | Target::Catalog(_) | Target::Remote(_) | Target::Playing => None,
        }
    }

    pub fn is_pinned(&self, target: &Target) -> bool {
        Self::pin_of(target).is_some_and(|pin| self.prefs.pins.contains(&pin))
    }

    /// Pins `target` to the sidebar, or unpins it.
    pub fn toggle_pin(&mut self, target: &Target) {
        let Some(pin) = Self::pin_of(target) else {
            return;
        };
        match self.prefs.pins.iter().position(|held| *held == pin) {
            Some(at) => drop(self.prefs.pins.remove(at)),
            None => self.prefs.pins.push(pin),
        }
        self.prefs.save();
    }

    /// Every sidebar row's view, top to bottom: pins, the library, then playlists.
    pub fn side_order(&self) -> Vec<Nav> {
        let pins = self.prefs.pins.iter().filter_map(|pin| match pin {
            Pin::Playlist(id) => self.lib.playlist(id).map(|_| Nav::Playlist(id.clone())),
            Pin::Album(id) => self.lib.album(id).map(|_| Nav::Album(id.clone())),
        });
        let pins = std::iter::once(Nav::Home).chain(pins);
        let library = [
            Nav::RecentlyAdded,
            Nav::Artists,
            Nav::Albums,
            Nav::Songs,
            Nav::Playlists,
        ];
        let playlists = self
            .lib
            .playlists
            .iter()
            .map(|list| Nav::Playlist(list.id.clone()));
        pins.chain(library).chain(playlists).collect()
    }

    /// Moves the sidebar selection up or down a row and shows that view.
    fn side_step(&mut self, by: isize) {
        let order = self.side_order();
        let at = order.iter().position(|nav| *nav == self.nav);
        let to = match at {
            Some(at) => at
                .saturating_add_signed(by)
                .min(order.len().saturating_sub(1)),
            None => 0,
        };
        if let Some(nav) = order.get(to).filter(|nav| **nav != self.nav) {
            self.go(nav.clone());
            self.side_active = true;
        }
    }

    /// The search text changed: the library answers at once, the catalogue a moment later.
    pub fn search_changed(&mut self) {
        use std::sync::atomic::Ordering;
        self.filter = TextEdit::new("");
        self.page += 1;
        self.list_active = false;
        self.refresh();
        let seq = self.search_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let Some(term) = self.query().map(str::to_owned) else {
            self.catalog.clear();
            self.catalog_term.clear();
            return;
        };
        if !self.online || term == self.catalog_term {
            return;
        }
        let (latest, handle) = (self.search_seq.clone(), self.handle.clone());
        let _ = rune::task::spawn("search", move || {
            // Wait out fast typing, then ask only if this is still the newest search.
            std::thread::sleep(std::time::Duration::from_millis(180));
            if latest.load(Ordering::Relaxed) != seq {
                return;
            }
            let songs = catalog_client().catalog_songs(&term).unwrap_or_default();
            handle.update(move |s, _| {
                if latest.load(Ordering::Relaxed) == seq {
                    s.catalog = songs;
                    s.catalog_term = term;
                }
            });
        });
    }

    /// Space: play or pause, or start the list on screen when nothing is queued.
    pub fn play_pause(&mut self) {
        if self.player.queue.current.is_some() {
            self.player.toggle();
        } else if self.track_count() > 0 {
            self.play_track(self.selected.unwrap_or(0));
        }
    }

    /// How many rows the long part of the queue panel has: the rest of the list and history,
    /// each under a heading. Now Playing and Up Next are drawn above it.
    pub fn queue_rows(&self) -> usize {
        let queue = &self.player.queue;
        let section = |len: usize| if len == 0 { 0 } else { len + 1 };
        section(queue.later.len()) + section(queue.history.len())
    }

    /// Row `i` of the long part of the queue panel: the rest of the list, then history with
    /// the latest first.
    pub fn queue_row(&self, mut i: usize) -> Option<QueueRow> {
        let queue = &self.player.queue;
        let sections = [
            (QueueHead::Later, queue.later.len()),
            (QueueHead::History, queue.history.len()),
        ];
        for (head, len) in sections {
            if len == 0 {
                continue;
            }
            if i == 0 {
                return Some(QueueRow::Head(head));
            }
            i -= 1;
            if i < len {
                return Some(match head {
                    QueueHead::NowPlaying => QueueRow::Current,
                    QueueHead::Next => QueueRow::Entry(Section::Next, i),
                    QueueHead::Later => QueueRow::Entry(Section::Later, i),
                    QueueHead::History => QueueRow::Entry(Section::History, len - 1 - i),
                });
            }
            i -= len;
        }
        None
    }

    /// Moves the selection in the track list by `by` rows and keeps it on screen.
    fn select_by(&mut self, by: isize, tx: &mut Tx) {
        let count = self.track_count();
        if count == 0 {
            return;
        }
        let row = match self.selected {
            Some(i) => i.saturating_add_signed(by).min(count - 1),
            None if by > 0 => 0,
            None => count - 1,
        };
        self.selected = Some(row);
        self.list_active = true;
        tx.instant();
        tx.scroll_into_view(format!("track-{row}"));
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
    let landed: art::Landed = Arc::new(move |key, path, downloaded| {
        handle.update(move |s, _| {
            s.art.touch();
            s.art.land(key, path, downloaded);
        });
    });
    s.art.start(ImageCache::new(waker), landed);
}

type Scene = (&'static str, fn(&mut State));

/// Named states for screenshots and benchmarks: `musa --snap out.png --scene songs`.
const SCENES: &[Scene] = &[
    ("home", |s| s.go(Nav::Home)),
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
    ("playing", |s| {
        s.go(Nav::Songs);
        s.play_track(2);
        s.play_last(&Target::Track(7));
        s.play_last(&Target::Track(9));
        s.player.next();
        s.queue_open = true;
    }),
    ("playlists", |s| s.go(Nav::Playlists)),
    ("search", |s| {
        s.search = TextEdit::new("love");
        s.refresh();
    }),
];

/// How often the now-playing bars change, a second.
const BEATS: f64 = 6.0;

/// Runs each frame the app is awake. Keeps frames coming while a cover fades in, and moves the
/// now-playing bars while a song plays. Asleep otherwise.
fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if s.art.fading() {
        tx.wake_after(std::time::Duration::ZERO);
        changed = true;
    }
    if s.player.playing() {
        tx.wake_after(std::time::Duration::from_secs_f64(1.0 / BEATS));
        let beat = (now * BEATS) as u64;
        changed |= beat != s.beat;
        s.beat = beat;
    }
    changed
}

/// Keys nothing else took: a text field keeps its own.
fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    match &event.key {
        Key::Text(text) if text == " " && !event.mods.cmd => s.play_pause(),
        Key::Command('f') => tx.focus("search", false),
        Key::Escape => {
            let searching = s.query().is_some();
            s.search = TextEdit::new("");
            s.filter = TextEdit::new("");
            if searching {
                s.page += 1;
            }
            s.refresh();
            tx.blur();
        }
        Key::Down if s.side_active => s.side_step(1),
        Key::Up if s.side_active => s.side_step(-1),
        Key::Down => s.select_by(1, tx),
        Key::Up => s.select_by(-1, tx),
        Key::Enter => match s.selected {
            Some(row) => s.play_track(row),
            None => return false,
        },
        _ => return false,
    }
    tx.instant();
    true
}

/// The client catalogue searches share, so tokens and the storefront are fetched once.
fn catalog_client() -> &'static api::Client {
    static CLIENT: std::sync::OnceLock<api::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(api::Client::new)
}

/// Starts taking the player's reports. Call once, when the app is up.
pub fn start_player(handle: AppHandle<State>) {
    handle.update(|s, _| s.online = true);
    musickit::player_start(move |event| {
        handle.update(move |s, _| {
            s.player.on_event(&event);
        });
    });
}

/// What the app needs before its first frame. Gathered off the main thread: reading the cache
/// and asking MusicKit both take tens of milliseconds.
pub struct Boot {
    pub lib: Library,
    pub auth: AuthStatus,
    pub prefs: Prefs,
    pub player: Player,
    pub home: home::Home,
}

/// The app, drawing `boot()`'s library. `boot` runs once, before the first frame.
pub fn app(boot: impl FnOnce() -> Boot + 'static, art_dir: PathBuf) -> App<State> {
    let spec = AppSpec {
        // The system font, as the design system asks: SF Pro on the Mac. Never bundled.
        families: (".AppleSystemUIFont, .SF NS, Helvetica Neue", "ui-monospace"),
        setup: Some(setup),
        on_key: Some(on_key),
        poll: Some(poll),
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
    // Home last. It is extra: a failure here leaves the old shelves and fails nothing.
    let path = home::Home::default_path();
    if let Ok(fresh) = home::refresh(&client, home::Home::load(&path)) {
        fresh.save(&path);
        handle.update(move |s, _| {
            s.home = fresh;
            if matches!(s.nav, Nav::Remote(_)) {
                s.refresh();
            }
        });
    }
    Ok(())
}
