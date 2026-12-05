//! The views, built to the Musa design system (`design/README.md`). Under `rune dev`, edits to
//! function bodies in this file patch live.

use std::borrow::Cow;

use rune::{
    Anim, Color, Cx, El, GrowthSpec, Icon, ScrollSpec, SurfaceFit, col, el, icon, row, text,
    text_input,
};
use rune_kit::{Kit, MenuItem, ScrollBar, Slider, SortableItem, SortableList, context_menu};

use crate::art::Size;
use crate::model::Song;
use crate::musickit::AuthStatus;
use crate::musickit::PlayerStatus;
use crate::prefs::{AlbumSort, SortKey};
use crate::queue::{Repeat, Section};
use crate::theme::{Theme, icons, radius, size, space, type_};
use crate::{Account, Nav, QueueHead, QueueRow, State, Target};

/// What a tile adds under its artwork: the title and one line under it.
const TILE_TEXT_H: f32 = space::S1H + 16.0 + 1.0 + 15.0;
const HEAD_H: f32 = 24.0;

/// rune-kit's kit in Musa's colours, for scroll bars, menus and the scrubber. Built once per
/// appearance.
fn kit(dark: bool) -> &'static Kit {
    kit_for(dark, false)
}

/// The kit for sliders: the same, with a neutral fill.
fn slider_kit(dark: bool) -> &'static Kit {
    kit_for(dark, true)
}

fn kit_for(dark: bool, neutral: bool) -> &'static Kit {
    fn build(dark: bool, neutral: bool) -> &'static Kit {
        let t = Theme::get(dark);
        let mut kit = Kit::neutral(dark);
        let c = &mut kit.c;
        c.page = t.bg_window;
        c.bg_accent = t.accent;
        c.text_accent = t.accent;
        c.icon_accent = t.accent;
        c.border_focus = t.focus_ring;
        c.text_base = t.text_primary;
        c.text_muted = t.text_secondary;
        c.icon_base = t.text_primary;
        c.icon_muted = t.text_secondary;
        c.border_base = t.separator;
        c.border_muted = t.separator;
        c.hover = t.fill_hover;
        c.pressed = t.fill_press;
        c.surface_raised = t.bg_raised;
        c.surface_raised_base = t.bg_raised;
        c.surface_raised_hover = t.fill_hover;
        c.surface_float = t.bg_raised;
        if neutral {
            // Sliders and progress are neutral. Red in a slider reads as an error.
            kit.c.bg_accent = t.text_secondary;
        }
        Box::leak(Box::new(kit))
    }
    thread_local! {
        static KITS: [&'static Kit; 4] = [build(false, false), build(true, false), build(false, true), build(true, true)];
    }
    KITS.with(|kits| kits[usize::from(dark) + 2 * usize::from(neutral)])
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
    let queue_w = if s.queue_open { QUEUE_W + 1.0 } else { 0.0 };
    let content_w = cx.window_size().0 - size::SIDEBAR - 1.0 - queue_w;
    let content = if s.query().is_some() {
        track_page(s, look)
    } else {
        match &s.nav {
            Nav::Songs | Nav::Album(_) | Nav::Playlist(_) => track_page(s, look),
            Nav::Artists => artists(s, look),
            Nav::RecentlyAdded | Nav::Albums | Nav::Artist(_) => album_grid(s, look, content_w),
        }
    };
    let mut panes = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(sidebar(s, look, cx.titlebar_inset()))
        .child(el().w(1.0).h_full().fill(t.separator))
        .child(col().grow(1.0).min_w(0.0).h_full().child(content));
    if s.queue_open {
        panes = panes
            .child(el().w(1.0).h_full().fill(t.separator))
            .child(queue_panel(s, look));
    }
    let body = col()
        .w_full()
        .h_full()
        .fill(t.bg_window)
        .child(panes)
        .child(el().w_full().h(1.0).fill(t.separator))
        .child(transport(s, look));
    let mut layer = Vec::new();
    // One menu at a time, and one wrapper: two would each shrink the body to fit.
    let body = if s.sort_menu.is_some() {
        sort_menu(s, look, body, &mut layer)
    } else {
        menu(s, look, body, &mut layer)
    };
    rune_kit::root(body, layer)
}

pub(crate) fn page_title(s: &State) -> String {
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
    // The top of the window moves it, as a title bar would.
    row()
        .w_full()
        .px(space::S8)
        .pt(space::S6)
        .pb(space::S4)
        .window_drag()
        .child(
            text(title)
                .key("page-title")
                .font(type_::LARGE_TITLE)
                .color(t.text_primary)
                .truncate(),
        )
}

