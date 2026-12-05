//! Musa, a native Apple Music client. See PLAN.md.

pub mod account;
pub mod albums;
pub mod api;
pub mod art;
pub mod artists;
pub mod glass;
pub mod home;
pub mod library;
pub mod menus;
pub mod model;
pub mod musickit;
pub mod player;
pub mod prefs;
pub mod queue;
pub mod settings;
pub mod store;
pub mod sync;
pub mod theme;
pub mod view;
pub mod writes;

use std::path::PathBuf;
use std::sync::Arc;

use rune::{
    App, AppHandle, AppSpec, Chrome, ImageCache, Key, KeyEvent, MenuItem, TextEdit, Tx, Waker,
};

/// The app menu's About item, by its AppKit action.
const ABOUT: &str = "orderFrontStandardAboutPanel:";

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
    /// All the top songs of an artist, by name.
    ArtistTop(String),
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

/// How far a sideways swipe must go, in points, to turn the page when the fingers lift.
pub const SWIPE_COMMIT: f32 = 90.0;
/// How long after a page swipe its coasting may still arrive.
const SWIPE_REST: std::time::Duration = std::time::Duration::from_millis(450);

/// The tracks the main pane lists, filtered and sorted.
pub enum Tracks {
    /// Indices into the library's songs.
    Songs(Vec<u32>),
    /// Indices into one playlist's own track list.
    Playlist { id: String, order: Vec<u32> },
    /// Indices into the tracks of an album or playlist from Home.
    Remote { id: String, order: Vec<u32> },
    /// Indices into `album_tracks`: a library album shown whole.
    Album { order: Vec<u32> },
}

/// Where a name leads when it is clicked. Every artist's name opens the artist, every
/// album's name opens the album, wherever it is printed.
#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    Artist(String),
    /// The album of the song a target stands for.
    AlbumOf(Target),
}

/// What a right-click menu acts on.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// A row of the track list on screen.
    Track(usize),
    /// A search result from the Apple Music catalogue.
    Catalog(usize),
    /// One of the top songs on the artist page on screen.
    Top(usize),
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

/// The most artists, albums or playlists a search shows. Each is a shelf that scrolls sideways.
pub const FOUND_CAP: usize = 12;

/// Library artists, albums and playlists that match the search.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Found {
    pub artists: Vec<u32>,
    pub albums: Vec<u32>,
    pub playlists: Vec<u32>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.artists.is_empty() && self.albums.is_empty() && self.playlists.is_empty()
    }
}

/// One step of Back and Forward: a view, the search over it if there was one, and how far
/// down it was scrolled, so Back returns to the same results at the same spot.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub nav: Nav,
    pub search: String,
    pub scroll: f32,
}

impl Place {
    /// The same view and search, wherever it is scrolled.
    pub fn same_as(&self, other: &Place) -> bool {
        self.nav == other.nav && self.search == other.search
    }
}

