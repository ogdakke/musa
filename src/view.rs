//! The views. Under `rune dev`, edits to function bodies in this file patch live.

use std::borrow::Cow;

use rune::{Color, Cx, El, GrowthSpec, ScrollSpec, SurfaceFit, TextStyle, col, el, row, text};
use rune_kit::shell::{Sidebar, SidebarRow, SidebarSection, SplitView, Toolbar};
use rune_kit::{Kit, ScrollBar, TextInput};

use crate::art::Size;
use crate::model::Song;
use crate::musickit::AuthStatus;
use crate::{Account, Nav, State};

const ROW_H: f32 = 44.0;
const TILE: f32 = 160.0;
const TILE_H: f32 = 206.0;

/// The kit for a colour scheme. Built once per scheme and kept, so row closures can hold it.
fn kit(dark: bool) -> &'static Kit {
    thread_local! {
        static KITS: [&'static Kit; 2] =
            [Box::leak(Box::new(Kit::neutral(false))), Box::leak(Box::new(Kit::neutral(true)))];
    }
    KITS.with(|kits| kits[usize::from(dark)])
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = kit(cx.system_dark());
    if s.lib.is_empty() {
        return welcome(s, k);
    }
    let main = if s.query().is_some() {
        track_page(s, k)
    } else {
        match &s.nav {
            Nav::Songs | Nav::Album(_) | Nav::Playlist(_) => track_page(s, k),
            Nav::Artists => artists(s, k),
            Nav::RecentlyAdded | Nav::Albums | Nav::Artist(_) => album_grid(s, k),
        }
    };
    let search = TextInput::new(&s.search)
        .placeholder("Search")
        .width(Some(220.0))
        .on_edit(|s: &mut State| &mut s.search)
        .on_change(|s: &mut State, _| s.refresh())
        .build(k)
        .key("search");
    SplitView::new(main)
        .sidebar(&s.sidebar, |s: &mut State| &mut s.sidebar, sidebar(s, k))
        .toolbar(Toolbar::new().title(title(s)).trailing(search))
        .titlebar_inset(cx.titlebar_inset())
        .build(k)
}

fn title(s: &State) -> String {
    if s.query().is_some() {
        return "Search".to_owned();
    }
    match &s.nav {
        Nav::RecentlyAdded => "Recently Added".to_owned(),
        Nav::Artists => "Artists".to_owned(),
        Nav::Albums => "Albums".to_owned(),
        Nav::Songs => "Songs".to_owned(),
        Nav::Artist(name) => name.clone(),
        Nav::Album(id) => s.lib.album(id).map(|a| a.name.clone()).unwrap_or_default(),
        Nav::Playlist(id) => s
            .lib
            .playlist(id)
            .map(|p| p.name.clone())
            .unwrap_or_default(),
    }
}

/// A square of artwork, or a placeholder of the same size until it loads.
fn artwork(s: &State, k: &Kit, url: &str, size: Size, side: f32, radius: f32) -> El {
    let frame = el().size(side, side).radius(radius).fill(k.c.layer_02);
    match s.art.get(url, size) {
        Some(image) => frame.pixels_fit(image.pixels(), SurfaceFit::Fill),
        None => frame,
    }
}

fn sidebar(s: &State, k: &'static Kit) -> El {
    let browsing = s.query().is_none();
    let nav_row = |label: &str, nav: Nav| {
        let selected = browsing && s.nav == nav;
        SidebarRow::new(label)
            .selected(selected)
            .on_select(move |s: &mut State, _| s.go(nav.clone()))
            .build(k)
            .key(format!("nav-{label}"))
    };
    let library = SidebarSection::new("Library")
        .row(nav_row("Recently Added", Nav::RecentlyAdded))
        .row(nav_row("Artists", Nav::Artists))
        .row(nav_row("Albums", Nav::Albums))
        .row(nav_row("Songs", Nav::Songs));
    let playlists = SidebarSection::new("Playlists").rows(s.lib.playlists.iter().map(|p| {
        let nav = Nav::Playlist(p.id.clone());
        SidebarRow::new(p.name.clone())
            .avatar(artwork(s, k, &p.artwork, Size::Thumb, 20.0, 4.0))
            .selected(browsing && s.nav == nav)
            .on_select(move |s: &mut State, _| s.go(nav.clone()))
            .build(k)
            .key(format!("playlist-{}", p.id))
    }));
    let mut sidebar = Sidebar::new()
        .label("Library")
        .section(library)
        .section(playlists);
    let status = match (&s.sync_error, s.syncing) {
        (Some(err), _) => Some(format!("Sync failed: {err}")),
        (None, true) => Some("Syncing…".to_owned()),
        (None, false) => None,
    };
    if let Some(status) = status {
        sidebar = sidebar.footer(
            text(status)
                .key("sync-status")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .px(12.0)
                .py(8.0),
        );
    }
    sidebar.build(k)
}

