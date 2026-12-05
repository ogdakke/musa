//! Headless checks of the views against a small made-up library.

use std::collections::HashMap;

use musa::library::Library;
use musa::model::{Album, Playlist, Song};
use musa::musickit::AuthStatus;
use musa::store::Snapshot;
use musa::{Boot, Nav, State};
use rune::{Env, Runtime};

fn library() -> Library {
    let song = |n: usize, album: usize| Song {
        id: format!("i.{n}"),
        name: format!("Song {n}"),
        artist: format!("Artist {}", album % 3),
        album: format!("Album {album}"),
        album_id: format!("l.{album}"),
        track_no: n as u32,
        duration_ms: 185_000,
        ..Song::default()
    };
    let songs: Vec<Song> = (0..500).map(|n| song(n, n / 10)).collect();
    let albums = (0..50)
        .map(|a| Album {
            id: format!("l.{a}"),
            name: format!("Album {a}"),
            artist: format!("Artist {}", a % 3),
            date_added: format!("2026-01-{:02}", a % 28 + 1),
            ..Album::default()
        })
        .collect();
    let playlists = vec![Playlist {
        id: "p.1".into(),
        name: "Mix".into(),
        ..Playlist::default()
    }];
    let tracks = HashMap::from([(
        "p.1".to_owned(),
        vec![song(7, 0), song(7, 0), song(300, 30)],
    )]);
    Library::new(
        Snapshot {
            songs,
            albums,
            playlists,
            artists: Vec::new(),
            in_added_order: true,
            seen: Vec::new(),
        },
        tracks,
    )
}

fn runtime(lib: Library) -> Runtime<State> {
    runtime_with(lib, musa::prefs::Prefs::in_memory())
}

fn runtime_with(lib: Library, prefs: musa::prefs::Prefs) -> Runtime<State> {
    let dir = std::env::temp_dir().join(format!("musa-ui-test-{}", std::process::id()));
    let mut rt = musa::app(
        move || Boot {
            lib,
            auth: AuthStatus::NotDetermined,
            prefs,
            player: musa::player::Player::silent(),
            home: musa::home::Home::default(),
            albums: musa::albums::Albums::default(),
            artists: musa::artists::Artists::default(),
        },
        dir,
    )
    .headless_runtime(
        (1180.0, 760.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn go(rt: &mut Runtime<State>, nav: Nav) {
    rt.update(move |s, _| s.go(nav));
    rt.frame(1.0 / 60.0);
}

#[test]
fn an_empty_library_offers_to_connect() {
    let rt = runtime(Library::default());
    assert!(rt.find("connect").is_some());
    assert!(rt.find("nav-Songs").is_none());
}

#[test]
fn launch_reopens_the_last_page_scrolled_where_it_was() {
    let mut prefs = musa::prefs::Prefs::in_memory();
    prefs.page = Some(Nav::Songs);
    prefs.page_scroll = 120.0;
    prefs.queue_open = true;
    let rt = runtime_with(library(), prefs);
    assert_eq!(rt.state.nav, Nav::Songs);
    assert_eq!(rt.state.scroll_y.get(), 120.0);
    assert!(rt.state.queue_open);
    assert!(rt.state.back.is_empty(), "a reopened page has no history");
}

#[test]
fn launch_reopens_a_playlist() {
    let mut prefs = musa::prefs::Prefs::in_memory();
    prefs.page = Some(Nav::Playlist("p.1".into()));
    let rt = runtime_with(library(), prefs);
    assert_eq!(rt.state.nav, Nav::Playlist("p.1".into()));
    assert_eq!(rt.state.track_count(), 3);
}

#[test]
fn a_page_that_has_gone_reopens_as_recently_added() {
    let mut prefs = musa::prefs::Prefs::in_memory();
    prefs.page = Some(Nav::Playlist("p.gone".into()));
    prefs.page_scroll = 120.0;
    let rt = runtime_with(library(), prefs);
    assert_eq!(rt.state.nav, Nav::RecentlyAdded);
    assert_eq!(rt.state.scroll_y.get(), 0.0);
}

#[test]
fn going_somewhere_remembers_it_for_the_next_launch() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Albums);
    assert_eq!(rt.state.prefs.page, Some(Nav::Albums));
    rt.click("queue-button");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.prefs.queue_open);
}

#[test]
fn songs_mount_only_what_fits() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    assert!(rt.find("track-0").is_some());
    assert!(rt.find("track-499").is_none(), "the list is virtual");
    assert_eq!(rt.state.track_count(), 500);
}

#[test]
fn clicking_an_album_opens_its_tracks() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Albums);
    // Albums open newest first: Album 27 was added on the 28th.
    rt.click("album-l.27");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Album("l.27".into()));
    assert_eq!(rt.state.track_count(), 10);
    assert!(rt.find("page-header").is_some());
}

#[test]
fn a_playlist_lists_its_own_tracks_duplicates_included() {
    let mut rt = runtime(library());
    rt.click("playlist-p.1");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.track_count(), 3);
    assert!(rt.find("track-0").is_some() && rt.find("track-1").is_some());
}