pub struct State {
    pub account: Account,
    pub lib: Library,
    pub home: home::Home,
    /// Whole albums from the catalogue, by library or catalogue id.
    pub albums: albums::Albums,
    /// The More button whose menu is open, so it stays on screen under the menu.
    pub menu_key: Option<String>,
    /// Artist pages from the catalogue, by name.
    pub artists: artists::Artists,
    artist_asked: std::collections::HashSet<String>,
    /// The tracks of the album page on screen, when the whole album is known.
    pub album_tracks: Vec<Song>,
    /// Albums asked of Apple Music this run, so none is asked twice.
    album_asked: std::collections::HashSet<String>,
    /// A catalogue album or playlist being fetched so it can play.
    fetching: Option<String>,
    /// Where Back and Forward lead.
    pub back: Vec<Place>,
    pub forward: Vec<Place>,
    /// How far down the page on screen is scrolled, in points. The page's scroll area keeps it
    /// up to date, and Back and Forward save it with each place.
    pub scroll_y: std::rc::Rc<std::cell::Cell<f32>>,
    /// Where the next page to mount should scroll to: a place Back or Forward returned to.
    pub restore_scroll: Option<f32>,
    /// A new playlist being named in the sidebar.
    pub naming: Option<writes::Naming>,
    /// How many playlists were made this run, for the IDs they show under until Apple's arrive.
    made: u32,
    /// Catalogue items on their way into the library, so a second click doesn't add them again.
    adding: Vec<Vec<String>>,
    /// A two-finger swipe in progress: how far it went sideways and up or down, and whether
    /// it already turned the page.
    swipe: (f32, f32, bool),
    /// A page swipe just ended: the coasting that follows belongs to it.
    swipe_coasts: bool,
    /// When the last page swipe ended.
    swipe_done: Option<std::time::Instant>,
    /// Set by a shelf under the pointer: this scroll is the shelf's, not a page swipe.
    pub swipe_block: bool,
    /// Whether the shelf under the pointer keeps the swipe in progress. Decided once per
    /// swipe, by its first sideways movement.
    shelf_keeps: Option<bool>,
    pub nav: Nav,
    pub search: TextEdit,
    /// Narrows the list on screen. Cleared on leaving the view.
    pub filter: TextEdit,
    pub tracks: Tracks,
    /// Album indices the grid shows.
    pub grid: Vec<u32>,
    /// Artist indices the Artists view shows.
    pub artist_rows: Vec<u32>,
    /// What the search finds in the library besides songs: artist, album and playlist
    /// indices, each list capped at `FOUND_CAP`.
    pub found: Found,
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
    /// The sidebar row the user went to, by key. A pinned playlist has two rows, and only the
    /// one the user is on is selected.
    pub side_key: Option<String>,
    /// Where the scrubber is while it is dragged, in seconds.
    pub scrub: Option<f32>,
    /// The pointer is on the scrubber: the player shows the times and a thicker bar.
    pub scrub_hover: bool,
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
    /// The Settings window, once opened. Closing it hides it, so it reopens as it was.
    pub settings: Option<rune::WindowHandle>,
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
            albums,
            artists,
        } = boot;
        let account = match auth {
            AuthStatus::Authorized if !prefs.disconnected => Account::Connected,
            status => Account::Disconnected(status),
        };
        let mut state = Self {
            account,
            lib,
            home,
            albums,
            artists,
            menu_key: None,
            artist_asked: Default::default(),
            album_tracks: Vec::new(),
            album_asked: Default::default(),
            fetching: None,
            back: Vec::new(),
            forward: Vec::new(),
            scroll_y: Default::default(),
            restore_scroll: None,
            naming: None,
            made: 0,
            adding: Vec::new(),
            swipe: (0.0, 0.0, false),
            swipe_coasts: false,
            swipe_done: None,
            swipe_block: false,
            shelf_keeps: None,
            nav: Nav::RecentlyAdded,
            search: TextEdit::new(""),
            filter: TextEdit::new(""),
            tracks: Tracks::Songs(Vec::new()),
            grid: Vec::new(),
            artist_rows: Vec::new(),
            found: Found::default(),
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
            side_key: None,
            scrub: None,
            scrub_hover: false,
            beat: 0,
            list_active: false,
            sortable: rune_kit::SortableState::default(),
            art: Art::new(art_dir),
            syncing: false,
            sync_error: None,
            settings: None,
            handle,
        };
        state
            .handle
            .set_color_scheme(state.prefs.appearance.scheme());
        state.reopen();
        state
    }

    /// Opens the page that was on screen when Musa last ran, scrolled where it was, with the
    /// Playing Next panel as it was. A page that has gone since, such as a deleted playlist,
    /// gives Recently Added.
    fn reopen(&mut self) {
        self.queue_open = self.prefs.queue_open;
        let saved = self.prefs.page.clone().filter(|nav| self.can_show(nav));
        let scroll = self.prefs.page_scroll;
        self.show(saved.clone().unwrap_or(Nav::RecentlyAdded));
        if saved.is_some() {
            self.restore_scroll = (scroll > 0.0).then_some(scroll);
        }
    }

    /// Whether `nav` has something to show: its album, playlist or catalogue item is known.
    fn can_show(&self, nav: &Nav) -> bool {
        match nav {
            Nav::Album(id) => self.lib.album(id).is_some(),
            Nav::Playlist(id) => self.lib.playlist(id).is_some(),
            Nav::Remote(id) => self.remote_item(id).is_some(),
            _ => true,
        }
    }

    /// Shows or hides the Playing Next panel, and remembers which for the next launch.
    pub fn toggle_queue(&mut self) {
        self.queue_open = !self.queue_open;
        self.prefs.queue_open = self.queue_open;
        self.prefs.save();
        self.rev += 1;
    }

    /// Writes what the next launch reopens: the page on screen, how far it is scrolled, and
    /// where the window is.
    /// Runs as the app quits, so it writes before returning.
    pub fn save_on_quit(&mut self) {
        // A search scrolls its results, not the page under it.
        self.prefs.page_scroll = match self.query() {
            Some(_) => 0.0,
            None => self.scroll_y.get(),
        };
        self.prefs.save_now();
    }

    /// The search text, if the user is searching.
    pub fn query(&self) -> Option<&str> {
        let query = self.search.text.trim();
        (!query.is_empty()).then_some(query)
    }

    /// Opens `nav`, leaving search and any filter.
    pub fn go(&mut self, nav: Nav) {
        if nav != self.nav || self.query().is_some() {
            self.back.push(self.place());
            // Bounded: only the last hundred places are kept.
            if self.back.len() > 100 {
                self.back.remove(0);
            }
            self.forward.clear();
        }
        self.show(nav);
    }

    /// Where the user is now, for Back and Forward.
    fn place(&self) -> Place {
        Place {
            nav: self.nav.clone(),
            search: self.query().unwrap_or_default().to_owned(),
            scroll: self.scroll_y.get(),
        }
    }

    /// Shows a place from the history, with its search.
    fn show_place(&mut self, place: Place) {
        self.show(place.nav);
        if !place.search.is_empty() {
            self.search = TextEdit::new(place.search);
            self.search_changed();
        }
        // The page mounts at the top and scrolls back to where it was (`view::shell_over`).
        self.restore_scroll = (place.scroll > 0.0).then_some(place.scroll);
    }

    /// Back to the place before this one.
    pub fn go_back(&mut self) {
        if let Some(place) = self.back.pop() {
            self.forward.push(self.place());
            self.show_place(place);
        }
    }

    /// Forward again after going back.
    pub fn go_forward(&mut self) {
        if let Some(place) = self.forward.pop() {
            self.back.push(self.place());
            self.show_place(place);
        }
    }

    /// A two-finger scroll over the page. A sideways swipe towards a page there is to go to
    /// draws the swipe arrow, and goes there if it is past `SWIPE_COMMIT` when the fingers
    /// lift. Says whether it took the scroll.
    /// A scroll over a shelf that stands at `offset` of `max`. The shelf keeps the swipe if
    /// it can scroll the way the fingers go. Runs before [`State::swipe`].
    pub fn shelf_wheel(&mut self, e: &rune::WheelEvent, offset: f32, max: f32) {
        if e.phase == rune::GesturePhase::Began {
            self.shelf_keeps = None;
        }
        // A mouse wheel has no phases: every notch decides for itself.
        if !e.precise {
            self.shelf_keeps = None;
        }
        if self.shelf_keeps.is_none() && e.dx != 0.0 {
            // Fingers moving right pull the shelf back towards its start.
            self.shelf_keeps = Some(if e.dx > 0.0 {
                offset > 1.0
            } else {
                offset < max - 1.0
            });
        }
        self.swipe_block = self.shelf_keeps != Some(false);
    }

    pub fn swipe(&mut self, e: &rune::WheelEvent) -> bool {
        use rune::GesturePhase;
        let blocked = std::mem::take(&mut self.swipe_block);
        // The coasting after a page swipe is the swipe's too. Left alone it would scroll
        // whatever lies under the pointer on the page just opened.
        if e.momentum {
            return self.swipe_coasts;
        }
        // The trackpad keeps sending the swipe's coasting after the fingers lift, and not
        // always marked as such. For a moment after a swipe, sideways movement is that
        // coasting: swallowed, so one swipe never turns two pages.
        if let Some(done) = self.swipe_done {
            if done.elapsed() < SWIPE_REST {
                return self.swipe_coasts && e.dx.abs() >= e.dy.abs();
            }
            self.swipe_done = None;
        }
        if e.phase == GesturePhase::Began {
            self.swipe = (0.0, 0.0, false);
            self.swipe_coasts = false;
        }
        if blocked || !e.precise {
            return false;
        }
        self.swipe.0 += e.dx;
        self.swipe.1 += e.dy.abs();
        // Once it is a page swipe it stays one, however the fingers wander.
        if !self.swipe.2 {
            // Rune gives a whole gesture to whoever takes its first movement, so the swipe
            // has to be claimed there: as soon as it moves more sideways than up or down.
            // Waiting for more travel hands the gesture to the page's scrolling for good.
            let sideways = self.swipe.0.abs() > self.swipe.1;
            // Fingers moving right pull the previous page in.
            let somewhere = if self.swipe.0 > 0.0 {
                !self.back.is_empty()
            } else {
                !self.forward.is_empty()
            };
            if !(sideways && somewhere) {
                return false;
            }
            self.swipe.2 = true;
        }
        if e.phase == GesturePhase::Ended {
            let travel = self.swipe.0;
            self.swipe = (0.0, 0.0, false);
            self.swipe_coasts = true;
            // Only a swipe that turned the page has coasting worth swallowing.
            if travel.abs() >= SWIPE_COMMIT {
                self.swipe_done = Some(std::time::Instant::now());
            }
            if travel >= SWIPE_COMMIT {
                self.go_back();
            } else if travel <= -SWIPE_COMMIT {
                self.go_forward();
            }
        }
        true
    }

    /// How far a page swipe has gone, in points: positive towards Back, negative towards
    /// Forward. None when there is no swipe.
    pub fn swipe_travel(&self) -> Option<f32> {
        self.swipe.2.then_some(self.swipe.0)
    }

    /// An album or a playlist of the catalogue, from Home or fetched for its page.
    pub fn remote_item(&self, id: &str) -> Option<&home::Item> {
        self.home.item(id).or_else(|| self.albums.item(id))
    }

    pub fn remote_tracks(&self, id: &str) -> &[Song] {
        match self.home.tracks_of(id) {
            [] => self
                .albums
                .get(id)
                .map_or(&[], |full| full.tracks.as_slice()),
            tracks => tracks,
        }
    }

    /// Asks Apple Music for the whole album on screen, unless it is here already. The page
    /// shows the library's songs until the rest arrives.
    fn want_album(&mut self) {
        self.want_playlist();
        let id = match &self.nav {
            Nav::Album(id) => id.clone(),
            // A catalogue album opened from an artist page: its header is known, its tracks
            // are not.
            Nav::Remote(id)
                if self.remote_tracks(id).is_empty()
                    && self
                        .remote_item(id)
                        .is_some_and(|item| item.kind == home::Kind::Album) =>
            {
                id.clone()
            }
            _ => return,
        };
        if !self.online || self.albums.knows(&id) || !self.album_asked.insert(id.clone()) {
            return;
        }
        let handle = self.handle.clone();
        let _ = rune::task::spawn("album", move || {
            let Ok(full) = catalog_client().full_album(&id) else {
                return;
            };
            albums::store(
                &albums::Albums::default_path(),
                &[(id.clone(), full.clone())],
            );
            handle.update(move |s, _| {
                s.albums.insert(&id, full);
                if s.nav == Nav::Album(id.clone()) || s.nav == Nav::Remote(id) {
                    let selected = s
                        .selected
                        .and_then(|row| s.track(row))
                        .map(|song| song.id.clone());
                    s.refresh();
                    // The same song stays selected in the longer list.
                    s.selected = selected.and_then(|id| {
                        (0..s.track_count()).find(|&i| s.track(i).is_some_and(|song| song.id == id))
                    });
                }
            });
        });
    }

    /// Asks Apple Music for the tracks of a Home playlist on screen whose tracks the last sync
    /// didn't get, once a run.
    fn want_playlist(&mut self) {
        let Nav::Remote(id) = &self.nav else { return };
        let empty = self.remote_tracks(id).is_empty()
            && self
                .remote_item(id)
                .is_some_and(|item| item.kind == home::Kind::Playlist);
        if !empty || !self.online || !self.album_asked.insert(id.clone()) {
            return;
        }
        let (id, handle) = (id.clone(), self.handle.clone());
        let _ = rune::task::spawn("playlist", move || {
            let Ok(tracks) = catalog_client().catalog_tracks(home::Kind::Playlist, &id) else {
                return;
            };
            handle.update(move |s, _| {
                s.home.tracks.insert(id.clone(), tracks);
                if s.nav == Nav::Remote(id) {
                    s.refresh();
                }
            });
        });
    }

    /// The artist page on screen, once Apple Music's is here.
    pub fn artist_page(&self) -> Option<&artists::Page> {
        match (self.query(), &self.nav) {
            (None, Nav::Artist(name)) => self.artists.get(name),
            _ => None,
        }
    }

    /// Keeps an artist page from Apple Music. When the page is on screen its top songs stay
    /// in the order they were drawn, and new ones come after them.
    fn take_artist(&mut self, name: &str, mut page: artists::Page) {
        let on_screen = matches!(&self.nav, Nav::Artist(n) | Nav::ArtistTop(n) if n == name);
        if let Some(old) = self.artists.get(name).filter(|_| on_screen) {
            page.top = artists::keep_order(&old.top, page.top);
        }
        self.artists.insert(name, page);
    }

    /// Asks Apple Music for the artist on screen, unless the page is here already. Until it
    /// arrives the page shows the library's albums by the artist.
    fn want_artist(&mut self) {
        let Nav::Artist(name) = &self.nav else { return };
        let name = name.clone();
        if let Some(page) = self.artists.get(&name) {
            // What the page links to gets a header of its own right away.
            let items: Vec<home::Item> = page.releases().map(|r| r.item.clone()).collect();
            for item in &items {
                self.albums.stub(item);
            }
        }
        // A page a day old still shows, and is fetched again behind it.
        if !self.online || self.artists.fresh(&name) || !self.artist_asked.insert(name.clone()) {
            return;
        }
        let library_id = self
            .lib
            .artists
            .iter()
            .find(|artist| artist.name == name)
            .map(|artist| artist.id.clone());
        let handle = self.handle.clone();
        let _ = rune::task::spawn("artist", move || {
            let Ok(page) = catalog_client().artist_page(&name, library_id.as_deref()) else {
                // Opening the artist again asks again.
                handle.update(move |s, _| {
                    s.artist_asked.remove(&name);
                });
                return;
            };
            artists::store(
                &artists::Artists::default_path(),
                &[(name.clone(), page.clone())],
            );
            handle.update(move |s, _| {
                s.take_artist(&name, page);
                if s.nav == Nav::Artist(name) {
                    s.want_artist();
                    s.rev += 1;
                }
            });
        });
    }

    /// Asks Apple Music for all of an artist's top songs. The artist page comes with ten. The
    /// list shows those until the rest arrive.
    fn want_top(&mut self) {
        let Nav::ArtistTop(name) = &self.nav else {
            return;
        };
        let name = name.clone();
        let Some(page) = self.artists.get(&name) else {
            return;
        };
        if !self.online || page.top.len() > 10 || !self.artist_asked.insert(format!("top:{name}")) {
            return;
        }
        let (id, mut page, handle) = (page.id.clone(), page.clone(), self.handle.clone());
        let _ = rune::task::spawn("artist", move || {
            let Ok(top) = catalog_client().artist_top(&id) else {
                return;
            };
            if top.len() <= page.top.len() {
                return;
            }
            page.top = top;
            artists::store(
                &artists::Artists::default_path(),
                &[(name.clone(), page.clone())],
            );
            handle.update(move |s, _| {
                s.take_artist(&name, page);
                if s.nav == Nav::ArtistTop(name) {
                    s.refresh();
                }
            });
        });
    }

    /// Where a release on an artist page opens: the library's album when the library has it,
    /// so its songs are the library's own, and the catalogue's otherwise. Both list it whole.
    pub fn release_nav(&self, item: &home::Item) -> Nav {
        let mine = self.lib.albums.iter().find(|album| {
            album.name.eq_ignore_ascii_case(&item.name)
                && album.artist.eq_ignore_ascii_case(&item.by)
        });
        match mine {
            Some(album) => Nav::Album(album.id.clone()),
            None => Nav::Remote(item.id.clone()),
        }
    }

    /// Fetches a catalogue album whose tracks aren't here yet, then plays it.
    fn fetch_and_play(&mut self, id: String) {
        // One fetch at a time for the same list: clicking Play again while it is on its way
        // doesn't start it twice.
        if !self.online || self.fetching.as_deref() == Some(id.as_str()) {
            return;
        }
        let kind = self
            .remote_item(&id)
            .map_or(home::Kind::Album, |item| item.kind);
        self.fetching = Some(id.clone());
        // What plays now. If the user starts something else meanwhile, that wins.
        let playing = self.player.queue.current.as_ref().map(|entry| entry.tag);
        let handle = self.handle.clone();
        let _ = rune::task::spawn("album", move || {
            let client = catalog_client();
            let fetched = match kind {
                home::Kind::Album => client.full_album(&id).map(|full| {
                    albums::store(
                        &albums::Albums::default_path(),
                        &[(id.clone(), full.clone())],
                    );
                    (Some(full), Vec::new())
                }),
                // A playlist from Home: its tracks, from the playlist and not the albums.
                home::Kind::Playlist => client
                    .catalog_tracks(home::Kind::Playlist, &id)
                    .map(|tracks| (None, tracks)),
            };
            handle.update(move |s, _| {
                if s.fetching.as_deref() == Some(id.as_str()) {
                    s.fetching = None;
                }
                let Ok((full, tracks)) = fetched else { return };
                match full {
                    Some(full) => s.albums.insert(&id, full),
                    None if !tracks.is_empty() => drop(s.home.tracks.insert(id.clone(), tracks)),
                    None => {}
                }
                let still = s.player.queue.current.as_ref().map(|entry| entry.tag) == playing;
                if still && !s.remote_tracks(&id).is_empty() {
                    s.play(&Target::Remote(id));
                }
            });
        });
    }

    /// "Go to Album": the whole album a song is on, wherever the song came from.
    /// The song a target stands for, if it stands for one.
    pub fn target_song(&self, target: &Target) -> Option<&Song> {
        match target {
            Target::Track(i) => self.track(*i),
            Target::Catalog(i) => self.catalog.get(*i),
            Target::Top(i) => self.artist_page().and_then(|page| page.top.get(*i)),
            Target::Playing => self.player.current(),
            Target::Album(_) | Target::Playlist(_) | Target::Remote(_) => None,
        }
    }

    /// Goes where a clicked name leads.
    pub fn follow(&mut self, link: &Link) {
        match link {
            Link::Artist(name) if !name.is_empty() => self.go(Nav::Artist(name.clone())),
            Link::Artist(_) => {}
            Link::AlbumOf(target) => {
                if let Some(song) = self.target_song(target).cloned() {
                    self.go_to_album(&song);
                }
            }
        }
    }

    pub fn go_to_album(&mut self, song: &Song) {
        if song.album_id.is_empty() && !song.id.starts_with("i.") {
            // A search result doesn't say which album it is on. Ask, then go.
            return self.open_catalog_album(None, song.id.clone());
        }
        if song.album_id.is_empty() {
            return;
        }
        if song.id.starts_with("i.") || self.lib.album(&song.album_id).is_some() {
            return self.go(Nav::Album(song.album_id.clone()));
        }
        if self.remote_item(&song.album_id).is_some() {
            return self.go(Nav::Remote(song.album_id.clone()));
        }
        self.open_catalog_album(Some(song.album_id.clone()), song.id.clone());
    }

    /// Fetches a catalogue album and opens it. This is the one page that waits on the
    /// network: there is nothing to draw before the answer.
    fn open_catalog_album(&mut self, album: Option<String>, song: String) {
        use std::sync::atomic::Ordering;
        if !self.online {
            return;
        }
        let seq = self.search_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let (latest, handle) = (self.search_seq.clone(), self.handle.clone());
        let asked_from = self.place();
        let _ = rune::task::spawn("album", move || {
            let client = catalog_client();
            let Some(id) = album.or_else(|| client.album_of_song(&song).ok().flatten()) else {
                return;
            };
            let Ok(full) = client.full_album(&id) else {
                return;
            };
            albums::store(
                &albums::Albums::default_path(),
                &[(id.clone(), full.clone())],
            );
            handle.update(move |s, _| {
                s.albums.insert(&id, full);
                // Only if the user hasn't searched, asked for another album or gone anywhere
                // else since.
                if latest.load(Ordering::Relaxed) == seq
                    && s.place().same_as(&asked_from)
                    && s.remote_item(&id).is_some()
                {
                    s.go(Nav::Remote(id));
                }
            });
        });
    }

    /// Shows `nav` without touching the history.
    fn show(&mut self, nav: Nav) {
        self.swipe = (0.0, 0.0, false);
        // A new page opens at its top.
        self.scroll_y.set(0.0);
        self.restore_scroll = None;
        self.nav = nav;
        self.search = TextEdit::new("");
        self.catalog.clear();
        self.catalog_term.clear();
        self.filter = TextEdit::new("");
        self.page += 1;
        self.list_active = false;
        self.side_active = false;
        self.refresh();
        self.want_album();
        self.want_artist();
        self.want_top();
        if self.prefs.page.as_ref() != Some(&self.nav) {
            self.prefs.page = Some(self.nav.clone());
            self.prefs.page_scroll = 0.0;
            self.prefs.save();
        }
    }

    /// The name the track list on screen keeps its sort under.
    pub fn list_key(&self) -> String {
        match (self.query(), &self.nav) {
            (Some(_), _) => "search".to_owned(),
            (None, Nav::Playlist(id)) => format!("playlist:{id}"),
            (None, Nav::Album(_)) => "album".to_owned(),
            (None, Nav::Remote(_)) => "remote".to_owned(),
            (None, Nav::ArtistTop(_)) => "top".to_owned(),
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
        // Shuffle starts on any song of the list, not always its first.
        let start = if shuffle {
            self.player
                .queue
                .pick(self.track_count().min(queue::LIST_CAP))
        } else {
            0
        };
        self.play_track(start);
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
        // An album page lists the whole album once Apple Music's list of it is here.
        self.album_tracks = match (self.query(), &self.nav) {
            (None, Nav::ArtistTop(name)) => self.artists.get(name).map(|page| page.top.clone()),
            (None, Nav::Album(id)) => self.whole_album(id),
            _ => None,
        }
        .unwrap_or_default();
        let whole = !self.album_tracks.is_empty();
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
            (None, Nav::Album(_) | Nav::ArtistTop(_)) if whole => {
                let tracks = &self.album_tracks;
                let mut order = all(tracks.len());
                order.retain(|&i| library::song_matches(&tracks[i as usize], &words));
                if let Some(sort) = sort {
                    library::sort_tracks(&mut order, tracks, sort);
                }
                Tracks::Album { order }
            }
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
                let tracks = self.remote_tracks(id);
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
        // A search finds artists, albums and playlists by name too, as Apple Music's does.
        self.found = match self.query() {
            Some(query) => {
                let query = library::words(query);
                let capped = |mut found: Vec<u32>| {
                    found.truncate(FOUND_CAP);
                    found
                };
                let mut albums = all(lib.albums.len());
                lib.arrange_albums(&mut albums, &query, Some(AlbumSort::Artist));
                Found {
                    artists: capped(lib.filter_artists(&query)),
                    albums: capped(albums),
                    playlists: capped(lib.filter_playlists(&query)),
                }
            }
            None => Found::default(),
        };
        self.selected = None;
        self.rev += 1;
    }

    /// A library album whole, the library's own copies used where there are some, once Apple
    /// Music's list of it is here.
    fn whole_album(&self, id: &str) -> Option<Vec<Song>> {
        let full = self.albums.get(id)?;
        let mine: Vec<&Song> = self
            .lib
            .album_songs(id)
            .iter()
            .filter_map(|&i| self.lib.songs.get(i as usize))
            .collect();
        Some(albums::merge(full, &mine))
    }

    pub fn track_count(&self) -> usize {
        match &self.tracks {
            Tracks::Songs(indices) => indices.len(),
            Tracks::Playlist { order, .. }
            | Tracks::Remote { order, .. }
            | Tracks::Album { order } => order.len(),
        }
    }

    /// The day track `i` on screen was added. Empty for playlist tracks.
    pub fn track_added(&self, i: usize) -> &str {
        match &self.tracks {
            Tracks::Songs(indices) => indices.get(i).map_or("", |&song| self.lib.song_added(song)),
            // Apple gives no date for a playlist track.
            Tracks::Playlist { .. } | Tracks::Remote { .. } | Tracks::Album { .. } => "",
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
            Tracks::Remote { id, order } => self.remote_tracks(id).get(*order.get(i)? as usize),
            Tracks::Album { order } => self.album_tracks.get(*order.get(i)? as usize),
        }
    }

    /// The songs a menu or a double-click acts on.
    pub(crate) fn songs_of(&self, target: &Target) -> Vec<Song> {
        match target {
            Target::Track(i) => self.track(*i).cloned().into_iter().collect(),
            Target::Catalog(i) => self.catalog.get(*i).cloned().into_iter().collect(),
            Target::Top(i) => self
                .artist_page()
                .and_then(|page| page.top.get(*i))
                .cloned()
                .into_iter()
                .collect(),
            Target::Remote(id) => self.remote_tracks(id).to_vec(),
            Target::Playing => self.player.current().cloned().into_iter().collect(),
            Target::Playlist(id) => self
                .lib
                .playlist_tracks
                .get(id)
                .cloned()
                .unwrap_or_default(),
            // The whole album, as its page lists it.
            Target::Album(id) => self.whole_album(id).unwrap_or_else(|| {
                self.lib
                    .album_songs(id)
                    .iter()
                    .filter_map(|&i| self.lib.songs.get(i as usize))
                    .cloned()
                    .collect()
            }),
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
            // From Home, or a catalogue album opened from an artist page.
            Nav::Remote(id) => self
                .remote_item(id)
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
        self.prefs
            .playing_from
            .as_ref()
            .filter(|nav| self.can_show(nav))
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
            Target::Top(_) => self.set_playing_from(Some(self.nav.clone())),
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
            Target::Top(i) => {
                if let Some(page) = self.artist_page() {
                    let (songs, name) = (page.top.clone(), page.name.clone());
                    self.player.play_list(songs, *i, name);
                }
            }
            Target::Remote(id) if self.remote_tracks(id).is_empty() => {
                self.fetch_and_play(id.clone())
            }
            Target::Remote(id) => {
                let name = self
                    .remote_item(id)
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
            Target::Track(_)
            | Target::Catalog(_)
            | Target::Top(_)
            | Target::Remote(_)
            | Target::Playing => None,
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

    /// Every sidebar row, top to bottom, by its key and the view it shows: pins, the library,
    /// then playlists. A pinned playlist has two rows, one under Pins and one under Playlists.
    pub fn side_order(&self) -> Vec<(String, Nav)> {
        let mut rows = vec![("nav-Home".to_owned(), Nav::Home)];
        for pin in &self.prefs.pins {
            match pin {
                Pin::Playlist(id) if self.lib.playlist(id).is_some() => {
                    rows.push((format!("pin-{id}"), Nav::Playlist(id.clone())))
                }
                Pin::Album(id) if self.lib.album(id).is_some() => {
                    rows.push((format!("pin-{id}"), Nav::Album(id.clone())))
                }
                _ => {}
            }
        }
        for (label, nav) in [
            ("Recently Added", Nav::RecentlyAdded),
            ("Artists", Nav::Artists),
            ("Albums", Nav::Albums),
            ("Songs", Nav::Songs),
        ] {
            rows.push((format!("nav-{label}"), nav));
        }
        if !self.lib.playlists.is_empty() {
            rows.push(("nav-All Playlists".to_owned(), Nav::Playlists));
        }
        for list in &self.lib.playlists {
            rows.push((
                format!("playlist-{}", list.id),
                Nav::Playlist(list.id.clone()),
            ));
        }
        rows
    }

    /// The key of the one sidebar row that shows as selected: the row the user went to, while
    /// it still shows the page on screen, else the first row that shows it. None while
    /// searching or on a page with no row.
    pub fn side_selected(&self) -> Option<String> {
        if self.query().is_some() {
            return None;
        }
        let order = self.side_order();
        let chosen = self.side_key.as_ref().filter(|key| {
            order
                .iter()
                .any(|(row, nav)| row == *key && *nav == self.nav)
        });
        chosen.cloned().or_else(|| {
            order
                .into_iter()
                .find(|(_, nav)| *nav == self.nav)
                .map(|(key, _)| key)
        })
    }

    /// Moves the sidebar selection up or down a row, shows that view and keeps the row in
    /// view.
    fn side_step(&mut self, by: isize, tx: &mut Tx) {
        let order = self.side_order();
        let at = self
            .side_selected()
            .and_then(|key| order.iter().position(|(row, _)| *row == key));
        let to = match at {
            Some(at) => at
                .saturating_add_signed(by)
                .min(order.len().saturating_sub(1)),
            None => 0,
        };
        let Some((key, nav)) = order.get(to).cloned() else {
            return;
        };
        // The same playlist pinned and listed: the selection moves, the page stays.
        if nav != self.nav || self.query().is_some() {
            self.go(nav);
        }
        self.side_key = Some(key.clone());
        self.side_active = true;
        tx.scroll_into_view(key);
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
        self.want_album();
    }

    /// Asks for consent if needed, then syncs. Also the retry after a failed sync. The dialog blocks, so this runs on a task thread.
    pub fn connect(&mut self) {
        if self.account == Account::Connecting {
            return;
        }
        self.account = Account::Connecting;
        self.sync_error = None;
        if self.prefs.disconnected {
            self.prefs.disconnected = false;
            self.prefs.save();
        }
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
    ("artist", |s| {
        // The artist `MUSA_ARTIST` names, else the first library artist whose page is
        // cached. With `MUSA_PLAYING` set a song plays meanwhile. Both are for measuring.
        let name = std::env::var("MUSA_ARTIST").ok().or_else(|| {
            s.lib
                .artists
                .iter()
                .map(|a| a.name.clone())
                .find(|name| s.artists.get(name).is_some())
        });
        if std::env::var_os("MUSA_PLAYING").is_some() {
            s.go(Nav::Songs);
            s.play_track(2);
        }
        if let Some(name) = name {
            s.go(Nav::Artist(name));
        }
    }),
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
        Key::Command('n') => s.start_new_playlist(Vec::new(), tx),
        Key::Command('[') => s.go_back(),
        Key::Command(']') => s.go_forward(),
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
        Key::Down if s.side_active => s.side_step(1, tx),
        Key::Up if s.side_active => s.side_step(-1, tx),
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
pub(crate) fn catalog_client() -> &'static api::Client {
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
    pub albums: albums::Albums,
    pub artists: artists::Artists,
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
    // The compositor draws the player's glass. Everything else is Rune's own pass.
    let app = App::new(spec)
        .chrome(chrome)
        // Settings, where every Mac app keeps it: under About in the app menu.
        .menu_item(MenuItem::separator().after(ABOUT))
        .menu_item(
            MenuItem::new("Settings…", |s: &mut State, tx| s.open_settings(tx))
                .id("settings")
                .key_equivalent("cmd+comma".parse().expect("a shortcut"))
                .after(ABOUT),
        )
        .compositor(glass::Glass::default())
        .on_quit(|s, _| s.save_on_quit())
        // Kept in memory as the window moves; `save_on_quit` writes it. No redraw.
        .on_placement(|s, placement, _| {
            if let Some(frame) = prefs::Frame::of(&placement) {
                s.prefs.window = Some(frame);
            }
            false
        });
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
                match result {
                    Ok(()) => {
                        s.sync_error = None;
                        s.prefs.synced_at = Some(settings::now());
                    }
                    Err(e) => s.sync_error = Some(e.to_string()),
                }
            });
        });
}

