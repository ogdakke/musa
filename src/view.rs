//! The views, built to the Musa design system (`design/README.md`). Under `rune dev`, edits to
//! function bodies in this file patch live.

use std::borrow::Cow;

use rune::{
    Color, Cx, El, GrowthSpec, Icon, ScrollSpec, SurfaceFit, col, el, icon, row, text, text_input,
};
use rune_kit::{Kit, ScrollBar};

use crate::art::Size;
use crate::model::Song;
use crate::musickit::AuthStatus;
use crate::theme::{Theme, icons, radius, size, space, type_};
use crate::{Account, Nav, State};

/// Tile height: artwork, then the title and one line under it.
const TILE_H: f32 = size::TILE + space::S1H + 16.0 + 1.0 + 15.0;
const HEAD_H: f32 = 24.0;

/// rune-kit's kit, used only for scroll bars. Built once per appearance.
fn kit(dark: bool) -> &'static Kit {
    thread_local! {
        static KITS: [&'static Kit; 2] =
            [Box::leak(Box::new(Kit::neutral(false))), Box::leak(Box::new(Kit::neutral(true)))];
    }
    KITS.with(|kits| kits[usize::from(dark)])
}

/// What a view needs to draw: the theme and the scroll bar kit for the current appearance.
#[derive(Clone, Copy)]
struct Look {
    t: &'static Theme,
    k: &'static Kit,
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let look = Look {
        t: Theme::get(dark),
        k: kit(dark),
    };
    let t = look.t;
    if let Some(message) = connect_message(s) {
        return col()
            .w_full()
            .h_full()
            .center()
            .fill(t.bg_window)
            .window_drag()
            .child(message.build(t));
    }
    let content = if s.query().is_some() {
        track_page(s, look)
    } else {
        match &s.nav {
            Nav::Songs | Nav::Album(_) | Nav::Playlist(_) => track_page(s, look),
            Nav::Artists => artists(s, look),
            Nav::RecentlyAdded | Nav::Albums | Nav::Artist(_) => album_grid(s, look),
        }
    };
    row()
        .w_full()
        .h_full()
        .fill(t.bg_window)
        .child(sidebar(s, look, cx.titlebar_inset()))
        .child(el().w(1.0).h_full().fill(t.separator))
        .child(col().grow(1.0).min_w(0.0).h_full().child(content))
}

fn page_title(s: &State) -> String {
    if s.query().is_some() {
        return "Search".to_owned();
    }
    match &s.nav {
        Nav::RecentlyAdded => "Recently Added".to_owned(),
        Nav::Artists => "Artists".to_owned(),
        Nav::Albums => "Albums".to_owned(),
        Nav::Songs => "Songs".to_owned(),
        Nav::Artist(name) => name.clone(),
        Nav::Album(_) | Nav::Playlist(_) => String::new(),
    }
}

/// The one large title of a view, above its list or grid.
fn title_block(t: &Theme, title: String) -> El {
    text(title)
        .key("page-title")
        .font(type_::LARGE_TITLE)
        .color(t.text_primary)
        .truncate()
        .px(space::S8)
        .pt(space::S6)
        .pb(space::S4)
}

/// A square of artwork with its hairline, or the placeholder until the image is ready.
fn artwork(s: &State, t: &Theme, url: &str, size: Size, side: f32, radius: f32) -> El {
    let frame = el()
        .size(side, side)
        .radius(radius)
        .fill(t.artwork_placeholder)
        .border(1.0, t.artwork_border);
    match s.art.get(url, size) {
        Some(image) => frame.pixels_fit(image.pixels(), SurfaceFit::Fill),
        None => frame,
    }
}

// ---------------------------------------------------------------- sidebar

fn search_field(s: &State, t: &Theme) -> El {
    let input = text_input(&s.search, type_::BODY)
        .key("search")
        .label("Search")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(t.text_primary)
        .placeholder("Search", t.text_secondary)
        .on_edit(|s: &mut State| &mut s.search)
        .on_input_change(|s: &mut State, _| s.refresh());
    row()
        .key("search-field")
        .w_full()
        .h(size::CONTROL)
        .px(space::S2)
        .gap(space::S1H)
        .radius(radius::MD)
        .fill(t.fill_control)
        .center_y()
        .child(icon(&icons::SEARCH, size::ICON).color(t.text_secondary))
        .child(input)
}