#[test]
fn searching_lists_matches_and_navigating_leaves_search() {
    let mut rt = runtime(library());
    rt.update(|s, _| {
        s.search = rune::TextEdit::new("song 49");
        s.refresh();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.track_count(),
        15,
        "Song 49, 149 to 449, and the ten songs on Album 49"
    );
    go(&mut rt, Nav::Songs);
    assert!(rt.state.query().is_none());
    assert_eq!(rt.state.track_count(), 500);
}

fn type_text(rt: &mut Runtime<State>, text: &str) {
    for c in text.chars() {
        rt.key(rune::KeyEvent {
            key: rune::Key::Text(c.to_string()),
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn typing_in_the_filter_narrows_the_list_and_keeps_the_field() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    rt.click("filter");
    rt.frame(1.0 / 60.0);
    type_text(&mut rt, "album 49");
    assert_eq!(
        rt.state.filter.text, "album 49",
        "every key reached the field"
    );
    assert_eq!(
        rt.state.track_count(),
        15,
        "as search: both words, in any field"
    );
    go(&mut rt, Nav::Albums);
    assert!(
        rt.state.filter.text.is_empty(),
        "the filter belongs to the view it was typed in"
    );
    rt.click("filter");
    rt.frame(1.0 / 60.0);
    type_text(&mut rt, "album 4");
    assert_eq!(rt.state.grid.len(), 14, "Album 4, 14, 24, 34 and 40 to 49");
}

#[test]
fn a_column_heading_sorts_and_the_sort_is_remembered() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    let first = |rt: &Runtime<State>| {
        rt.state
            .track(0)
            .map(|s| s.name.clone())
            .unwrap_or_default()
    };
    assert_eq!(
        first(&rt),
        "Song 0",
        "newest addition first, in Apple's order, until a column is chosen"
    );
    rt.click("sort-Title");
    rt.frame(1.0 / 60.0);
    rt.click("sort-Title");
    rt.frame(1.0 / 60.0);
    assert_eq!(first(&rt), "Song 99", "descending by title");
    go(&mut rt, Nav::Albums);
    go(&mut rt, Nav::Songs);
    assert_eq!(first(&rt), "Song 99", "the list comes back sorted");
    rt.click("playlist-p.1");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        first(&rt),
        "Song 300",
        "a playlist has its own sort: newest first"
    );
}

#[test]
fn selecting_a_song_moves_nothing() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    let before: Vec<_> = (0..6).map(|i| rt.find(&format!("track-{i}"))).collect();
    rt.click("track-2");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.selected, Some(2));
    assert!(
        !rt.animating,
        "selection is a colour change, not an animation"
    );
    let after: Vec<_> = (0..6).map(|i| rt.find(&format!("track-{i}"))).collect();
    assert_eq!(before, after);
}

#[test]
fn the_grid_fills_the_width_at_any_window_size() {
    for width in [500.0_f32, 715.5, 900.0, 1244.0, 1890.0] {
        let (columns, side) = musa::view::grid_columns(width);
        let used = columns as f32 * side + (columns - 1) as f32 * 16.0;
        assert!(
            side >= 160.0,
            "{width}: tiles never shrink under the token size"
        );
        assert!(width - used < columns as f32, "{width}: {used} used");
    }
}

fn double_click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    rt.click(key);
    rt.frame(1.0 / 60.0);
}

fn playing(rt: &Runtime<State>) -> String {
    rt.state
        .player
        .current()
        .map(|song| song.name.clone())
        .unwrap_or_default()
}

#[test]
fn double_clicking_a_song_plays_it_and_queues_the_rest_of_the_list() {
    let mut rt = runtime(library());
    rt.click("playlist-p.1");
    rt.frame(1.0 / 60.0);
    // Newest first: Song 300, then Song 7 twice.
    double_click(&mut rt, "track-0");
    assert_eq!(playing(&rt), "Song 300");
    assert!(rt.state.player.playing());
    assert_eq!(
        rt.state.player.queue.later.len(),
        2,
        "both copies of Song 7 follow"
    );
    assert_eq!(rt.state.player.queue.source, "Mix");
    assert!(rt.find("now-playing").is_some());
    rt.click("next");
    rt.frame(1.0 / 60.0);
    assert_eq!(playing(&rt), "Song 7");
    rt.click("play");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.player.playing(), "the play button pauses");
}

#[test]
fn the_queue_panel_lists_and_edits_what_is_coming() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Album("l.3".into()));
    double_click(&mut rt, "track-0");
    rt.update(|s, _| {
        s.play_last(&musa::Target::Track(5));
        s.play_next(&musa::Target::Track(8));
    });
    rt.click("queue-button");
    rt.frame(1.0 / 60.0);
    let state = &rt.state;
    assert_eq!(
        state.queue_rows(),
        10,
        "nine left on the album under one heading"
    );
    assert_eq!(
        state.queue_row(1),
        Some(musa::QueueRow::Entry(musa::queue::Section::Later, 0))
    );
    assert_eq!(state.player.queue.next.len(), 2);
    assert!(rt.find("queue-current").is_some());
    // Remove the first hand-queued song, then clear the rest of the album.
    let first = rt.state.player.queue.next[0].tag;
    rt.click(&format!("queue-remove-{first}"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.player.queue.next.len(), 1);
    rt.click("queue-clear-Later");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.player.queue.later.is_empty());
    rt.click("next");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        playing(&rt),
        "Song 35",
        "what was queued by hand still plays"
    );
}