/// A square of artwork with its hairline, or the placeholder until the image is ready.
fn artwork(s: &State, t: &Theme, url: &str, size: Size, side: f32, radius: f32) -> El {
    let frame = el()
        .size(side, side)
        .radius(radius)
        .fill(t.artwork_placeholder)
        .border(1.0, t.artwork_border);
    match s.art.get(url, size) {
        Some(image) => {
            let opacity = s.art.opacity(url, size);
            if opacity >= 1.0 {
                return frame.pixels_fit(image.pixels(), SurfaceFit::Fill);
            }
            // Just downloaded: fade in over the placeholder.
            frame.child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(radius)
                    .pixels_fit(image.pixels(), SurfaceFit::Fill)
                    .opacity(opacity),
            )
        }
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
        .on_input_change(|s: &mut State, tx| {
            tx.instant();
            s.search_changed();
        });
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

/// The field that narrows the list on screen.
fn filter_field(s: &State, t: &Theme) -> El {
    let input = text_input(&s.filter, type_::BODY)
        .key("filter")
        .label("Filter")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(t.text_primary)
        .placeholder("Filter", t.text_secondary)
        .on_edit(|s: &mut State| &mut s.filter)
        .on_input_change(|s: &mut State, tx| {
            tx.instant();
            s.list_active = false;
            s.refresh();
        });
    row()
        .key("filter-field")
        .w(180.0)
        .h(size::CONTROL)
        .px(space::S2)
        .radius(radius::MD)
        .fill(t.fill_control)
        .center_y()
        .child(input)
}

/// The line above a list: what it holds on the left, the filter on the right.
fn tools(s: &State, t: &Theme, left: El) -> El {
    let sortable =
        s.query().is_some() || matches!(s.nav, Nav::Songs | Nav::Album(_) | Nav::Playlist(_));
    let line = row()
        .key("tools")
        .w_full()
        .px(space::S8)
        .pb(space::S3)
        .gap(space::S3)
        .center_y()
        .child(left)
        .child(el().grow(1.0));
    let line = if sortable {
        line.child(sort_button(t))
    } else {
        line
    };
    line.child(filter_field(s, t))
}

/// The button beside the filter that opens the sort menu.
fn sort_button(t: &Theme) -> El {
    icon_button(
        t,
        "sort-button",
        "Sort and Play",
        &icons::SORT,
        t.text_secondary,
    )
    .on_press_tx(|s: &mut State, tx| {
        tx.instant();
        s.sort_menu = tx.press_point().map(|at| rune::PointerPress {
            x: at.window_x,
            y: at.window_y,
        });
    })
}

/// The menu behind the sort button: every way to order the track list, then Play and Shuffle.
fn sort_menu(s: &State, look: Look, body: El, layer: &mut Vec<El>) -> El {
    let sort = s.sort();
    let act = |title: &str, action: fn(&mut State)| {
        MenuItem::new(title.to_owned()).on_select_tx(move |s: &mut State, tx: &mut rune::Tx| {
            tx.instant();
            s.sort_menu = None;
            action(s);
        })
    };
    let by = |title: &str, key: SortKey, action: fn(&mut State)| {
        act(title, action).checked(sort.is_some_and(|sort| sort.key == key))
    };
    let mut menu = context_menu("song-menu", body, s.sort_menu)
        .label("Sort By")
        .item(by("Date Added", SortKey::Added, |s| {
            s.set_sort(SortKey::Added)
        }))
        .item(by("Title", SortKey::Title, |s| s.set_sort(SortKey::Title)))
        .item(by("Artist", SortKey::Artist, |s| {
            s.set_sort(SortKey::Artist)
        }))
        .item(by("Album", SortKey::Album, |s| s.set_sort(SortKey::Album)))
        .item(by("Time", SortKey::Time, |s| s.set_sort(SortKey::Time)));
    if sort.is_some() {
        menu = menu.separator().item(
            act("Reverse Order", State::reverse_sort)
                .checked(sort.is_some_and(|sort| sort.descending)),
        );
    }
    menu.separator()
        .item(act("Play", |s| s.play_all(false)))
        .item(act("Shuffle", |s| s.play_all(true)))
        .on_close(|s: &mut State| s.sort_menu = None)
        .build(look.k, layer)
}

/// "1,234 songs".
fn count(n: usize, noun: &str) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{grouped} {noun}{}", if n == 1 { "" } else { "s" })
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
        .on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            s.go(nav.clone());
        })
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

/// A column heading. A click sorts by it, a second flips it, a third restores the list's order.
fn head_cell(s: &State, t: &Theme, label: &str, key: SortKey) -> El {
    let arrow = match s.sort() {
        // Date Added runs newest first, so its arrows point the other way.
        Some(sort) if sort.key == key => {
            if sort.descending != (key == SortKey::Added) {
                " ↓"
            } else {
                " ↑"
            }
        }
        _ => "",
    };
    let active = !arrow.is_empty();
    text(format!("{label}{arrow}"))
        .key(format!("sort-{label}"))
        .role("button")
        .label(format!("Sort by {label}"))
        .font(type_::SECTION)
        .color(if active {
            t.text_primary
        } else {
            t.text_secondary
        })
        .press_on_down()
        .on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            s.sort_by(key);
        })
}

/// Width of the Date Added column.
const ADDED_W: f32 = 84.0;

/// Whether the list has a Date Added column. An album page doesn't: its songs share one date.
/// Nor does a playlist: Apple gives no dates there, so the sort menu orders it instead.
fn dated(s: &State) -> bool {
    matches!(s.tracks, crate::Tracks::Songs(_)) && !compact(s)
}

/// "2026-12-03" as "3 Dec 2026".
fn day(iso: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut parts = iso
        .split('-')
        .map(|part| part.parse::<usize>().unwrap_or(0));
    match (parts.next(), parts.next(), parts.next()) {
        (Some(year), Some(month @ 1..=12), Some(day)) => {
            format!("{day} {} {year}", MONTHS[month - 1])
        }
        _ => String::new(),
    }
}