fn side_head(t: &Theme, title: &str) -> El {
    text(title.to_owned())
        .font(type_::SECTION)
        .color(t.text_secondary)
        .px(space::S2)
        .pt(space::S3)
        .pb(space::S1)
}

/// A sidebar row. Selects on mouse down, and has no hover state.
fn side_row(t: &Theme, key: String, lead: El, label: &str, selected: bool, nav: Nav) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .w_full()
        .h(size::SIDEBAR_ROW)
        .px(space::S2)
        .gap(space::S2)
        .radius(radius::SM)
        .center_y()
        .fill(if selected {
            t.fill_selected
        } else {
            Color::TRANSPARENT
        })
        .press_on_down()
        .on_press(move |s: &mut State| s.go(nav.clone()))
        .child(lead)
        .child(
            text(label.to_owned())
                .font(type_::BODY)
                .color(t.text_primary)
                .truncate(),
        )
}

fn sidebar(s: &State, look: Look, titlebar_inset: f32) -> El {
    let t = look.t;
    let browsing = s.query().is_none();
    let library: [(&str, &'static Icon, Nav); 4] = [
        ("Recently Added", &icons::CLOCK, Nav::RecentlyAdded),
        ("Artists", &icons::MIC, Nav::Artists),
        ("Albums", &icons::ALBUM, Nav::Albums),
        ("Songs", &icons::NOTE, Nav::Songs),
    ];
    let mut rows = col()
        .key("sidebar-rows")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(1.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    rows = rows.child(side_head(t, "Library"));
    for (label, glyph, nav) in library {
        let selected = browsing && s.nav == nav;
        let lead = icon(glyph, size::ICON).color(t.accent);
        rows = rows.child(side_row(
            t,
            format!("nav-{label}"),
            lead,
            label,
            selected,
            nav,
        ));
    }
    if !s.lib.playlists.is_empty() {
        rows = rows.child(side_head(t, "Playlists"));
    }
    for playlist in &s.lib.playlists {
        let nav = Nav::Playlist(playlist.id.clone());
        let selected = browsing && s.nav == nav;
        let lead = if playlist.artwork.is_empty() {
            icon(&icons::PLAYLIST, size::ICON).color(t.accent)
        } else {
            artwork(s, t, &playlist.artwork, Size::Thumb, 18.0, radius::XS)
        };
        rows = rows.child(side_row(
            t,
            format!("playlist-{}", playlist.id),
            lead,
            &playlist.name,
            selected,
            nav,
        ));
    }
    col()
        .key("sidebar")
        .w(size::SIDEBAR)
        .h_full()
        .px(space::S2)
        .pb(space::S2)
        .fill(t.bg_sidebar)
        // Room for the traffic lights. Dragging it moves the window.
        .child(el().w_full().h(titlebar_inset.max(40.0)).window_drag())
        .child(search_field(s, t))
        .child(el().h(space::S2))
        .child(rows.scroll_bar(look.k))
}

// ---------------------------------------------------------------- songs

fn duration(ms: u32) -> String {
    let seconds = ms / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// "12 songs, 43 minutes", written out.
fn tally(s: &State) -> String {
    let count = s.track_count();
    let minutes = (0..count)
        .filter_map(|i| s.track(i))
        .map(|song| u64::from(song.duration_ms))
        .sum::<u64>()
        / 60_000;
    let plural = |n: u64, word: &str| {
        if n == 1 {
            format!("1 {word}")
        } else {
            format!("{n} {word}s")
        }
    };
    let length = match (minutes / 60, minutes % 60) {
        (0, m) => plural(m, "minute"),
        (h, 0) => plural(h, "hour"),
        (h, m) => format!("{} {}", plural(h, "hour"), plural(m, "minute")),
    };
    format!("{}, {length}", plural(count as u64, "song"))
}

/// Whether the track list is an album page: numbered rows, no artwork or album column.
fn compact(s: &State) -> bool {
    s.query().is_none() && matches!(s.nav, Nav::Album(_))
}

pub fn row_height(s: &State) -> f32 {
    if compact(s) {
        size::ROW_COMPACT
    } else {
        size::ROW
    }
}

/// A right-aligned 40px cell at the end of a row: a duration, or the column's heading.
fn time_cell(label: String, color: Color, style: rune::TextStyle) -> El {
    row()
        .w(40.0)
        .justify_end()
        .child(text(label).font(style).color(color))
}

fn song_head(s: &State, t: &Theme) -> El {
    let cell = |label: &str| {
        text(label.to_owned())
            .font(type_::SECTION)
            .color(t.text_secondary)
            .truncate()
    };
    let mut head = row()
        .key("song-head")
        .w_full()
        .h(HEAD_H)
        .px(space::S2)
        .gap(space::S3)
        .center_y();
    if compact(s) {
        head = head
            .child(el().w(20.0))
            .child(cell("Song").grow(2.0).min_w(0.0));
    } else {
        head = head
            .child(el().w(size::ROW_ART))
            .child(cell("Song").grow(2.0).min_w(0.0))
            .child(cell("Album").grow(1.4).min_w(0.0));
    }
    head.child(time_cell(
        "Time".to_owned(),
        t.text_secondary,
        type_::SECTION,
    ))
}

fn song_row(s: &State, t: &Theme, song: &Song, i: usize) -> El {
    let selected = s.selected == Some(i);
    let (primary, secondary) = if selected {
        (t.on_accent, t.on_accent)
    } else {
        (t.text_primary, t.text_secondary)
    };
    let mut line = row()
        .key(format!("track-{i}"))
        .role("row")
        .label(song.name.clone())
        .w_full()
        .h(row_height(s))
        .px(space::S2)
        .gap(space::S3)
        .radius(radius::SM)
        .center_y()
        .press_on_down()
        .on_press(move |s: &mut State| s.selected = Some(i));
    line = if selected {
        line.fill(t.accent_fill)
    } else {
        line.hover(t.fill_hover)
    };
    // A hairline above every row but the first. Hidden under a selected row.
    if i > 0 && !selected && s.selected != Some(i - 1) {
        line = line.child(
            el().pin(Some(space::S2), Some(0.0), Some(space::S2), None)
                .h(1.0)
                .fill(t.separator),
        );
    }
    let title = text(song.name.clone())
        .font(type_::BODY)
        .color(primary)
        .truncate();
    if compact(s) {
        let number = text(song.track_no.to_string())
            .font(type_::NUMBER)
            .color(secondary);
        line = line
            .child(row().w(20.0).center().child(number))
            .child(title.grow(2.0).min_w(0.0));
    } else {
        let titles = col().grow(2.0).min_w(0.0).gap(1.0).child(title).child(
            text(song.artist.clone())
                .font(type_::CALLOUT)
                .color(secondary)
                .truncate(),
        );
        line = line
            .child(artwork(
                s,
                t,
                &song.artwork,
                Size::Thumb,
                size::ROW_ART,
                radius::XS,
            ))
            .child(titles)
            .child(
                text(song.album.clone())
                    .font(type_::BODY)
                    .color(secondary)
                    .truncate()
                    .grow(1.4)
                    .min_w(0.0),
            );
    }
    line.child(time_cell(
        duration(song.duration_ms),
        secondary,
        type_::NUMBER,
    ))
}

/// The top of an album or playlist page: large artwork, title, who it is by, a line of facts.
fn hero(s: &State, t: &Theme, dark: bool) -> Option<El> {
    let (art, name, artist, facts) = match &s.nav {
        Nav::Album(id) => {
            let album = s.lib.album(id)?;
            let year = album.release_date.get(..4).unwrap_or_default();
            let facts: Vec<&str> = [album.genre.as_str(), year]
                .into_iter()
                .filter(|f| !f.is_empty())
                .collect();
            (
                &album.artwork,
                &album.name,
                Some(album.artist.clone()),
                facts.join(" · "),
            )
        }
        Nav::Playlist(id) => {
            let playlist = s.lib.playlist(id)?;
            (
                &playlist.artwork,
                &playlist.name,
                None,
                format!("Playlist · {}", tally(s)),
            )
        }
        _ => return None,
    };
    let shadow = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: if dark { 0.5 } else { 0.16 },
    };
    let cover =
        artwork(s, t, art, Size::Tile, size::HERO_ART, radius::MD).shadow(8.0, 24.0, shadow);
    let mut words = col().grow(1.0).min_w(0.0).child(
        text(name.clone())
            .font(type_::LARGE_TITLE)
            .color(t.text_primary)
            .truncate(),
    );
    if let Some(artist) = artist {
        words = words.child(text(artist).font(type_::TITLE).color(t.accent).truncate());
    }
    words = words.child(
        text(facts.to_uppercase())
            .font(type_::CAPTION)
            .color(t.text_secondary)
            .truncate()
            .mt(space::S1),
    );
    Some(
        row()
            .key("page-header")
            .w_full()
            .px(space::S8)
            .pt(space::S6)
            .pb(space::S6)
            .gap(space::S6)
            .items_end()
            .child(cover)
            .child(words),
    )
}

fn track_page(s: &State, look: Look) -> El {
    let t = look.t;
    let count = s.track_count();
    let mut page = col()
        .key(format!("tracks-{}", s.rev))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(space::S6)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    let on_page = s.query().is_none() && matches!(s.nav, Nav::Album(_) | Nav::Playlist(_));
    if count == 0 {
        let message = match s.query() {
            Some(query) => Message::new(
                "No Results",
                format!("Nothing in your library matches “{query}”."),
            ),
            None if on_page => Message::new("No Songs", "This playlist is empty.".to_owned()),
            // An empty library during the first sync: draw the empty view, not a loading message.
            None => return page.child(title_block(t, page_title(s))),
        };
        return page.child(message.build(t));
    }
    page = match hero(s, t, look.k.dark) {
        Some(header) if on_page => page.child(header),
        _ => page.child(title_block(t, page_title(s))),
    };
    let rows = col()
        .key("track-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            row_height(s),
            |_: &State, i| Cow::Owned(format!("track-{i}")),
            move |s: &State, i| match s.track(i) {
                Some(song) => song_row(s, t, song, i),
                None => el().h(row_height(s)),
            },
        )
        .virtual_rows_version((s.rev, s.selected));
    // The list runs wider than the text around it, so a row's highlight has room.
    let list = col()
        .w_full()
        .px(space::S8 - space::S2)
        .child(song_head(s, t))
        .child(rows);
    page.child(list).scroll_bar(look.k)
}

// ---------------------------------------------------------------- grids

fn album_tile(s: &State, t: &Theme, i: usize) -> El {
    let Some(album) = s.grid.get(i).and_then(|&a| s.lib.albums.get(a as usize)) else {
        return el().size(size::TILE, TILE_H);
    };
    let id = album.id.clone();
    col()
        .role("button")
        .label(album.name.clone())
        .size(size::TILE, TILE_H)
        .press_on_down()
        .on_press(move |s: &mut State| s.go(Nav::Album(id.clone())))
        .child(artwork(
            s,
            t,
            &album.artwork,
            Size::Tile,
            size::TILE,
            radius::SM,
        ))
        .child(
            text(album.name.clone())
                .font(type_::BODY)
                .color(t.text_primary)
                .truncate()
                .w(size::TILE)
                .mt(space::S1H),
        )
        .child(
            text(album.artist.clone())
                .font(type_::CALLOUT)
                .color(t.text_secondary)
                .truncate()
                .w(size::TILE)
                .mt(1.0),
        )
}

fn album_grid(s: &State, look: Look) -> El {
    let t = look.t;
    let page = col()
        .key(format!("grid-{}", s.rev))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(space::S6)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(title_block(t, page_title(s)));
    if s.grid.is_empty() {
        return page;
    }
    let grid = col()
        .key("album-grid")
        .w_full()
        .gaps(space::S5, space::S4)
        .virtual_grid(
            s.grid.len(),
            (size::TILE, TILE_H),
            |s: &State, i| match s.grid.get(i).and_then(|&a| s.lib.albums.get(a as usize)) {
                Some(album) => Cow::Owned(format!("album-{}", album.id)),
                None => Cow::Owned(format!("gone-{i}")),
            },
            move |s: &State, i| album_tile(s, t, i),
        )
        .virtual_rows_version(s.rev);
    page.child(col().w_full().px(space::S8).child(grid))
        .scroll_bar(look.k)
}

fn artists(s: &State, look: Look) -> El {
    let t = look.t;
    let rows = col()
        .key("artist-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            s.lib.artists.len(),
            size::ROW_COMPACT,
            |s: &State, i| Cow::Owned(format!("artist-{}", s.lib.artists[i].id)),
            move |s: &State, i| {
                let artist = &s.lib.artists[i];
                let name = artist.name.clone();
                let mut line = row()
                    .role("button")
                    .label(artist.name.clone())
                    .w_full()
                    .h(size::ROW_COMPACT)
                    .px(space::S2)
                    .radius(radius::SM)
                    .center_y()
                    .hover(t.fill_hover)
                    .press_on_down()
                    .on_press(move |s: &mut State| s.go(Nav::Artist(name.clone())));
                if i > 0 {
                    line = line.child(
                        el().pin(Some(space::S2), Some(0.0), Some(space::S2), None)
                            .h(1.0)
                            .fill(t.separator),
                    );
                }
                line.child(
                    text(artist.name.clone())
                        .font(type_::BODY)
                        .color(t.text_primary)
                        .truncate(),
                )
            },
        )
        .virtual_rows_version(s.rev);
    col()
        .key("artists")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(space::S6)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(title_block(t, page_title(s)))
        .child(col().w_full().px(space::S8 - space::S2).child(rows))
        .scroll_bar(look.k)
}

// ---------------------------------------------------------------- empty states

/// A centred message for a view with nothing to show.
struct Message {
    title: &'static str,
    message: String,
    action: Option<&'static str>,
}

impl Message {
    fn new(title: &'static str, message: String) -> Self {
        Self {
            title,
            message,
            action: None,
        }
    }

    fn action(mut self, label: &'static str) -> Self {
        self.action = Some(label);
        self
    }

    fn build(self, t: &Theme) -> El {
        let mut body = col()
            .key("message")
            .w_full()
            .px(space::S6)
            .py(space::S10)
            .gap(space::S2)
            .center()
            .child(
                text(self.title)
                    .font(type_::TITLE_STRONG)
                    .color(t.text_primary),
            )
            .child(
                text(self.message)
                    .key("status")
                    .font(type_::BODY)
                    .color(t.text_secondary)
                    .wrap()
                    .max_w(340.0),
            );
        if let Some(label) = self.action {
            body = body.child(
                row()
                    .key("connect")
                    .role("button")
                    .label(label)
                    .focusable(true)
                    .h(size::CONTROL)
                    .px(14.0)
                    .mt(space::S3)
                    .radius(radius::SM)
                    .center()
                    .fill(t.accent_fill)
                    .hover(t.fill_hover)
                    .on_press(|s: &mut State| s.connect())
                    .child(text(label).font(type_::BODY_STRONG).color(t.on_accent)),
            );
        }
        body
    }
}

/// The message to show in place of the library, if there is no library to show.
fn connect_message(s: &State) -> Option<Message> {
    if !s.lib.is_empty() {
        return None;
    }
    if let Some(err) = &s.sync_error {
        let message = format!("{err}. Check your connection and try again.");
        return Some(Message::new("Couldn't Connect", message).action("Try Again"));
    }
    match &s.account {
        // Connected with nothing cached yet: the first sync is running. Draw the empty library.
        Account::Connected | Account::Connecting => None,
        Account::Disconnected(AuthStatus::Denied | AuthStatus::Restricted) => Some(
            Message::new(
                "Apple Music Access Is Off",
                "Turn it on in System Settings, Privacy & Security, Media & Apple Music.".to_owned(),
            )
            .action("Try Again"),
        ),
        Account::Disconnected(_) => Some(
            Message::new(
                "Connect Apple Music",
                "Musa plays your library and playlists from Apple Music. It needs your permission first.".to_owned(),
            )
            .action("Connect Apple Music"),
        ),
        Account::Failed(err) => {
            let message = format!("{err}. Check your connection and try again.");
            Some(Message::new("Couldn't Connect", message).action("Try Again"))
        }
    }
}