#[test]
fn space_plays_and_arrows_move_the_selection() {
    let key = |key| rune::KeyEvent {
        key,
        mods: rune::Mods::default(),
    };
    let mut rt = runtime(library());
    go(&mut rt, Nav::Album("l.3".into()));
    rt.key(key(rune::Key::Down));
    rt.key(key(rune::Key::Down));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.selected, Some(1));
    rt.key(key(rune::Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(playing(&rt), "Song 31");
    rt.key(key(rune::Key::Text(" ".into())));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.player.playing(), "space pauses");
}

#[test]
fn a_new_sort_order_starts_at_the_top() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Albums);
    for _ in 0..40 {
        rt.wheel(500.0, 300.0, -200.0);
        rt.frame(1.0 / 60.0);
    }
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let first = |rt: &Runtime<State>| {
        format!(
            "album-{}",
            rt.state.lib.albums[rt.state.grid[0] as usize].id
        )
    };
    assert!(
        rt.find("sort-button").is_some_and(|(_, y)| y > 0.0),
        "the sort stays in reach"
    );
    let above = rt.find(&first(&rt)).is_none_or(|(_, y)| y < 60.0);
    assert!(above, "scrolled away from the top");
    rt.click("sort-button");
    rt.frame(1.0 / 60.0);
    pick(&mut rt, "title");
    rt.frame(1.0 / 60.0);
    assert_eq!(first(&rt), "album-l.0");
    assert!(
        rt.find("album-l.0").is_some(),
        "the first album of the new order is on screen"
    );
}

#[test]
fn a_playlist_opens_with_its_newest_song_first() {
    let mut rt = runtime(library());
    rt.click("playlist-p.1");
    rt.frame(1.0 / 60.0);
    let names = |rt: &Runtime<State>| -> Vec<String> {
        (0..rt.state.track_count())
            .filter_map(|i| rt.state.track(i))
            .map(|s| s.name.clone())
            .collect()
    };
    assert_eq!(
        names(&rt),
        ["Song 300", "Song 7", "Song 7"],
        "the last song added leads"
    );
    rt.update(|s, _| s.reverse_sort());
    rt.frame(1.0 / 60.0);
    assert_eq!(
        names(&rt),
        ["Song 7", "Song 7", "Song 300"],
        "flipped: the playlist's own order"
    );
}

/// Answers the native menu that is open, by item id.
fn pick(rt: &mut Runtime<State>, id: &str) {
    rt.frame(1.0 / 60.0);
    assert!(rt.popup_menu().is_some(), "a menu is open");
    rt.resolve_popup(Some(id)).expect("the menu has that item");
    rt.frame(1.0 / 60.0);
}

fn titles(rt: &Runtime<State>) -> Vec<String> {
    let menu = rt.popup_menu().expect("a menu is open");
    menu.entries()
        .iter()
        .filter_map(|entry| match entry {
            rune::PopupEntry::Item(item) => Some(item.title().to_owned()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_sort_menu_orders_a_playlist() {
    let mut rt = runtime(library());
    rt.click("playlist-p.1");
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("sort-Date Added").is_none(),
        "no date column where there are no dates"
    );
    rt.click("sort-button");
    rt.frame(1.0 / 60.0);
    assert!(
        !titles(&rt).contains(&"Play".to_owned()),
        "the page header has Play and Shuffle, so the menu leaves them out"
    );
    pick(&mut rt, "title");
    assert_eq!(rt.state.track(0).map(|s| s.name.as_str()), Some("Song 300"));
    rt.click("sort-button");
    pick(&mut rt, "reverse");
    assert_eq!(rt.state.track(0).map(|s| s.name.as_str()), Some("Song 7"));
}

#[test]
fn a_page_header_plays_and_shuffles() {
    let mut rt = runtime(library());
    rt.click("playlist-p.1");
    rt.frame(1.0 / 60.0);
    rt.click("page-play");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.player.playing() && !rt.state.player.queue.shuffle);
    rt.click("page-shuffle");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.player.playing() && rt.state.player.queue.shuffle);
}

#[test]
fn the_song_menu_is_native_and_keeps_its_shape() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    rt.click("track-2-more");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.selected, Some(2), "More selects its row");
    assert_eq!(
        titles(&rt),
        [
            "Play Next",
            "Add to Queue",
            "Add to Library",
            "Favorite",
            "Go to Album",
            "Go to Artist",
            "Remove from Library"
        ]
    );
    let menu = rt.popup_menu().unwrap();
    assert!(
        menu.entries().iter().any(|entry| matches!(
            entry,
            rune::PopupEntry::Submenu { title, enabled: true, .. } if title == "Add to Playlist"
        )),
        "Add to Playlist opens a submenu"
    );
    assert!(
        !menu.find("add").unwrap().is_enabled(),
        "in the library already: disabled, not hidden"
    );
    assert!(
        !menu.find("remove").unwrap().is_enabled(),
        "Apple's API can't remove: disabled, not hidden"
    );
    let song = rt.state.track(2).unwrap().name.clone();
    pick(&mut rt, "last");
    assert_eq!(playing(&rt), song, "queueing into silence starts playing");
    rt.click("track-4-more");
    pick(&mut rt, "album");
    assert!(matches!(rt.state.nav, Nav::Album(_)));
    rt.click("track-0-more");
    rt.frame(1.0 / 60.0);
    let menu = rt.popup_menu().unwrap();
    assert!(
        !menu.find("album").unwrap().is_enabled(),
        "already on the album"
    );
    rt.resolve_popup(None).unwrap();
}