fn song_head(s: &State, t: &Theme) -> El {
    let mut head = row()
        .key("song-head")
        .w_full()
        .h(HEAD_H)
        .px(space::S2)
        .gap(space::S3)
        .center_y();
    let names = |with_artist: bool| {
        let mut cells = row().grow(2.0).min_w(0.0).gap(space::S3).child(head_cell(
            s,
            t,
            "Song",
            SortKey::Title,
        ));
        if with_artist {
            cells = cells.child(head_cell(s, t, "Artist", SortKey::Artist));
        }
        cells
    };
    if compact(s) {
        head = head.child(el().w(20.0)).child(names(false));
    } else {
        head = head.child(el().w(size::ROW_ART)).child(names(true)).child(
            row()
                .grow(1.4)
                .min_w(0.0)
                .child(head_cell(s, t, "Album", SortKey::Album)),
        );
        if dated(s) {
            head = head.child(row().w(ADDED_W).child(head_cell(
                s,
                t,
                "Date Added",
                SortKey::Added,
            )));
        }
    }
    head.child(
        row()
            .w(40.0)
            .justify_end()
            .child(head_cell(s, t, "Time", SortKey::Time)),
    )
}

/// Three bars for the song that is playing. They move while it plays and hold still when
/// paused.
fn bars(s: &State, color: Color) -> El {
    const MOVING: [f32; 8] = [4.0, 9.0, 12.0, 7.0, 10.0, 5.0, 11.0, 6.0];
    const STILL: [f32; 3] = [5.0, 9.0, 6.0];
    let mut bars = row().key("bars").h(12.0).gap(2.0);
    for (n, still) in STILL.into_iter().enumerate() {
        let height = if s.player.playing() {
            MOVING[(s.beat as usize + n * 3) % MOVING.len()]
        } else {
            still
        };
        bars = bars.child(
            col()
                .h(12.0)
                .justify_end()
                .child(el().w(3.0).h(height).radius(1.0).fill(color)),
        );
    }
    bars
}