fn run_sync(handle: &AppHandle<State>) -> Result<(), sync::SyncError> {
    let client = api::Client::new();
    let mut store = store::Store::open(&sync::cache_path())?;
    let publish = |store: &store::Store| -> Result<(), sync::SyncError> {
        let lib = sync::load_library(store)?;
        // A sync that was running when the user disconnected lands nothing.
        handle.update(move |s, _| {
            if s.account == Account::Connected {
                s.set_library(lib);
            }
        });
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
            if s.account != Account::Connected {
                return;
            }
            s.home = fresh;
            if matches!(s.nav, Nav::Remote(_)) {
                s.refresh();
            }
        });
    }
    fill_albums(handle, &client);
    fill_artists(handle, &client);
    Ok(())
}

/// Fetches the page of every library artist that isn't cached yet, a few at a time. Stops at
/// the first failure and carries on at the next sync.
fn fill_artists(handle: &AppHandle<State>, client: &api::Client) {
    let path = artists::Artists::default_path();
    let have = artists::Artists::load(&path);
    let Ok(store) = store::Store::open(&sync::cache_path()) else {
        return;
    };
    let Ok(lib) = sync::load_library(&store) else {
        return;
    };
    let missing: Vec<&model::Artist> = lib
        .artists
        .iter()
        .filter(|artist| !have.knows(&artist.name))
        .collect();
    for batch in missing.chunks(24) {
        let mut fetched: Vec<(String, artists::Page)> = Vec::new();
        let mut failed = false;
        for group in batch.chunks(4) {
            let results: Vec<_> = std::thread::scope(|scope| {
                let jobs: Vec<_> = group
                    .iter()
                    .map(|artist| {
                        scope.spawn(move || client.artist_page(&artist.name, Some(&artist.id)))
                    })
                    .collect();
                jobs.into_iter().map(|job| job.join().ok()).collect()
            });
            for (artist, result) in group.iter().zip(results) {
                match result {
                    Some(Ok(page)) => fetched.push((artist.name.clone(), page)),
                    _ => failed = true,
                }
            }
        }
        if !fetched.is_empty() {
            artists::store(&path, &fetched);
            handle.update(move |s, _| {
                for (name, page) in fetched {
                    s.take_artist(&name, page);
                }
                s.want_artist();
                s.rev += 1;
            });
        }
        if failed {
            return;
        }
    }
}