fn duration(ms: u32) -> String {
    let seconds = ms / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn track_row(s: &State, k: &Kit, song: &Song, i: usize) -> El {
    let titles = col()
        .grow(3.0)
        .min_w(0.0)
        .gap(1.0)
        .child(
            text(song.name.clone())
                .font(k.ty.body)
                .color(k.c.text_base)
                .truncate(),
        )
        .child(
            text(song.artist.clone())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        );
    row()
        .key(format!("track-{i}"))
        .w_full()
        .h(ROW_H)
        .px(20.0)
        .gap(12.0)
        .center_y()
        .hover(k.c.hover)
        .child(artwork(s, k, &song.artwork, Size::Thumb, 32.0, 4.0))
        .child(titles)
        .child(
            text(song.album.clone())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .grow(2.0)
                .min_w(0.0),
        )
        .child(
            text(duration(song.duration_ms))
                .font(k.ty.small.features("'tnum' 1"))
                .color(k.c.text_muted)
                .w(44.0),
        )
}

/// Artwork, name and a line of detail above an album's or playlist's tracks.
fn page_header(s: &State, k: &Kit) -> Option<El> {
    if s.query().is_some() {
        return None;
    }
    let count = s.track_count();
    let songs = if count == 1 {
        "1 song".to_owned()
    } else {
        format!("{count} songs")
    };
    let (art, name, detail) = match &s.nav {
        Nav::Album(id) => {
            let album = s.lib.album(id)?;
            (
                &album.artwork,
                &album.name,
                format!("{} · {songs}", album.artist),
            )
        }
        Nav::Playlist(id) => {
            let playlist = s.lib.playlist(id)?;
            (&playlist.artwork, &playlist.name, songs)
        }
        _ => return None,
    };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(
            text(name.clone())
                .font(TextStyle::new(26.0, 700.0))
                .color(k.c.text_base)
                .truncate(),
        )
        .child(
            text(detail)
                .font(k.ty.body)
                .color(k.c.text_muted)
                .truncate(),
        );
    Some(
        row()
            .key("page-header")
            .w_full()
            .px(20.0)
            .py(20.0)
            .gap(20.0)
            .items_end()
            .child(artwork(s, k, art, Size::Tile, 180.0, 8.0))
            .child(words),
    )
}

fn empty(k: &Kit, message: &str) -> El {
    col().w_full().py(60.0).center().child(
        text(message.to_owned())
            .font(k.ty.body)
            .color(k.c.text_muted),
    )
}

fn track_page(s: &State, k: &'static Kit) -> El {
    let count = s.track_count();
    let mut page = col()
        .key(format!("tracks-{}", s.rev))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if let Some(header) = page_header(s, k) {
        page = page.child(header);
    }
    if count == 0 {
        let message = if s.query().is_some() {
            "No songs match."
        } else {
            "No songs here yet."
        };
        return page.child(empty(k, message)).scroll_bar(k);
    }
    let rows = col()
        .key("track-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_H,
            |_: &State, i| Cow::Owned(format!("track-{i}")),
            move |s: &State, i| match s.track(i) {
                Some(song) => track_row(s, k, song, i),
                None => el().h(ROW_H),
            },
        )
        .virtual_rows_version(s.rev);
    page.child(rows).scroll_bar(k)
}

fn album_tile(s: &State, k: &Kit, i: usize) -> El {
    let Some(album) = s.grid.get(i).and_then(|&a| s.lib.albums.get(a as usize)) else {
        return el().size(TILE, TILE_H);
    };
    let id = album.id.clone();
    col()
        .key(format!("album-{}", album.id))
        .role("button")
        .label(album.name.clone())
        .size(TILE, TILE_H)
        .gap(2.0)
        .on_press(move |s: &mut State| s.go(Nav::Album(id.clone())))
        .child(artwork(s, k, &album.artwork, Size::Tile, TILE, 8.0))
        .child(
            text(album.name.clone())
                .font(k.ty.body)
                .color(k.c.text_base)
                .truncate()
                .w(TILE)
                .mt(6.0),
        )
        .child(
            text(album.artist.clone())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .w(TILE),
        )
}

fn album_grid(s: &State, k: &'static Kit) -> El {
    let page = col()
        .key(format!("grid-{}", s.rev))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(20.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if s.grid.is_empty() {
        return page.child(empty(k, "No albums here yet.")).scroll_bar(k);
    }
    let grid = col().key("album-grid").w_full().gap(20.0).virtual_grid(
        s.grid.len(),
        (TILE, TILE_H),
        |s: &State, i| match s.grid.get(i).and_then(|&a| s.lib.albums.get(a as usize)) {
            Some(album) => Cow::Owned(format!("album-{}", album.id)),
            None => Cow::Owned(format!("gone-{i}")),
        },
        move |s: &State, i| album_tile(s, k, i),
    );
    page.child(grid.virtual_rows_version(s.rev)).scroll_bar(k)
}

fn artists(s: &State, k: &'static Kit) -> El {
    let rows = col()
        .key("artist-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            s.lib.artists.len(),
            36.0,
            |s: &State, i| Cow::Owned(format!("artist-{}", s.lib.artists[i].id)),
            move |s: &State, i| {
                let artist = &s.lib.artists[i];
                let name = artist.name.clone();
                row()
                    .key(format!("artist-{}", artist.id))
                    .role("button")
                    .label(artist.name.clone())
                    .w_full()
                    .h(36.0)
                    .px(20.0)
                    .center_y()
                    .hover(k.c.hover)
                    .on_press(move |s: &mut State| s.go(Nav::Artist(name.clone())))
                    .child(
                        text(artist.name.clone())
                            .font(k.ty.body)
                            .color(k.c.text_base)
                            .truncate(),
                    )
            },
        );
    col()
        .key("artists")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows.virtual_rows_version(s.rev))
        .scroll_bar(k)
}

/// Shown while there is no library to draw: before connecting, and during the first sync.
fn welcome(s: &State, k: &Kit) -> El {
    let (status, action) = match (&s.account, s.syncing, &s.sync_error) {
        (_, _, Some(err)) => (format!("Couldn't load your library: {err}"), Some("Try again")),
        (_, true, _) | (Account::Connected, _, _) => ("Loading your library…".to_owned(), None),
        (Account::Disconnected(AuthStatus::Denied | AuthStatus::Restricted), ..) => (
            "Apple Music access is off for Musa. Turn it on in System Settings, Privacy & Security, Media & Apple Music."
                .to_owned(),
            Some("Try again"),
        ),
        (Account::Disconnected(_), ..) => ("Connect to see your library.".to_owned(), Some("Connect Apple Music")),
        (Account::Connecting, ..) => ("Connecting…".to_owned(), None),
        (Account::Failed(err), ..) => (format!("Couldn't connect: {err}"), Some("Try again")),
    };
    let mut body = col()
        .w_full()
        .h_full()
        .center()
        .gap(16.0)
        .padding(24.0)
        .fill(k.c.page)
        .window_drag()
        .child(
            text("Musa")
                .font(TextStyle::new(26.0, 700.0))
                .color(k.c.text_base),
        )
        .child(
            text(status)
                .key("status")
                .font(k.ty.body)
                .color(k.c.text_muted),
        );
    if let Some(label) = action {
        body = body.child(
            el().key("connect")
                .role("button")
                .label(label)
                .focusable(true)
                .px(14.0)
                .py(8.0)
                .radius(8.0)
                .fill(k.c.bg_accent)
                .on_press(|s: &mut State| s.connect())
                .child(text(label).font(k.ty.body_medium).color(Color::WHITE)),
        );
    }
    body
}