fn song_row(s: &State, t: &Theme, song: &Song, i: usize) -> El {
    let selected = s.selected == Some(i);
    let now_playing = s
        .player
        .current()
        .is_some_and(|current| current.id == song.id);
    // Red while the list is in use, grey once the user is somewhere else.
    let lit = selected && s.list_active;
    let (primary, secondary) = if lit {
        (t.on_accent, t.on_accent)
    } else if now_playing {
        (t.accent, t.text_secondary)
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
        .on_press_tx(move |s: &mut State, tx| {
            // No animation: selection answers in the frame of the press.
            tx.instant();
            s.selected = Some(i);
            s.list_active = true;
        })
        .on_double_press_tx(move |s: &mut State, tx| {
            tx.instant();
            s.play_track(i);
        })
        .on_secondary_press(move |s: &mut State, at, tx| {
            tx.instant();
            s.selected = Some(i);
            s.list_active = true;
            s.menu = Some((Target::Track(i), at));
        });
    line = if lit {
        line.fill(t.accent_fill)
    } else if selected {
        line.fill(t.fill_selected)
    } else {
        line.fill(Color::TRANSPARENT)
            .hover(t.fill_hover)
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
    };
    // A hairline above every row but the first, hidden next to a selected row. The element is
    // always there, so selecting a row changes colours and nothing else.
    let hairline = i > 0 && !selected && s.selected != Some(i - 1);
    line = line.child(
        el().pin(Some(space::S2), Some(0.0), Some(space::S2), None)
            .h(1.0)
            .fill(if hairline {
                t.separator
            } else {
                Color::TRANSPARENT
            }),
    );
    let title = text(song.name.clone())
        .font(type_::BODY)
        .color(primary)
        .truncate();
    if compact(s) {
        let number = if now_playing {
            bars(s, primary)
        } else {
            text(song.track_no.to_string())
                .font(type_::NUMBER)
                .color(secondary)
        };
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
        let mut cover = el().size(size::ROW_ART, size::ROW_ART).child(artwork(
            s,
            t,
            &song.artwork,
            Size::Thumb,
            size::ROW_ART,
            radius::XS,
        ));
        if now_playing {
            // The bars sit over the cover, dimmed so they read.
            cover = cover.child(
                row()
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(radius::XS)
                    .fill(t.bg_window.alpha(0.6))
                    .center()
                    .child(bars(s, t.accent)),
            );
        }
        line = line.child(cover).child(titles).child(
            text(song.album.clone())
                .font(type_::BODY)
                .color(secondary)
                .truncate()
                .grow(1.4)
                .min_w(0.0),
        );
        if dated(s) {
            line = line.child(
                text(day(s.track_added(i)))
                    .font(type_::NUMBER)
                    .color(secondary)
                    .w(ADDED_W),
            );
        }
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
            .window_drag()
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
        .key(format!("tracks-{}", s.page))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(space::S6)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    let on_page = s.query().is_none() && matches!(s.nav, Nav::Album(_) | Nav::Playlist(_));
    let filtering = !s.filter.text.trim().is_empty();
    if count == 0 && !filtering {
        if s.query().is_some() && !s.catalog.is_empty() {
            let top = col().w_full().child(title_block(t, page_title(s)));
            return pinned(
                format!("tracks-{}", s.page),
                top,
                catalog_section(s, t),
                look.k,
            );
        }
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
    let tally = |t: &Theme, count: usize| {
        text(self::count(count, "song"))
            .font(type_::CALLOUT)
            .color(t.text_secondary)
    };
    page = match hero(s, t, look.k.dark) {
        Some(header) if on_page => page.child(header),
        _ => page.child(title_block(t, page_title(s))),
    };
    page = page.child(tools(s, t, tally(t, count)));
    if count == 0 {
        let message = format!("Nothing here matches “{}”.", s.filter.text.trim());
        return page.child(Message::new("No Results", message).build(t));
    }
    let rows = col()
        .key("track-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            row_height(s),
            |s: &State, i| match s.lib.row_keys.get(i) {
                Some(key) => Cow::Borrowed(key.as_str()),
                None => Cow::Owned(format!("track-{i}")),
            },
            move |s: &State, i| match s.track(i) {
                Some(song) => song_row(s, t, song, i),
                None => el().h(row_height(s)),
            },
        )
        .virtual_rows_version(s.rev);
    // The list runs wider than the text around it, so a row's highlight has room.
    let inset = space::S8 - space::S2;
    if on_page {
        // An album or playlist page scrolls whole, cover and all.
        let list = col().w_full().px(inset).child(song_head(s, t)).child(rows);
        return page.child(list).scroll_bar(look.k);
    }
    let top = col()
        .w_full()
        .child(title_block(t, page_title(s)))
        .child(tools(s, t, tally(t, count)))
        .child(col().w_full().px(inset).child(song_head(s, t)));
    let mut body = col().w_full().child(col().w_full().px(inset).child(rows));
    if s.query().is_some() && !s.catalog.is_empty() {
        body = body.child(catalog_section(s, t));
    }
    pinned(format!("tracks-{}", s.page), top, body, look.k)
}

/// Search results from the Apple Music catalogue, under the library's own.
fn catalog_section(s: &State, t: &Theme) -> El {
    let inset = space::S8 - space::S2;
    let mut list = col().key("catalog").w_full().px(inset).child(
        text("Apple Music")
            .font(type_::HEADLINE)
            .color(t.text_primary)
            .px(space::S2)
            .pt(space::S6)
            .pb(space::S2),
    );
    for (i, song) in s.catalog.iter().enumerate() {
        list = list.child(catalog_row(s, t, song, i));
    }
    list
}

fn catalog_row(s: &State, t: &Theme, song: &Song, i: usize) -> El {
    let now_playing = s
        .player
        .current()
        .is_some_and(|current| current.id == song.id);
    let titles = col()
        .grow(2.0)
        .min_w(0.0)
        .gap(1.0)
        .child(
            text(song.name.clone())
                .font(type_::BODY)
                .color(if now_playing {
                    t.accent
                } else {
                    t.text_primary
                })
                .truncate(),
        )
        .child(
            text(song.artist.clone())
                .font(type_::CALLOUT)
                .color(t.text_secondary)
                .truncate(),
        );
    row()
        .key(format!("catalog-{}", song.id))
        .role("row")
        .label(song.name.clone())
        .w_full()
        .h(size::ROW)
        .px(space::S2)
        .gap(space::S3)
        .radius(radius::SM)
        .center_y()
        .hover(t.fill_hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .on_double_press_tx(move |s: &mut State, tx| {
            tx.instant();
            s.play(&Target::Catalog(i));
        })
        .on_secondary_press(move |s: &mut State, at, tx| {
            tx.instant();
            s.menu = Some((Target::Catalog(i), at));
        })
        .child(
            el().pin(Some(space::S2), Some(0.0), Some(space::S2), None)
                .h(1.0)
                .fill(if i > 0 {
                    t.separator
                } else {
                    Color::TRANSPARENT
                }),
        )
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
                .color(t.text_secondary)
                .truncate()
                .grow(1.4)
                .min_w(0.0),
        )
        .child(time_cell(
            duration(song.duration_ms),
            t.text_secondary,
            type_::NUMBER,
        ))
}

/// A page whose `top` stays put while `body` scrolls under it, so the title, the sort and the
/// filter are always in reach.
fn pinned(key: String, top: El, body: El, k: &Kit) -> El {
    let scroll = col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(space::S6)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(body)
        .scroll_bar(k);
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(top.window_drag())
        .child(scroll)
}

// ---------------------------------------------------------------- grids

fn album_tile(s: &State, t: &Theme, i: usize, side: f32) -> El {
    let Some(album) = s.grid.get(i).and_then(|&a| s.lib.albums.get(a as usize)) else {
        return el().size(side, side + TILE_TEXT_H);
    };
    let id = album.id.clone();
    col()
        .role("button")
        .label(album.name.clone())
        .size(side, side + TILE_TEXT_H)
        .press_on_down()
        .on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            s.go(Nav::Album(id.clone()));
        })
        .on_secondary_press({
            let id = album.id.clone();
            move |s: &mut State, at, tx| {
                tx.instant();
                s.menu = Some((Target::Album(id.clone()), at));
            }
        })
        .hover_group_pointer()
        .child(
            el().size(side, side)
                .child(artwork(s, t, &album.artwork, Size::Tile, side, radius::SM))
                .child(
                    tile_button(
                        t,
                        format!("tile-play-{}", album.id),
                        "Play",
                        &icons::PLAY,
                        true,
                    )
                    .pin(Some(space::S2), None, None, Some(space::S2))
                    .on_press_tx({
                        let id = album.id.clone();
                        move |s: &mut State, tx| {
                            tx.instant();
                            s.play(&Target::Album(id.clone()));
                        }
                    }),
                )
                .child(
                    tile_button(
                        t,
                        format!("tile-more-{}", album.id),
                        "More",
                        &icons::MORE,
                        false,
                    )
                    .pin(None, None, Some(space::S2), Some(space::S2))
                    .on_press_tx({
                        let id = album.id.clone();
                        move |s: &mut State, tx| {
                            tx.instant();
                            if let Some(at) = tx.press_point() {
                                let at = rune::PointerPress {
                                    x: at.window_x,
                                    y: at.window_y,
                                };
                                s.menu = Some((Target::Album(id.clone()), at));
                            }
                        }
                    }),
                ),
        )
        .child(
            text(album.name.clone())
                .font(type_::BODY)
                .color(t.text_primary)
                .truncate()
                .w(side)
                .mt(space::S1H),
        )
        .child(
            text(album.artist.clone())
                .font(type_::CALLOUT)
                .color(t.text_secondary)
                .truncate()
                .w(side)
                .mt(1.0),
        )
}

/// A round button over a tile's cover, shown while the pointer is on the tile. The play
/// button is in the accent and shrinks a little when pressed.
fn tile_button(t: &Theme, key: String, label: &str, glyph: &'static Icon, primary: bool) -> El {
    let (fill, ink) = if primary {
        (t.accent, t.on_accent)
    } else {
        (t.bg_raised, t.text_primary)
    };
    let button = row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .size(32.0, 32.0)
        .radius(16.0)
        .center()
        .fill(fill)
        .group_opacity(0.0, 1.0)
        .child(icon(glyph, size::ICON).color(ink));
    if primary {
        button.press_scale(0.92)
    } else {
        button
    }
}

/// How many columns fit `width`, and how wide each tile is so they fill it exactly. Tiles are at
/// least `size-tile` wide.
pub fn grid_columns(width: f32) -> (usize, f32) {
    let columns = (((width + space::S4) / (size::TILE + space::S4)).floor() as usize).max(1);
    let side = (width - space::S4 * (columns - 1) as f32) / columns as f32;
    // Whole pixels at 2x, so tile edges stay sharp.
    (columns, (side * 2.0).floor() / 2.0)
}

/// The ways to order a grid of albums, as a row of labels. The current one is in the accent.
fn album_sorts(s: &State, t: &Theme) -> El {
    let mut chips = row().key("album-sorts").gap(space::S3).center_y();
    for (label, sort) in [
        ("Title", AlbumSort::Title),
        ("Artist", AlbumSort::Artist),
        ("Year", AlbumSort::Year),
        ("Date Added", AlbumSort::Added),
    ] {
        let active = s.prefs.album_sort == sort;
        chips = chips.child(
            text(label)
                .key(format!("album-sort-{label}"))
                .role("button")
                .label(format!("Sort by {label}"))
                .font(if active {
                    type_::BODY_STRONG
                } else {
                    type_::BODY
                })
                .color(if active { t.accent } else { t.text_secondary })
                .press_on_down()
                .on_press_tx(move |s: &mut State, tx| {
                    tx.instant();
                    s.sort_albums(sort);
                }),
        );
    }
    chips
}

fn album_grid(s: &State, look: Look, content_w: f32) -> El {
    let t = look.t;
    let left = if s.nav == Nav::RecentlyAdded {
        text(count(s.grid.len(), "album"))
            .font(type_::CALLOUT)
            .color(t.text_secondary)
    } else {
        album_sorts(s, t)
    };
    let top = col()
        .w_full()
        .child(title_block(t, page_title(s)))
        .child(tools(s, t, left));
    let key = format!("grid-{}", s.page);
    if s.grid.is_empty() {
        let filter = s.filter.text.trim();
        let body = if filter.is_empty() {
            el()
        } else {
            Message::new("No Results", format!("Nothing here matches “{filter}”.")).build(t)
        };
        return pinned(key, top, body, look.k);
    }
    let (columns, side) = grid_columns(content_w - 2.0 * space::S8);
    let grid = col()
        .key("album-grid")
        .w_full()
        .gaps(space::S5, space::S4)
        .virtual_grid(
            s.grid.len(),
            (side, side + TILE_TEXT_H),
            |s: &State, i| match s.grid.get(i).and_then(|&a| s.lib.albums.get(a as usize)) {
                Some(album) => Cow::Owned(format!("album-{}", album.id)),
                None => Cow::Owned(format!("gone-{i}")),
            },
            move |s: &State, i| album_tile(s, t, i, side),
        )
        .virtual_grid_cols(columns)
        // Resizing changes the tile size, so the tiles are rebuilt with the width.
        .virtual_rows_version((s.rev, side.to_bits()));
    pinned(key, top, col().w_full().px(space::S8).child(grid), look.k)
}

fn artists(s: &State, look: Look) -> El {
    let t = look.t;
    let rows = col()
        .key("artist-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            s.artist_rows.len(),
            size::ROW_COMPACT,
            |s: &State, i| match s
                .artist_rows
                .get(i)
                .and_then(|&a| s.lib.artists.get(a as usize))
            {
                Some(artist) => Cow::Owned(format!("artist-{}", artist.id)),
                None => Cow::Owned(format!("gone-{i}")),
            },
            move |s: &State, i| {
                let Some(artist) = s
                    .artist_rows
                    .get(i)
                    .and_then(|&a| s.lib.artists.get(a as usize))
                else {
                    return el().h(size::ROW_COMPACT);
                };
                let name = artist.name.clone();
                row()
                    .role("button")
                    .label(artist.name.clone())
                    .w_full()
                    .h(size::ROW_COMPACT)
                    .px(space::S2)
                    .radius(radius::SM)
                    .center_y()
                    .hover(t.fill_hover)
                    .hover_motion(Anim::INSTANT, Anim::INSTANT)
                    .press_on_down()
                    .on_press_tx(move |s: &mut State, tx| {
                        tx.instant();
                        s.go(Nav::Artist(name.clone()));
                    })
                    .child(
                        el().pin(Some(space::S2), Some(0.0), Some(space::S2), None)
                            .h(1.0)
                            .fill(if i > 0 {
                                t.separator
                            } else {
                                Color::TRANSPARENT
                            }),
                    )
                    .child(
                        text(artist.name.clone())
                            .font(type_::BODY)
                            .color(t.text_primary)
                            .truncate(),
                    )
            },
        )
        .virtual_rows_version(s.rev);
    let tally = text(count(s.artist_rows.len(), "artist"))
        .font(type_::CALLOUT)
        .color(t.text_secondary);
    let top = col()
        .w_full()
        .child(title_block(t, page_title(s)))
        .child(tools(s, t, tally));
    let body = col().w_full().px(space::S8 - space::S2).child(rows);
    pinned(format!("artists-{}", s.page), top, body, look.k)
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
                    .hover_motion(Anim::INSTANT, Anim::INSTANT)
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

// ---------------------------------------------------------------- playback

const QUEUE_W: f32 = 300.0;
/// Artwork in the transport bar.
const BAR_ART: f32 = 44.0;

/// "3:07".
fn clock(seconds: f64) -> String {
    let whole = seconds.max(0.0) as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// A square button holding one glyph.
fn icon_button(t: &Theme, key: &str, label: &str, glyph: &'static Icon, color: Color) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .help(label.to_owned())
        .size(size::CONTROL, size::CONTROL)
        .radius(radius::SM)
        .center()
        .hover(t.fill_hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .press(t.fill_press)
        .press_on_down()
        .child(icon(glyph, size::ICON).color(color))
}

/// A button with nothing to act on: `text-tertiary`, no hover, no press.
fn disabled_button(t: &Theme, key: &str, label: &str, glyph: &'static Icon) -> El {
    row()
        .key(key.to_owned())
        .label(label.to_owned())
        .size(size::CONTROL, size::CONTROL)
        .center()
        .child(icon(glyph, size::ICON).color(t.text_tertiary))
}

/// The bar along the bottom: controls, what is playing, the queue button.
fn transport(s: &State, look: Look) -> El {
    let t = look.t;
    let player = &s.player;
    let idle = player.current().is_none();
    let ink = if idle {
        t.text_tertiary
    } else {
        t.text_primary
    };
    let lit = |on: bool| if on { t.accent } else { t.text_secondary };
    let act = |button: El, action: fn(&mut State)| {
        button.on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            action(s);
        })
    };
    let (repeat_glyph, repeat_label) = match player.queue.repeat {
        Repeat::Off => (&icons::REPEAT, "Repeat"),
        Repeat::All => (&icons::REPEAT, "Repeat All"),
        Repeat::One => (&icons::REPEAT_ONE, "Repeat One"),
    };
    let (play_glyph, play_label) = if player.status == PlayerStatus::Playing {
        (&icons::PAUSE, "Pause")
    } else {
        (&icons::PLAY, "Play")
    };
    let controls = row()
        .key("controls")
        .gap(space::S1)
        .center_y()
        .child(act(
            icon_button(
                t,
                "shuffle",
                "Shuffle",
                &icons::SHUFFLE,
                lit(player.queue.shuffle),
            ),
            |s| {
                s.player.toggle_shuffle();
            },
        ))
        .child(if idle {
            disabled_button(t, "previous", "Previous", &icons::PREVIOUS)
        } else {
            act(
                icon_button(t, "previous", "Previous", &icons::PREVIOUS, ink),
                |s| s.player.previous(),
            )
        })
        .child(if idle && s.track_count() == 0 {
            disabled_button(t, "play", "Play", &icons::PLAY)
        } else {
            // With nothing queued, Play starts the list on screen.
            act(
                icon_button(t, "play", play_label, play_glyph, t.text_primary),
                State::play_pause,
            )
        })
        .child(if idle {
            disabled_button(t, "next", "Next", &icons::NEXT)
        } else {
            act(icon_button(t, "next", "Next", &icons::NEXT, ink), |s| {
                s.player.next()
            })
        })
        .child(act(
            icon_button(
                t,
                "repeat",
                repeat_label,
                repeat_glyph,
                lit(player.queue.repeat != Repeat::Off),
            ),
            |s| {
                s.player.cycle_repeat();
            },
        ));

    let mut now = row()
        .key("now-playing")
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S3)
        .center_y();
    if let Some(song) = player.current() {
        let duration = player.duration();
        let at = s.scrub.map_or(player.position(), f64::from);
        // An error is a plain sentence where the artist was.
        let by = if player.error.is_some() {
            "Couldn't play this song. Try again, or check your Apple Music subscription.".to_owned()
        } else if song.album.is_empty() {
            song.artist.clone()
        } else {
            format!("{} — {}", song.artist, song.album)
        };
        let scrubber = Slider::new("scrubber", at as f32)
            .range(0.0..=(duration.max(1.0) as f32))
            .knobless()
            .keyboard_step(5.0)
            .fill()
            .on_change(|s: &mut State, value, done| {
                if done {
                    s.scrub = None;
                    s.player.seek(f64::from(value));
                } else {
                    s.scrub = Some(value);
                }
            })
            .build(slider_kit(look.k.dark));
        let titles = row()
            .w_full()
            .gap(space::S2)
            .child(
                text(song.name.clone())
                    .font(type_::BODY_STRONG)
                    .color(t.text_primary)
                    .truncate(),
            )
            .child(
                text(by)
                    .font(type_::BODY)
                    .color(t.text_secondary)
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            );
        let times = row()
            .w_full()
            .gap(space::S2)
            .center_y()
            .child(
                text(clock(at))
                    .font(type_::NUMBER)
                    .color(t.text_secondary)
                    .w(36.0),
            )
            .child(el().grow(1.0).min_w(0.0).child(scrubber))
            .child(
                row().w(40.0).justify_end().child(
                    text(format!("-{}", clock(duration - at)))
                        .font(type_::NUMBER)
                        .color(t.text_secondary),
                ),
            );
        now = now
            .child(artwork(
                s,
                t,
                &song.artwork,
                Size::Thumb,
                BAR_ART,
                radius::XS,
            ))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(space::S1)
                    .child(titles)
                    .child(times),
            );
    }
    let queue = act(
        icon_button(t, "queue-button", "Queue", &icons::QUEUE, lit(s.queue_open)),
        |s| {
            s.queue_open = !s.queue_open;
            s.rev += 1;
        },
    );
    row()
        .key("transport")
        .w_full()
        .h(size::TRANSPORT)
        .px(space::S4)
        .gap(space::S5)
        .center_y()
        .fill(t.bg_bar)
        .child(controls)
        .child(now)
        .child(queue)
}