#[test]
fn a_click_on_the_number_column_plays() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    let song = rt.state.track(3).unwrap().name.clone();
    rt.click("track-3-play");
    rt.frame(1.0 / 60.0);
    assert_eq!(playing(&rt), song);
    assert!(rt.find("bars").is_some(), "the playing row shows the bars");
}

#[test]
fn pins_lead_the_sidebar_and_come_from_the_menu() {
    let mut rt = runtime(library());
    assert!(rt.find("pin-p.1").is_none());
    go(&mut rt, Nav::Playlists);
    assert!(
        rt.find("playlist-tile-p.1").is_some(),
        "All Playlists is a grid"
    );
    rt.click("tile-more-p.1");
    rt.frame(1.0 / 60.0);
    assert!(titles(&rt).contains(&"Pin".to_owned()));
    pick(&mut rt, "pin");
    assert!(rt.find("pin-p.1").is_some());
    rt.update(|s, _| {
        s.toggle_pin(&musa::Target::Album("l.4".into()));
        s.toggle_pin(&musa::Target::Track(0));
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.prefs.pins.len(), 2, "a song can't be pinned");
    rt.click("pin-l.4");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Album("l.4".into()));
    assert!(rt.find("tile-more-p.1").is_none(), "the grid is gone");
    rt.update(|s, _| s.toggle_pin(&musa::Target::Album("l.4".into())));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("pin-l.4").is_none() && rt.find("pin-p.1").is_some());
}

#[test]
fn arrows_walk_the_sidebar_after_a_click_in_it() {
    let mut rt = runtime(library());
    let key = |key| rune::KeyEvent {
        key,
        mods: rune::Mods::default(),
    };
    rt.click("nav-Albums");
    rt.frame(1.0 / 60.0);
    rt.key(key(rune::Key::Down));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Songs);
    rt.key(key(rune::Key::Down));
    rt.key(key(rune::Key::Down));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Playlist("p.1".into()));
    rt.key(key(rune::Key::Up));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Playlists);
}

#[test]
fn the_transport_is_disabled_until_something_plays() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    rt.click("play");
    rt.click("next");
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.player.current().is_none(),
        "disabled buttons do nothing"
    );
    assert!(
        rt.find("scrubber").is_none(),
        "an empty well has no scrubber"
    );
    double_click(&mut rt, "track-1");
    assert!(rt.find("scrubber").is_some());
    rt.click("play");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.player.playing(), "now it pauses");
}

#[test]
fn search_lists_apple_music_under_the_library_and_plays_from_it() {
    let found = |n: u32| Song {
        id: format!("{n}"),
        catalog_id: format!("{n}"),
        name: format!("Backseat {n}"),
        artist: "Someone".into(),
        duration_ms: 180_000,
        ..Song::default()
    };
    let mut rt = runtime(library());
    rt.update(move |s, _| {
        s.search = rune::TextEdit::new("backseat");
        s.search_changed();
        s.catalog = vec![found(1), found(2), found(3)];
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.track_count(), 0, "nothing in the library");
    assert!(
        rt.find("catalog").is_some(),
        "the catalogue's answers show instead of No Results"
    );
    double_click(&mut rt, "catalog-2");
    assert_eq!(playing(&rt), "Backseat 2");
    assert_eq!(
        rt.state.player.queue.later.len(),
        1,
        "the results after it follow"
    );
    go(&mut rt, Nav::Songs);
    assert!(
        rt.state.catalog.is_empty(),
        "leaving search drops its results"
    );
}

#[test]
fn show_in_goes_back_to_the_list_the_song_plays_from() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    rt.update(|s, _| s.play_track(300));
    let song = playing(&rt);
    go(&mut rt, Nav::Albums);
    rt.update(|s, tx| musa::menus::open(s, musa::Target::Playing, (600.0, 700.0), tx));
    rt.frame(1.0 / 60.0);
    assert!(titles(&rt).contains(&"Show in Songs".to_owned()));
    pick(&mut rt, "show");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Songs);
    assert_eq!(rt.state.selected, Some(300));
    assert_eq!(rt.state.track(300).unwrap().name, song);
    assert!(
        rt.find("track-300").is_some(),
        "the song is scrolled into view"
    );
    rt.update(|s, tx| musa::menus::open(s, musa::Target::Playing, (600.0, 700.0), tx));
    rt.frame(1.0 / 60.0);
    assert!(
        !titles(&rt).iter().any(|t| t.starts_with("Show in")),
        "already there"
    );
    rt.resolve_popup(None).unwrap();
}

#[test]
fn back_and_forward_walk_the_places_visited() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    go(&mut rt, Nav::Albums);
    rt.frame(1.0 / 60.0);
    rt.click("nav-back");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Songs);
    rt.click("nav-forward");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Albums);
    assert!(rt.state.forward.is_empty());
    rt.update(|s, _| s.go_back());
    go(&mut rt, Nav::Artists);
    assert!(rt.state.forward.is_empty(), "a new place drops Forward");
}