/// Fetches the whole of every library album that isn't cached yet, a few at a time, so album
/// pages open complete. Stops at the first failure and carries on at the next sync.
fn fill_albums(handle: &AppHandle<State>, client: &api::Client) {
    let path = albums::Albums::default_path();
    let have = albums::Albums::load(&path);
    let Ok(store) = store::Store::open(&sync::cache_path()) else {
        return;
    };
    let Ok(lib) = sync::load_library(&store) else {
        return;
    };
    let missing: Vec<&str> = lib
        .albums
        .iter()
        .map(|album| album.id.as_str())
        .filter(|id| !have.knows(id))
        .collect();
    for batch in missing.chunks(24) {
        let mut fetched: Vec<(String, albums::Full)> = Vec::new();
        let mut failed = false;
        for group in batch.chunks(4) {
            let results: Vec<_> = std::thread::scope(|scope| {
                let jobs: Vec<_> = group
                    .iter()
                    .map(|id| scope.spawn(move || client.full_album(id)))
                    .collect();
                jobs.into_iter().map(|job| job.join().ok()).collect()
            });
            for (id, result) in group.iter().zip(results) {
                match result {
                    Some(Ok(full)) => fetched.push(((*id).to_owned(), full)),
                    _ => failed = true,
                }
            }
        }
        if !fetched.is_empty() {
            albums::store(&path, &fetched);
            handle.update(move |s, _| {
                let on_screen = fetched
                    .iter()
                    .any(|(id, _)| s.nav == Nav::Album(id.clone()));
                for (id, full) in fetched {
                    s.albums.insert(&id, full);
                }
                if on_screen {
                    s.refresh();
                }
            });
        }
        if failed {
            return;
        }
    }
}