/// The queue: now playing, what the user queued, the rest of the list, then history.
fn queue_panel(s: &State, look: Look) -> El {
    let t = look.t;
    let queue = &s.player.queue;
    let title = row()
        .w_full()
        .px(space::S4)
        .pt(space::S6)
        .pb(space::S2)
        .window_drag()
        .child(text("Queue").font(type_::HEADLINE).color(t.text_primary));
    let panel = col()
        .key("queue")
        .w(QUEUE_W)
        .h_full()
        .fill(t.bg_sidebar)
        .child(title);
    if queue.is_empty() && queue.history.is_empty() {
        return panel.child(
            text("Nothing is queued. Double-click a song to play it.")
                .font(type_::BODY)
                .color(t.text_secondary)
                .px(space::S4),
        );
    }
    let mut list = col().w_full();
    if let Some(entry) = &queue.current {
        list = list
            .child(queue_head(t, QueueHead::NowPlaying, ""))
            .child(queue_entry(s, t, None, entry));
    }
    if !queue.next.is_empty() {
        // Drag to reorder what was queued by hand.
        let items = queue.next.iter().map(|entry| {
            let row = queue_entry(s, t, Some(Section::Next), entry);
            SortableItem::new(entry.tag.to_string(), entry.song.name.clone(), row)
        });
        let next = SortableList::<State>::new("queue-next")
            .items(items)
            .state(&s.sortable, |s: &mut State| &mut s.sortable)
            .on_move(|s: &mut State, moved| {
                s.player.queue.reorder(moved.from_index, moved.to_index);
                s.player.sync();
            })
            .build(look.k);
        list = list.child(queue_head(t, QueueHead::Next, "")).child(next);
    }
    let rest = col()
        .key("queue-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            s.queue_rows(),
            size::ROW,
            |s: &State, i| {
                let queue = &s.player.queue;
                Cow::Owned(match s.queue_row(i) {
                    Some(QueueRow::Head(head)) => format!("queue-head-{head:?}"),
                    Some(QueueRow::Entry(Section::Later, n)) => {
                        format!("queue-{}", queue.later.get(n).map_or(0, |e| e.tag))
                    }
                    Some(QueueRow::Entry(_, n)) => {
                        format!("queue-{}", queue.history.get(n).map_or(0, |e| e.tag))
                    }
                    _ => format!("queue-gone-{i}"),
                })
            },
            move |s: &State, i| {
                let queue = &s.player.queue;
                let entry = match s.queue_row(i) {
                    Some(QueueRow::Head(head)) => return queue_head(t, head, &queue.source),
                    Some(QueueRow::Entry(Section::Later, n)) => {
                        queue.later.get(n).map(|e| (Section::Later, e))
                    }
                    Some(QueueRow::Entry(section, n)) => queue.history.get(n).map(|e| (section, e)),
                    _ => None,
                };
                match entry {
                    Some((section, entry)) => queue_entry(s, t, Some(section), entry),
                    None => el().h(size::ROW),
                }
            },
        );
    panel.child(
        col()
            .key("queue-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(space::S2)
            .pb(space::S4)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(list.child(rest))
            .scroll_bar(look.k),
    )
}

/// A heading in the queue panel. The two lists of upcoming songs can be cleared from it.
fn queue_head(t: &Theme, head: QueueHead, source: &str) -> El {
    let title = match head {
        QueueHead::NowPlaying => "Now Playing".to_owned(),
        // Music's names.
        QueueHead::Next => "Playing Next".to_owned(),
        QueueHead::Later if source.is_empty() => "Continue Playing".to_owned(),
        QueueHead::Later => format!("Playing Next From {source}"),
        QueueHead::History => "History".to_owned(),
    };
    let mut line = row()
        .key(format!("queue-head-{head:?}"))
        .w_full()
        .h(size::ROW)
        .px(space::S2)
        .gap(space::S2)
        .center_y()
        .child(
            text(title)
                .font(type_::SECTION)
                .color(t.text_secondary)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if matches!(head, QueueHead::Next | QueueHead::Later) {
        line = line.child(
            text("Clear")
                .key(format!("queue-clear-{head:?}"))
                .role("button")
                .label("Clear")
                .font(type_::SECTION)
                .color(t.accent)
                .press_on_down()
                .on_press_tx(move |s: &mut State, tx| {
                    tx.instant();
                    if head == QueueHead::Next {
                        s.player.queue.clear_next();
                    } else {
                        s.player.queue.clear_later();
                    }
                    s.player.sync();
                }),
        );
    }
    line
}

/// One song in the queue panel. `section` is None for the song that is playing.
fn queue_entry(s: &State, t: &Theme, section: Option<Section>, entry: &crate::queue::Entry) -> El {
    let (song, tag) = (&entry.song, entry.tag);
    let titles = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(
            text(song.name.clone())
                .font(type_::BODY)
                .color(if section.is_none() {
                    t.accent
                } else {
                    t.text_primary
                })
                .truncate(),
        )
        .child(
            text(song.artist.clone())
                .font(type_::CALLOUT)
                .color(t.text_secondary)
                .truncate(),
        );
    let mut line = row()
        .key(if section.is_none() {
            "queue-current".to_owned()
        } else {
            format!("queue-{tag}")
        })
        .role("row")
        .label(song.name.clone())
        .w_full()
        .h(size::ROW)
        .px(space::S2)
        .gap(space::S2)
        .center_y()
        .radius(radius::SM)
        .hover(t.fill_hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .hover_group_pointer()
        .child(artwork(
            s,
            t,
            &song.artwork,
            Size::Thumb,
            size::ROW_ART,
            radius::XS,
        ))
        .child(titles);
    let Some(section) = section else { return line };
    // Handlers look the song up by tag: the queue may have moved since this row was drawn.
    line = line.on_double_press_tx(move |s: &mut State, tx| {
        tx.instant();
        if let Some(n) = s.player.queue.find(section, tag) {
            s.player.jump(section, n);
        }
    });
    let tool = |key: String, label: &str, glyph: &'static Icon| {
        icon_button(t, &key, label, glyph, t.text_secondary).group_opacity(0.0, 1.0)
    };
    let first_queued =
        section == Section::Next && s.player.queue.next.first().is_some_and(|e| e.tag == tag);
    if !first_queued {
        line = line.child(
            tool(format!("queue-up-{tag}"), "Play Next", &icons::UP).on_press_tx(
                move |s: &mut State, tx| {
                    tx.instant();
                    if let Some(n) = s.player.queue.find(section, tag) {
                        s.player.queue.promote(section, n);
                        s.player.sync();
                    }
                },
            ),
        );
    }
    line.child(
        tool(format!("queue-remove-{tag}"), "Remove", &icons::CLOSE).on_press_tx(
            move |s: &mut State, tx| {
                tx.instant();
                if let Some(n) = s.player.queue.find(section, tag) {
                    s.player.queue.remove(section, n);
                    s.player.sync();
                }
            },
        ),
    )
}

/// The right-click menu for a song or an album.
fn menu(s: &State, look: Look, body: El, layer: &mut Vec<El>) -> El {
    let target = s.menu.as_ref().map(|(target, _)| target.clone());
    let item = |title: &str, action: fn(&mut State, &Target)| {
        let target = target.clone();
        MenuItem::new(title.to_owned()).on_select_tx(move |s: &mut State, tx: &mut rune::Tx| {
            tx.instant();
            s.menu = None;
            if let Some(target) = &target {
                action(s, target);
            }
        })
    };
    let mut menu = context_menu("song-menu", body, s.menu.as_ref().map(|(_, at)| *at))
        .item(item("Play", State::play))
        .item(item("Play Next", State::play_next))
        .item(item("Add to Queue", State::play_last));
    if let Some(Target::Track(i)) = &target
        && let Some(song) = s.track(*i)
    {
        menu = menu.separator();
        if !song.album_id.is_empty() && !matches!(s.nav, Nav::Album(_)) {
            let id = song.album_id.clone();
            menu = menu.item(MenuItem::new("Go to Album").on_select_tx(
                move |s: &mut State, tx: &mut rune::Tx| {
                    tx.instant();
                    s.menu = None;
                    s.go(Nav::Album(id.clone()));
                },
            ));
        }
        let artist = song.artist.clone();
        menu = menu.item(MenuItem::new("Go to Artist").on_select_tx(
            move |s: &mut State, tx: &mut rune::Tx| {
                tx.instant();
                s.menu = None;
                s.go(Nav::Artist(artist.clone()));
            },
        ));
    }
    menu.on_close(|s: &mut State| s.menu = None)
        .build(look.k, layer)
}