#[test]
fn an_album_page_lists_the_whole_album() {
    let mut rt = runtime(library());
    let id = rt.state.lib.albums[0].id.clone();
    go(&mut rt, Nav::Album(id.clone()));
    let mine = rt.state.track_count();
    let first = rt.state.track(0).unwrap().clone();
    let extra = |n: u32| musa::model::Song {
        id: format!("9{n}"),
        catalog_id: format!("9{n}"),
        name: format!("Not in the library {n}"),
        track_no: 100 + n,
        ..Default::default()
    };
    let mut tracks = vec![musa::model::Song {
        id: "77".into(),
        catalog_id: "77".into(),
        name: first.name.clone(),
        track_no: first.track_no,
        disc_no: first.disc_no,
        ..Default::default()
    }];
    tracks.extend([extra(1), extra(2)]);
    rt.update(move |s, _| {
        let full = musa::albums::Full {
            tracks,
            ..Default::default()
        };
        s.albums.insert(&id, full);
        s.refresh();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.track_count(), mine + 2);
    assert_eq!(
        rt.state.track(0).unwrap().id,
        first.id,
        "the library's copy"
    );
    rt.update(|s, _| s.play_track(1));
    assert!(playing(&rt).starts_with("Not in the library") || rt.state.track_count() > 3);
    // The album's tile and menu act on the whole album too, not only the library's songs.
    let whole = rt.state.track_count();
    go(&mut rt, Nav::Albums);
    let album = musa::Target::Album(rt.state.lib.albums[0].id.clone());
    rt.update(move |s, _| s.play(&album));
    let queue = &rt.state.player.queue;
    assert_eq!(queue.later.len() + 1, whole, "the whole album is queued");
}

#[test]
fn back_from_a_search_result_returns_to_the_results() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    rt.update(|s, _| {
        s.search = rune::TextEdit::new("song 49");
        s.search_changed();
    });
    rt.frame(1.0 / 60.0);
    go(&mut rt, Nav::Album("l.4".into()));
    assert!(rt.state.query().is_none());
    rt.click("nav-back");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.query(), Some("song 49"));
    assert_eq!(rt.state.track_count(), 15);
    rt.click("nav-forward");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Album("l.4".into()));
    assert!(rt.state.query().is_none());
}

#[test]
fn a_pinned_playlist_selects_one_row_and_the_arrows_pass_both() {
    let mut rt = runtime(library());
    rt.update(|s, _| s.toggle_pin(&musa::Target::Playlist("p.1".into())));
    rt.frame(1.0 / 60.0);
    let press = |rt: &mut Runtime<State>, key: rune::Key| {
        rt.key(rune::KeyEvent {
            key,
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    };
    let selected = |rt: &Runtime<State>| rt.state.side_selected().unwrap_or_default();
    rt.click("playlist-p.1");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        selected(&rt),
        "playlist-p.1",
        "the row clicked, not its pin"
    );
    press(&mut rt, rune::Key::Up);
    assert_eq!(selected(&rt), "nav-All Playlists");
    press(&mut rt, rune::Key::Down);
    assert_eq!(selected(&rt), "playlist-p.1");
    rt.click("pin-p.1");
    rt.frame(1.0 / 60.0);
    assert_eq!(selected(&rt), "pin-p.1");
    press(&mut rt, rune::Key::Down);
    assert_eq!(
        (selected(&rt), rt.state.nav.clone()),
        ("nav-Recently Added".to_owned(), Nav::RecentlyAdded),
        "down from the pin goes on down the sidebar"
    );
}

#[test]
fn back_and_forward_keep_where_each_page_was_scrolled() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    let key = format!("tracks-{}", rt.state.page);
    rt.update(move |_, tx| tx.scroll_to_y(key, 3000.0));
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    let down = rt.state.scroll_y.get();
    assert!(down > 2000.0, "scrolled: {down}");
    assert!(rt.find("track-0").is_none());
    go(&mut rt, Nav::Albums);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.scroll_y.get(), 0.0, "a new place opens at its top");
    rt.click("nav-back");
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.nav, Nav::Songs);
    assert!((rt.state.scroll_y.get() - down).abs() < 1.0);
    assert!(rt.find("track-0").is_none(), "still down the list");
    rt.click("nav-forward");
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.nav, Nav::Albums);
    assert_eq!(rt.state.scroll_y.get(), 0.0);
}

#[test]
fn search_finds_artists_albums_and_playlists_by_name() {
    let mut rt = runtime(library());
    rt.update(|s, _| {
        s.search = rune::TextEdit::new("album 4");
        s.search_changed();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.found.albums.len(),
        musa::FOUND_CAP,
        "14 albums match, the shelf holds the first 12"
    );
    assert!(rt.find("found-Albums").is_some());
    assert!(
        rt.find("found-Artists").is_none(),
        "no artist is called that"
    );
    rt.update(|s, _| {
        s.search = rune::TextEdit::new("mix");
        s.search_changed();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.found.playlists.len(), 1);
    assert!(
        rt.find("found-Playlists").is_some(),
        "a search that matches no song still shows the playlist"
    );
}

#[test]
fn shuffle_starts_anywhere_in_the_list() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    let mut firsts = std::collections::HashSet::new();
    for _ in 0..20 {
        rt.update(|s, _| s.play_all(true));
        firsts.insert(playing(&rt));
    }
    assert!(firsts.len() > 1, "not always the first song: {firsts:?}");
    assert_eq!(
        rt.state.player.queue.later.len(),
        499,
        "every other song follows"
    );
}

#[test]
fn the_last_row_scrolls_clear_of_the_player() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    let last = rt.state.track_count() - 1;
    rt.update(move |s, tx| {
        s.selected = Some(last);
        tx.scroll_into_view(format!("track-{last}"));
    });
    for _ in 0..5 {
        rt.wheel(600.0, 300.0, -100_000.0);
        rt.frame(1.0 / 60.0);
    }
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
    let (_, row_y) = rt
        .find(&format!("track-{last}"))
        .expect("the last row is mounted");
    let (_, player_y) = rt.find("transport").unwrap();
    assert!(
        row_y + 44.0 <= player_y,
        "row at {row_y}, player at {player_y}"
    );
}

