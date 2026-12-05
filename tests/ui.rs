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
        },
        tracks,
    )
}

fn runtime(lib: Library) -> Runtime<State> {
    let dir = std::env::temp_dir().join(format!("musa-ui-test-{}", std::process::id()));
    let mut rt = musa::app(
        move || Boot {
            lib,
            auth: AuthStatus::NotDetermined,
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
    rt.click("album-l.0");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.nav, Nav::Album("l.0".into()));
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
