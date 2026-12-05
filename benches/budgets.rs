//! The speed budgets from PLAN.md, measured against a made-up library of 50,000 songs.
//! `cargo bench` prints a table and fails if anything is over budget.
//!
//! Frames here are CPU time to build, lay out and paint-prepare a frame, headless. GPU time and
//! window creation are not included.

use std::time::Instant;

use musa::model::{Album, Artist, Playlist, Song};
use musa::musickit::AuthStatus;
use musa::prefs::SortKey;
use musa::store::{Snapshot, Store};
use musa::{Boot, Nav, State};
use rune::{Env, Runtime, TextEdit};

const SONGS: usize = 50_000;
const ALBUMS: usize = 5_000;
/// One frame at 120 Hz.
const FRAME_MS: f64 = 1000.0 / 120.0;

const WORDS: [&str; 16] = [
    "Harbour", "Lights", "Quiet", "Arcade", "Low", "Tide", "Morning", "Glass", "Paper", "Rivers",
    "Static", "Bloom", "Hollow", "Signal", "Violet", "North",
];

fn name(n: usize) -> String {
    format!(
        "{} {} {}",
        WORDS[n % 16],
        WORDS[(n / 16) % 16],
        WORDS[(n / 256) % 16]
    )
}

fn snapshot() -> Snapshot {
    let songs = (0..SONGS)
        .map(|n| {
            let album = n % ALBUMS;
            Song {
                id: format!("i.{n}"),
                name: name(n),
                artist: name(album / 5 + 7),
                album: name(album + 3),
                album_id: format!("l.{album}"),
                duration_ms: 120_000 + (n as u32 % 240) * 1000,
                track_no: (n / ALBUMS) as u32 + 1,
                disc_no: 1,
                genre: "Alternative".into(),
                release_date: "2024-03-01".into(),
                ..Song::default()
            }
        })
        .collect();
    let albums = (0..ALBUMS)
        .map(|a| Album {
            id: format!("l.{a}"),
            name: name(a + 3),
            artist: name(a / 5 + 7),
            date_added: format!("2026-{:02}-{:02}", a % 12 + 1, a % 28 + 1),
            release_date: "2024-03-01".into(),
            track_count: 10,
            genre: "Alternative".into(),
            ..Album::default()
        })
        .collect();
    let playlists = (0..200)
        .map(|p| Playlist {
            id: format!("p.{p}"),
            name: name(p + 11),
            ..Playlist::default()
        })
        .collect();
    let artists = (0..1000)
        .map(|a| Artist {
            id: format!("r.{a}"),
            name: name(a + 7),
        })
        .collect();
    Snapshot {
        songs,
        albums,
        playlists,
        artists,
        in_added_order: true,
        seen: Vec::new(),
    }
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn percentile(samples: &mut [f64], p: f64) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[((samples.len() - 1) as f64 * p) as usize]
}

struct Report {
    failed: bool,
}

impl Report {
    fn row(&mut self, what: &str, measured: f64, budget: f64) {
        let over = measured > budget;
        self.failed |= over;
        println!(
            "{what:<52} {measured:>9.2} ms   budget {budget:>6.1} ms   {}",
            if over { "OVER" } else { "ok" }
        );
    }
}