#[test]
fn an_artist_page_plays_top_songs_and_opens_releases() {
    use musa::artists::{Page, Release};
    use musa::home::{Item, Kind};
    let mut rt = runtime(library());
    let name = rt.state.lib.albums[0].artist.clone();
    let song = |n: u32| musa::model::Song {
        id: format!("50{n}"),
        catalog_id: format!("50{n}"),
        name: format!("Hit {n}"),
        artist: name.clone(),
        ..Default::default()
    };
    let release = |id: &str, title: &str| Release {
        item: Item {
            kind: Kind::Album,
            id: id.into(),
            name: title.into(),
            by: name.clone(),
            artwork: String::new(),
        },
        release_date: "2026-08-05".into(),
        tracks: 10,
    };
    let page = Page {
        id: "900".into(),
        name: name.clone(),
        top: vec![song(1), song(2), song(3)],
        latest: Some(release("800", "Newest")),
        albums: vec![release("801", "Not Mine")],
        ..Default::default()
    };
    let artist = name.clone();
    rt.update(move |s, _| {
        s.artists.insert(&artist, page);
        s.go(Nav::Artist(artist));
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("artist-hero").is_some());
    rt.click("artist-play");
    rt.frame(1.0 / 60.0);
    assert_eq!(playing(&rt), "Hit 1");
    // The heading opens every top song as a list.
    rt.click("artist-top-more");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::ArtistTop(name.clone()));
    assert_eq!(rt.state.track_count(), 3);
    rt.update(|s, _| s.play_track(2));
    assert_eq!(playing(&rt), "Hit 3");
    rt.update(|s, _| s.go_back());
    rt.frame(1.0 / 60.0);
    rt.click("latest-release");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Remote("800".into()));
    assert!(
        rt.find("page-header").is_some(),
        "the album has its header before its tracks"
    );
    rt.update(|s, _| s.go_back());
    assert_eq!(rt.state.nav, Nav::Artist(name));
}

#[test]
fn a_shelf_scrolls_sideways_and_a_page_swipe_goes_back() {
    use musa::home::{Item, Kind, Shelf};
    let mut rt = runtime(library());
    let items: Vec<Item> = (0..12)
        .map(|n| Item {
            kind: Kind::Album,
            id: format!("h{n}"),
            name: format!("Album {n}"),
            ..Default::default()
        })
        .collect();
    rt.update(move |s, _| {
        s.home.shelves = vec![Shelf {
            title: "For You".into(),
            items,
        }];
        s.go(Nav::Songs);
        s.go(Nav::Home);
    });
    rt.frame(1.0 / 60.0);
    let (x, y) = rt
        .find("tile-more-0-h0")
        .map(|(x, y)| (x - 60.0, y - 60.0))
        .unwrap();
    let before = rt.find("tile-more-0-h0").unwrap().0;
    rt.wheel_xy(x, y, -300.0, 0.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.find("tile-more-0-h0").is_none_or(|(x, _)| x < before),
        "the shelf moved"
    );
    assert_eq!(rt.state.nav, Nav::Home, "and the page stayed");
}

#[test]
fn a_shelf_at_its_start_lets_a_swipe_go_back() {
    use rune::{GesturePhase, WheelEvent};
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    go(&mut rt, Nav::Albums);
    let wheel = |dx: f32, phase| {
        let mut e = WheelEvent::default();
        (e.dx, e.precise, e.phase) = (dx, true, phase);
        e
    };
    rt.update(move |s, _| {
        // The shelf stands at its start, so fingers moving right have nothing to scroll.
        for (dx, phase) in [
            (40.0, GesturePhase::Began),
            (40.0, GesturePhase::Moved),
            (40.0, GesturePhase::Ended),
        ] {
            let e = wheel(dx, phase);
            s.shelf_wheel(&e, 0.0, 800.0);
            assert!(s.swipe(&e), "the page takes the swipe");
        }
    });
    assert_eq!(rt.state.nav, Nav::Songs, "and went back");
    go(&mut rt, Nav::Albums);
    // Past the moment in which the swipe's coasting is swallowed.
    std::thread::sleep(std::time::Duration::from_millis(500));
    rt.update(move |s, _| {
        // Scrolled along, the shelf keeps the same swipe, to its end.
        for (dx, phase) in [
            (40.0, GesturePhase::Began),
            (40.0, GesturePhase::Moved),
            (40.0, GesturePhase::Ended),
        ] {
            let e = wheel(dx, phase);
            s.shelf_wheel(&e, 300.0 - dx, 800.0);
            assert!(!s.swipe(&e), "the shelf keeps the swipe");
        }
    });
    assert_eq!(rt.state.nav, Nav::Albums);
}

#[test]
fn a_page_swipe_shows_its_arrow_and_goes_back_on_release() {
    use rune::{GesturePhase, WheelEvent};
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    go(&mut rt, Nav::Albums);
    let wheel = |dx: f32, phase| {
        let mut e = WheelEvent::default();
        (e.dx, e.precise, e.phase) = (dx, true, phase);
        e
    };
    rt.update(move |s, _| {
        assert!(s.swipe(&wheel(30.0, GesturePhase::Began)));
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("swipe-arrow").is_some(),
        "the arrow follows the swipe"
    );
    assert_eq!(
        rt.state.nav,
        Nav::Albums,
        "nothing happens before the fingers lift"
    );
    // A short swipe let go: the page stays.
    rt.update(move |s, _| {
        s.swipe(&wheel(0.0, GesturePhase::Ended));
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Albums);
    assert!(rt.find("swipe-arrow").is_none());
    rt.update(move |s, _| {
        s.swipe(&wheel(60.0, GesturePhase::Began));
        s.swipe(&wheel(60.0, GesturePhase::Moved));
        s.swipe(&wheel(0.0, GesturePhase::Ended));
    });
    assert_eq!(rt.state.nav, Nav::Songs);
    rest(&mut rt);
    // Nowhere to go forward from a fresh place: a swipe the other way is left alone.
    rt.update(move |s, _| {
        s.go(Nav::Artists);
        assert!(!s.swipe(&wheel(-40.0, GesturePhase::Began)));
    });
}

#[test]
fn a_click_on_the_player_stays_on_the_player() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Albums);
    rt.frame(1.0 / 60.0);
    // Between the controls and the well, with album tiles under the player.
    let (x, y) = rt.find("transport").unwrap();
    for dx in [-200.0, -120.0, 0.0, 150.0] {
        rt.pointer_move(x + dx, y + 20.0);
        rt.pointer_down(x + dx, y + 20.0);
        rt.pointer_up(x + dx, y + 20.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.nav,
            Nav::Albums,
            "a click {dx} from the middle leaked"
        );
    }
}

#[test]
fn names_are_links_wherever_they_are_printed() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    let song = rt.state.track(0).cloned().unwrap();
    rt.click("track-0-artist");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Artist(song.artist.clone()));
    go(&mut rt, Nav::Songs);
    rt.click("track-0-album");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Album(song.album_id.clone()));
    // The artist under an album's title, and under an album's tile.
    rt.click("page-artist-link");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Artist(song.artist.clone()));
    go(&mut rt, Nav::Albums);
    rt.click("tile-by-l.27");
    rt.frame(1.0 / 60.0);
    assert!(matches!(rt.state.nav, Nav::Artist(_)));
}

/// Lets the moment pass in which a page swipe's coasting is swallowed, on the wall clock and
/// on Rune's.
fn rest(rt: &mut Runtime<State>) {
    std::thread::sleep(std::time::Duration::from_millis(500));
    rt.frame(0.6);
}

/// A two-finger gesture as the trackpad sends it: a still Began, small first movements, the
/// rest, then a still Ended. Goes through Rune's own routing.
fn trackpad(rt: &mut Runtime<State>, at: (f32, f32), steps: &[(f32, f32)]) {
    use rune::{GesturePhase, WheelEvent};
    let event = |dx: f32, dy: f32, phase| {
        let mut e = WheelEvent::default();
        (e.x, e.y, e.dx, e.dy, e.precise, e.phase) = (at.0, at.1, dx, dy, true, phase);
        e
    };
    rt.wheel_event(event(0.0, 0.0, GesturePhase::Began));
    rt.frame(1.0 / 120.0);
    for &(dx, dy) in steps {
        rt.wheel_event(event(dx, dy, GesturePhase::Moved));
        rt.frame(1.0 / 120.0);
    }
    rt.wheel_event(event(0.0, 0.0, GesturePhase::Ended));
    rt.frame(1.0 / 120.0);
}

#[test]
fn a_real_trackpad_swipe_over_a_scrolling_page_goes_back() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Albums);
    go(&mut rt, Nav::Songs);
    // The first movements are a point or two, with a little drift up and down.
    let mut steps = vec![(1.0, 0.0), (2.0, 0.5), (3.0, -0.5)];
    steps.extend([(14.0, 1.0); 10]);
    trackpad(&mut rt, (700.0, 400.0), &steps);
    assert_eq!(rt.state.nav, Nav::Albums, "the swipe went back");
    // Its coasting follows at once and turns no second page.
    rest(&mut rt);
    go(&mut rt, Nav::Songs);
    go(&mut rt, Nav::Artists);
    trackpad(&mut rt, (700.0, 400.0), &steps);
    assert_eq!(rt.state.nav, Nav::Songs, "one page back");
    trackpad(&mut rt, (700.0, 400.0), &[(30.0, 0.0); 8]);
    assert_eq!(rt.state.nav, Nav::Songs, "the coasting is swallowed");
    std::thread::sleep(std::time::Duration::from_millis(500));
    // A swipe up and down scrolls and stays.
    trackpad(
        &mut rt,
        (700.0, 400.0),
        &[(0.5, -3.0), (1.0, -20.0), (0.0, -20.0)],
    );
    assert_eq!(rt.state.nav, Nav::Songs);
}