fn main() {
    let mut report = Report { failed: false };
    println!("{SONGS} songs, {ALBUMS} albums, 200 playlists, 1000 artists\n");

    // Cold launch, the part Musa controls: read the cache, build the library, draw a frame.
    let path = std::env::temp_dir().join(format!("musa-bench-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    {
        let mut store = Store::open(&path).expect("open cache");
        store.replace_library(&snapshot()).expect("fill cache");
        let tracks: Vec<Song> = snapshot().songs.into_iter().take(100).collect();
        store
            .replace_playlist_tracks("p.0", &tracks)
            .expect("fill playlist");
    }
    let start = Instant::now();
    let lib = Store::open(&path)
        .and_then(|store| musa::sync::load_library(&store))
        .expect("read cache");
    let read = ms(start);
    let _ = std::fs::remove_file(&path);
    assert_eq!(lib.songs.len(), SONGS);

    let dir = std::env::temp_dir().join(format!("musa-bench-art-{}", std::process::id()));
    let start = Instant::now();
    let mut rt: Runtime<State> = musa::app(
        move || Boot {
            lib,
            auth: AuthStatus::Authorized,
            prefs: musa::prefs::Prefs::in_memory(),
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
    let first_frame = ms(start);
    report.row("Launch: read cache and build library", read, 300.0);
    report.row("Launch: first frame, Recently Added", first_frame, 300.0);
    report.row("Launch: total", read + first_frame, 300.0);

    // Switching views.
    let playlist = Nav::Playlist("p.0".into());
    let album = Nav::Album("l.42".into());
    let artist = Nav::Artist(name(7));
    let views = [
        ("Songs", Nav::Songs),
        ("Albums", Nav::Albums),
        ("Artists", Nav::Artists),
        ("All Playlists", Nav::Playlists),
        ("a playlist", playlist),
        ("an album", album),
        ("an artist", artist),
        ("Recently Added", Nav::RecentlyAdded),
    ];
    for (label, nav) in views {
        let mut worst: f64 = 0.0;
        for _ in 0..5 {
            rt.update(|s, _| s.go(Nav::Artists));
            rt.frame(1.0 / 120.0);
            let nav = nav.clone();
            let start = Instant::now();
            rt.update(move |s, _| s.go(nav));
            rt.frame(1.0 / 120.0);
            worst = worst.max(ms(start));
        }
        report.row(&format!("Open {label}, worst of 5"), worst, FRAME_MS);
    }

    // Settings: its own window, drawn in its first frame. Closing hides it, so the first open
    // is the one that builds it.
    let start = Instant::now();
    rt.update(|s, tx| s.open_settings(tx));
    rt.with_window("settings", |window| window.frame(1.0 / 120.0))
        .expect("Settings opens");
    report.row("Open Settings, first time", ms(start), FRAME_MS);

    // Search: filter and draw, per keystroke.
    let mut worst_filter: f64 = 0.0;
    let mut worst_frame: f64 = 0.0;
    for query in [
        "h",
        "ha",
        "har",
        "harb",
        "harbour l",
        "harbour lights",
        "zzz",
        "tide low",
    ] {
        let start = Instant::now();
        let hits = rt.state.lib.search(query).len();
        worst_filter = worst_filter.max(ms(start));
        std::hint::black_box(hits);
        let start = Instant::now();
        rt.update(move |s, _| {
            s.search = TextEdit::new(query);
            s.refresh();
        });
        rt.frame(1.0 / 120.0);
        worst_frame = worst_frame.max(ms(start));
    }
    report.row(
        "Search: filter 50k songs, worst keystroke",
        worst_filter,
        10.0,
    );
    report.row(
        "Search: filter and draw, worst keystroke",
        worst_frame,
        10.0,
    );

    // Filtering and sorting the full song list, per keystroke or click.
    rt.update(|s, _| s.go(Nav::Songs));
    rt.frame(1.0 / 120.0);
    let mut worst: f64 = 0.0;
    for filter in ["h", "ha", "harbour", "harbour lights", ""] {
        let start = Instant::now();
        rt.update(move |s, _| {
            s.filter = TextEdit::new(filter);
            s.refresh();
        });
        rt.frame(1.0 / 120.0);
        worst = worst.max(ms(start));
    }
    report.row(
        "Filter Songs: filter and draw, worst keystroke",
        worst,
        FRAME_MS,
    );
    let mut worst: f64 = 0.0;
    for key in [
        SortKey::Title,
        SortKey::Artist,
        SortKey::Artist,
        SortKey::Album,
        SortKey::Time,
        SortKey::Time,
    ] {
        let start = Instant::now();
        rt.update(move |s, _| s.sort_by(key));
        rt.frame(1.0 / 120.0);
        worst = worst.max(ms(start));
    }
    rt.update(|s, _| s.sort_by(SortKey::Time));
    report.row(
        "Sort Songs: sort 50k and draw, worst column",
        worst,
        FRAME_MS,
    );

    // Scrolling the full song list and the album grid.
    for (label, nav) in [("Songs", Nav::Songs), ("Albums", Nav::Albums)] {
        rt.update(move |s, _| s.go(nav));
        rt.frame(1.0 / 120.0);
        let first = if label == "Songs" {
            "track-0".to_owned()
        } else {
            format!(
                "album-{}",
                rt.state.lib.albums[rt.state.grid[0] as usize].id
            )
        };
        let (first, remounts) = (first.as_str(), rt.stats.remounts);
        assert!(rt.find(first).is_some(), "{label} starts at the top");
        let mut frames = Vec::with_capacity(600);
        for i in 0..600 {
            let start = Instant::now();
            // A fast flick: 60 points a frame, with a burst every so often.
            rt.wheel(700.0, 400.0, if i % 50 < 5 { -400.0 } else { -60.0 });
            rt.frame(1.0 / 120.0);
            frames.push(ms(start));
        }
        assert!(
            rt.find(first).is_none(),
            "{label} scrolled away from the top"
        );
        println!(
            "  ({label}: {} rows remounted over 600 frames)",
            rt.stats.remounts - remounts
        );
        report.row(
            &format!("Scroll {label}: median frame"),
            percentile(&mut frames, 0.5),
            FRAME_MS,
        );
        report.row(
            &format!("Scroll {label}: 99th percentile frame"),
            percentile(&mut frames, 0.99),
            FRAME_MS,
        );
    }

    println!();
    if report.failed {
        println!("Over budget.");
        std::process::exit(1);
    }
    println!("Everything is inside its budget.");
}