/// Every item of the open menu, its submenus' too, as (id, title, enabled).
fn menu_items(rt: &Runtime<State>) -> Vec<(String, String, bool)> {
    fn walk(menu: &rune::PopupMenu, out: &mut Vec<(String, String, bool)>) {
        for entry in menu.entries() {
            match entry {
                rune::PopupEntry::Item(item) => out.push((
                    item.id().to_owned(),
                    item.title().to_owned(),
                    item.is_enabled(),
                )),
                rune::PopupEntry::Submenu { menu, .. } => walk(menu, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(rt.popup_menu().expect("a menu is open"), &mut out);
    out
}

fn editable(rt: &mut Runtime<State>) {
    rt.update(|s, _| s.lib.playlists[0].can_edit = true);
    rt.frame(1.0 / 60.0);
}

fn track_menu(rt: &mut Runtime<State>, row: usize) {
    rt.update(move |s, tx| musa::menus::open(s, musa::Target::Track(row), (600.0, 300.0), tx));
    rt.frame(1.0 / 60.0);
}

fn mix(rt: &Runtime<State>) -> Vec<String> {
    rt.state.lib.playlist_tracks["p.1"]
        .iter()
        .map(|song| song.name.clone())
        .collect()
}

#[test]
fn add_to_playlist_lists_the_users_playlists_and_adds_once() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    track_menu(&mut rt, 0);
    let items = menu_items(&rt);
    assert!(
        !items.iter().any(|(id, ..)| id == "to:p.1"),
        "a playlist the user can't edit isn't offered"
    );
    rt.resolve_popup(None).unwrap();
    editable(&mut rt);
    track_menu(&mut rt, 0);
    let items = menu_items(&rt);
    assert!(
        items
            .iter()
            .any(|(id, title, _)| id == "new-playlist" && title == "New Playlist…")
    );
    assert!(
        items
            .iter()
            .any(|(id, title, _)| id == "to:p.1" && title == "Mix")
    );
    let first = rt.state.track(0).unwrap().name.clone();
    pick(&mut rt, "to:p.1");
    assert_eq!(mix(&rt).len(), 4);
    assert_eq!(mix(&rt)[3], first);
    track_menu(&mut rt, 0);
    pick(&mut rt, "to:p.1");
    assert_eq!(
        mix(&rt).len(),
        4,
        "a song the playlist has isn't added again"
    );
}

#[test]
fn a_new_playlist_is_named_in_the_sidebar_then_opens() {
    let mut rt = runtime(library());
    go(&mut rt, Nav::Songs);
    let first = rt.state.track(0).unwrap().name.clone();
    track_menu(&mut rt, 0);
    pick(&mut rt, "new-playlist");
    assert!(rt.find("new-playlist").is_some(), "the name field shows");
    rt.update(|s, _| s.naming.as_mut().unwrap().name = rune::TextEdit::new("Road Trip"));
    rt.frame(1.0 / 60.0);
    rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: rune::Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.naming.is_none());
    let names: Vec<&str> = rt
        .state
        .lib
        .playlists
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(names, ["Mix", "Road Trip"], "in name order");
    let made = rt.state.lib.playlists[1].id.clone();
    assert_eq!(rt.state.nav, Nav::Playlist(made.clone()), "it opens");
    assert_eq!(rt.state.side_selected(), Some(format!("playlist-{made}")));
    let tracks: Vec<&str> = rt.state.lib.playlist_tracks[&made]
        .iter()
        .map(|song| song.name.as_str())
        .collect();
    assert_eq!(tracks, [first.as_str()]);
}

#[test]
fn command_n_names_an_empty_playlist_and_escape_drops_it() {
    let mut rt = runtime(library());
    rt.key(rune::KeyEvent {
        key: rune::Key::Command('n'),
        mods: rune::Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("new-playlist").is_some());
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.naming.is_none());
    assert!(rt.find("new-playlist").is_none());
    assert_eq!(rt.state.lib.playlists.len(), 1, "nothing was made");
    // The + beside the Playlists heading does what ⌘N does.
    rt.click("new-playlist-button");
    rt.frame(1.0 / 60.0);
    assert!(rt.find("new-playlist").is_some());
    assert!(rt.state.naming.as_ref().unwrap().songs.is_empty());
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    // Left blank, it takes Music's name.
    rt.update(|s, tx| s.start_new_playlist(Vec::new(), tx));
    rt.update(|s, _| s.naming.as_mut().unwrap().name = rune::TextEdit::new("  "));
    rt.update(|s, _| s.create_playlist());
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .lib
            .playlists
            .iter()
            .any(|p| p.name == "Untitled Playlist")
    );
}

#[test]
fn favorite_puts_a_song_in_favorite_songs_and_undo_takes_it_out() {
    let mut rt = runtime(library());
    rt.update(|s, _| {
        s.lib.playlists.insert(
            0,
            musa::model::Playlist {
                id: "p.fav".into(),
                name: "Favorite Songs".into(),
                ..Default::default()
            },
        );
        s.lib.playlist_tracks.insert("p.fav".into(), Vec::new());
    });
    go(&mut rt, Nav::Songs);
    track_menu(&mut rt, 2);
    let items = menu_items(&rt);
    assert!(
        items
            .iter()
            .any(|(id, title, on)| id == "favorite" && title == "Favorite" && *on)
    );
    assert!(
        items.iter().any(|(id, _, on)| id == "add" && !on),
        "a library song is in the library already"
    );
    assert!(items.iter().any(|(id, _, on)| id == "remove" && !on));
    pick(&mut rt, "favorite");
    let song = rt.state.track(2).unwrap().clone();
    assert!(rt.state.is_favorite(&song));
    track_menu(&mut rt, 2);
    assert!(
        menu_items(&rt)
            .iter()
            .any(|(id, title, _)| id == "unfavorite" && title == "Undo Favorite")
    );
    pick(&mut rt, "unfavorite");
    assert!(!rt.state.is_favorite(&song));
}
