//! The views, built to the Musa design system (`design/README.md`). Under `rune dev`, edits to
//! function bodies in this file patch live.

use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{
    Align, Anim, Color, Cursor, Cx, Drag, El, GrowthSpec, Icon, Key, Live, Phase, ScrollPos,
    ScrollSpec, SurfaceFit, col, el, icon, row, text, text_input,
};
use rune_kit::{Kit, ScrollBar, SortableItem, SortableList};

use crate::art::Size;
use crate::home::Kind;
use crate::menus;
use crate::model::Song;
use crate::musickit::AuthStatus;
use crate::musickit::PlayerStatus;
use crate::prefs::{AlbumSort, Pin, SortKey};
use crate::queue::{Repeat, Section};
use crate::theme::{Theme, icons, radius, size, space, type_};
use crate::{Account, Link, Nav, QueueHead, QueueRow, State, Target};

/// What a tile adds under its artwork: the title and one line under it.
const TILE_TEXT_H: f32 = space::S1H + 16.0 + 1.0 + 15.0;
const HEAD_H: f32 = 24.0;

/// Reduce Motion is on: the now-playing bars hold still and covers appear without a fade.
static STILL: AtomicBool = AtomicBool::new(false);

/// rune-kit's kit in Musa's colours, for scroll bars and the queue's drag to reorder. Built
/// once per appearance.
fn kit(dark: bool) -> &'static Kit {
    fn build(dark: bool) -> &'static Kit {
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
        Box::leak(Box::new(kit))
    }
    thread_local! {
        static KITS: [&'static Kit; 2] = [build(false), build(true)];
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
    STILL.store(cx.system_reduced_motion(), Ordering::Relaxed);
    let queue_w = if s.queue_open { QUEUE_W + 1.0 } else { 0.0 };
    let content_w = cx.window_size().0 - size::SIDEBAR - 1.0 - queue_w;
    let content = if s.query().is_some() {
        track_page(s, look)
    } else {
        match &s.nav {
            Nav::Songs | Nav::Album(_) | Nav::Playlist(_) | Nav::Remote(_) | Nav::ArtistTop(_) => {
                track_page(s, look)
            }
            Nav::Home => home_page(s, look, content_w),
            Nav::Artists => artist_grid(s, look, content_w),
            Nav::Playlists => playlist_grid(s, look, content_w),
            Nav::Artist(_) if s.artist_page().is_some() => artist_page(s, look, content_w),
            Nav::RecentlyAdded | Nav::Albums | Nav::Artist(_) => album_grid(s, look, content_w),
        }
    };
    // The sidebar runs the full height. The content scrolls under a frosted top bar and under
    // the player, which floats over it.
    let mut main = row().grow(1.0).min_w(0.0).h_full().child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .child(content)
            .child(transport(s, look, content_w)),
    );
    if s.queue_open {
        main = main
            .child(el().w(1.0).h_full().fill(t.separator))
            .child(queue_panel(s, look));
    }
    let body = row()
        .w_full()
        .h_full()
        .fill(t.bg_window)
        .child(sidebar(s, look, cx.titlebar_inset()))
        .child(el().w(1.0).h_full().fill(t.separator))
        .child(main);
    // Menus are native. The layer is for the kit's own overlays.
    rune_kit::root(body, Vec::new())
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
        Nav::Playlists => "Playlists".to_owned(),
        Nav::Artist(name) => name.clone(),
        Nav::Home => "Home".to_owned(),
        Nav::ArtistTop(_) => "Top Songs".to_owned(),
        Nav::Album(_) | Nav::Playlist(_) | Nav::Remote(_) => String::new(),
    }
}

/// The one large title of a view, above its list or grid.
fn title_block(t: &Theme, title: String, under: Option<El>) -> El {
    let block = col()
        .w_full()
        .px(space::S8)
        .pt(space::S6)
        .pb(space::S4)
        .gap(space::S1)
        .child(
            text(title)
                .key("page-title")
                .font(type_::LARGE_TITLE)
                .color(t.text_primary)
                .truncate(),
        );
    match under {
        Some(under) => block.child(under),
        None => block,
    }
}

/// A name that is a link: `words`, made clickable. One element, only as wide as its words,
/// so the space beside them still belongs to whatever it sits in. It costs a list row no
/// more than the text did.
fn link(key: String, words: El, to: Link) -> El {
    words
        .key(key)
        .role("link")
        .min_w(0.0)
        .self_start()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            s.follow(&to);
        })
}

/// The top bar's height: the strip of the content area that drags the window.
const BAR_H: f32 = 52.0;
/// The floating player's height, and the gap under it.
const PLAYER_H: f32 = 54.0;
const PLAYER_GAP: f32 = space::S4;

/// Back or Forward in the top bar. Disabled with nowhere to go.
fn nav_button(
    t: &Theme,
    key: &str,
    label: &str,
    glyph: &'static Icon,
    on: bool,
    go: fn(&mut State),
) -> El {
    let state = if on { Btn::Normal } else { Btn::Disabled };
    let button = icon_button(t, key, label, glyph, state, false);
    if !on {
        return button;
    }
    button
        .press_on_down()
        .on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            go(s);
        })
}

/// A page: `body` scrolls whole, under a bar along the top of the content area. The bar drags
/// the window and holds the sort button and the filter, so they stay in reach. It is clear at
/// rest and frosts over as the page scrolls under it.
/// What sits behind a page and stays put while the page scrolls over it.
struct Backdrop {
    el: El,
    /// Told how far the page has scrolled, in points, in the frame that draws it.
    scrolled: Box<dyn Fn(f32)>,
}

fn shell(s: &State, look: Look, key: String, body: El, tools: bool) -> El {
    shell_over(s, look, key, body, tools, None)
}

fn shell_over(
    s: &State,
    look: Look,
    key: String,
    body: El,
    tools: bool,
    backdrop: Option<Backdrop>,
) -> El {
    let t = look.t;
    let frost = Live::new(0.0_f32);
    let follow = frost.clone();
    let (behind, scrolled) = match backdrop {
        Some(backdrop) => (Some(backdrop.el), Some(backdrop.scrolled)),
        None => (None, None),
    };
    let scrolled_to = s.scroll_y.clone();
    let scroll = col()
        .key(key.clone())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        // The page starts under the bar.
        .pt(BAR_H - space::S4)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        // A row the arrow keys move to stays clear of the top bar and of the player, which
        // both float over the page.
        .scroll_margin(PLAYER_H + PLAYER_GAP + space::S2)
        // A page mounts at its top. One that Back or Forward returned to goes back to where
        // it was scrolled.
        .on_mount(move |s: &mut State, tx| match s.restore_scroll.take() {
            Some(y) => {
                s.scroll_y.set(y);
                tx.scroll_to_y(key.clone(), y);
            }
            None => s.scroll_y.set(0.0),
        })
        .on_scroll_offset(move |at: ScrollPos| {
            scrolled_to.set(at.offset[1]);
            follow.set((at.offset[1] / 24.0).clamp(0.0, 1.0));
            if let Some(scrolled) = &scrolled {
                scrolled(at.offset[1]);
            }
        })
        .child(body)
        // Room to scroll the last row clear of the player.
        .child(el().w_full().h(space::S6 + PLAYER_H + PLAYER_GAP))
        .scroll_bar(look.k);
    let glass = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .backdrop_blur(20.0)
        .fill(t.bg_window.alpha(0.72))
        .live_opacity(&frost)
        .child(
            el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(1.0)
                .fill(t.separator),
        );
    let mut bar = row()
        .key("top-bar")
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(BAR_H)
        .px(space::S8)
        .gap(space::S3)
        .center_y()
        .window_drag()
        .child(glass)
        .child(nav_button(
            t,
            "nav-back",
            "Back",
            &icons::BACK,
            !s.back.is_empty(),
            State::go_back,
        ))
        .child(nav_button(
            t,
            "nav-forward",
            "Forward",
            &icons::FORWARD,
            !s.forward.is_empty(),
            State::go_forward,
        ))
        .child(el().grow(1.0));
    if tools {
        let sortable = s.query().is_some()
            || matches!(
                s.nav,
                Nav::Songs | Nav::Albums | Nav::Album(_) | Nav::Playlist(_) | Nav::Remote(_)
            );
        if sortable {
            bar = bar.child(sort_button(t));
        }
        bar = bar.child(filter_field(s, t));
    }
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        // A sideways two-finger swipe goes back and forward.
        .on_wheel(|s: &mut State, e: rune::WheelEvent, tx| {
            let took = s.swipe(&e);
            if took {
                tx.instant();
            }
            took
        })
        .child(behind.unwrap_or_else(el))
        .child(scroll)
        .child(bar)
        .child(swipe_arrow(s, t))
}

/// The arrow of a page swipe. It slides in from the edge the page comes from as far as the
/// swipe has gone: Back from the sidebar's edge, Forward from the right. Past the point
/// where lifting the fingers turns the page it fills with the accent and grows a little.
fn swipe_arrow(s: &State, t: &Theme) -> El {
    let Some(travel) = s.swipe_travel() else {
        return el();
    };
    const SIDE: f32 = 36.0;
    let back = travel > 0.0;
    let progress = (travel.abs() / crate::SWIPE_COMMIT).min(1.0);
    let ready = travel.abs() >= crate::SWIPE_COMMIT;
    // From just outside the edge to `space-4` inside it.
    let inset = -SIDE + progress * (SIDE + space::S4);
    let glyph = if back { &icons::BACK } else { &icons::FORWARD };
    let chip = row()
        .key("swipe-arrow")
        .size(SIDE, SIDE)
        .radius(SIDE / 2.0)
        .center()
        .fill(if ready { t.accent_fill } else { t.bg_raised })
        .border(1.0, if ready { t.accent_fill } else { t.separator })
        .opacity(0.4 + 0.6 * progress)
        .scale(if ready { 1.15 } else { 1.0 })
        .child(icon(glyph, size::ICON).color(if ready { t.on_accent } else { t.text_primary }));
    let (left, right) = if back {
        (Some(inset), None)
    } else {
        (None, Some(inset))
    };
    row()
        .pin(left, Some(0.0), right, Some(0.0))
        .center_y()
        .child(chip)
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
            if opacity >= 1.0 || STILL.load(Ordering::Relaxed) {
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

/// SearchField: `size-control` tall on `fill-control`, a magnifier, the text, and a clear button
/// once there is text. Focus draws the ring on the field's own edge.
fn field(t: &Theme, key: &str, input: El, has_text: bool, clear: fn(&mut State)) -> El {
    let mut field = row()
        .key(format!("{key}-field"))
        .h(size::CONTROL)
        .px(space::S2)
        .gap(space::S1H)
        .radius(radius::MD)
        .fill(t.fill_control)
        .focus_within_ring(2.0, 0.0, t.focus_ring)
        .center_y()
        .child(icon(&icons::SEARCH, size::ICON).color(t.text_secondary))
        .child(input);
    if has_text {
        field = field.child(
            row()
                .key(format!("{key}-clear"))
                .role("button")
                .label("Clear")
                .size(16.0, 16.0)
                .radius(8.0)
                .center()
                .fill(t.text_tertiary)
                .press_on_down()
                .on_press_tx(move |s: &mut State, tx| {
                    tx.instant();
                    clear(s);
                })
                .child(icon(&icons::CLOSE, 10.0).color(t.bg_window)),
        );
    }
    field
}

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
    field(t, "search", input, !s.search.text.is_empty(), |s| {
        s.search = rune::TextEdit::new("");
        s.search_changed();
    })
    .w_full()
}

/// The field that narrows the list on screen. The same component as search.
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
    field(t, "filter", input, !s.filter.text.is_empty(), |s| {
        s.filter = rune::TextEdit::new("");
        s.refresh();
    })
    .w(180.0)
}

/// The button beside the filter. It opens the sort menu under itself.
fn sort_button(t: &Theme) -> El {
    icon_button(t, "sort-button", "Sort", &icons::SORT, Btn::Normal, false).on_press_tx(
        |s: &mut State, tx| {
            tx.instant();
            menus::open_sort(s, tx);
        },
    )
}

/// "1,234 songs".
pub(crate) fn count(n: usize, noun: &str) -> String {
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

/// The + beside the Playlists heading: names a new, empty playlist, as ⌘N does. The user asked
/// for it; the Sidebar spec keeps actions in menus.
fn new_playlist_button(t: &Theme) -> El {
    row()
        .key("new-playlist-button")
        .role("button")
        .label("New Playlist")
        .help("New Playlist")
        .size(size::SIDEBAR_HEAD_BUTTON, size::SIDEBAR_HEAD_BUTTON)
        .radius(radius::XS)
        .center()
        .hover(t.fill_hover)
        .press(t.fill_press)
        .press_on_down()
        .on_press_tx(|s: &mut State, tx| {
            tx.instant();
            s.start_new_playlist(Vec::new(), tx);
        })
        .child(icon(&icons::PLUS, size::SIDEBAR_HEAD_GLYPH).color(t.text_secondary))
}

/// A sidebar row. Selects on mouse down, and has no hover state.
fn side_row(t: &Theme, key: String, lead: El, label: &str, selected: bool, nav: Nav) -> El {
    let chosen = key.clone();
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
            // The arrow keys now move through the sidebar, from this row.
            s.side_active = true;
            s.side_key = Some(chosen.clone());
        })
        .child(lead)
        .child(
            text(label.to_owned())
                .font(type_::BODY)
                .color(t.text_primary)
                .truncate(),
        )
}

/// A new playlist's row while it is named: a field where its title goes. Return or clicking
/// away makes it, Escape doesn't. Apple can't rename a playlist later, so it is named first.
fn naming_row(t: &Theme, naming: &crate::writes::Naming) -> El {
    let input = text_input(&naming.name, type_::BODY)
        .key("new-playlist")
        .label("Playlist Name")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(t.text_primary)
        .placeholder(crate::writes::UNTITLED, t.text_secondary)
        .on_edit(|s: &mut State| &mut s.naming.as_mut().expect("naming").name)
        .on_input_key(|s: &mut State, key, tx| match key.key {
            Key::Enter => {
                tx.instant();
                s.create_playlist();
                true
            }
            Key::Escape => {
                tx.instant();
                s.cancel_new_playlist();
                tx.blur();
                true
            }
            _ => false,
        })
        .on_focus_change(|s: &mut State, focused, tx| {
            if !focused && s.naming.is_some() {
                tx.instant();
                s.create_playlist();
            }
        });
    row()
        .key("new-playlist-row")
        .w_full()
        .h(size::SIDEBAR_ROW)
        .px(space::S2)
        .gap(space::S2)
        .radius(radius::SM)
        .center_y()
        .fill(t.fill_selected)
        .focus_within_ring(2.0, 0.0, t.focus_ring)
        .child(icon(&icons::PLAYLIST, size::ICON).color(t.accent))
        .child(input)
}

/// What leads a sidebar row for an album or a playlist: its cover at 18px, or a glyph.
fn side_lead(s: &State, t: &Theme, art: &str, glyph: &'static Icon) -> El {
    if art.is_empty() {
        icon(glyph, size::ICON).color(t.accent)
    } else {
        // 18px in a 16px slot, as the icons are.
        artwork(s, t, art, Size::Thumb, 18.0, radius::XS).mx(-1.0)
    }
}

/// A right-click on a sidebar row opens the menu for what it shows.
fn with_menu(row: El, target: Target) -> El {
    row.on_secondary_press(move |s: &mut State, at, tx| {
        tx.instant();
        menus::open(s, target.clone(), at, tx);
    })
}

/// Sidebar: the search field, then Pins, Library and Playlists. The only navigation.
fn sidebar(s: &State, look: Look, titlebar_inset: f32) -> El {
    let t = look.t;
    // One row is selected, even when a pinned playlist shows under Pins and Playlists both.
    let chosen = s.side_selected();
    let picked = |key: &str| chosen.as_deref() == Some(key);
    let mut rows = col()
        .key("sidebar-rows")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(1.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    rows = rows.child(side_row(
        t,
        "nav-Home".to_owned(),
        icon(&icons::HOME, size::ICON).color(t.accent),
        "Home",
        picked("nav-Home"),
        Nav::Home,
    ));
    // Pins first, as in Music. A pin whose album or playlist is gone is skipped.
    let mut pinned = false;
    for pin in &s.prefs.pins {
        let (key, name, art, nav, target) = match pin {
            Pin::Playlist(id) => match s.lib.playlist(id) {
                Some(list) => (
                    format!("pin-{id}"),
                    &list.name,
                    &list.artwork,
                    Nav::Playlist(id.clone()),
                    Target::Playlist(id.clone()),
                ),
                None => continue,
            },
            Pin::Album(id) => match s.lib.album(id) {
                Some(album) => (
                    format!("pin-{id}"),
                    &album.name,
                    &album.artwork,
                    Nav::Album(id.clone()),
                    Target::Album(id.clone()),
                ),
                None => continue,
            },
        };
        if !pinned {
            rows = rows.child(side_head(t, "Pins"));
            pinned = true;
        }
        let selected = picked(&key);
        let lead = side_lead(s, t, art, &icons::PLAYLIST);
        rows = rows.child(with_menu(
            side_row(t, key, lead, name, selected, nav),
            target,
        ));
    }
    let library: [(&str, &'static Icon, Nav); 4] = [
        ("Recently Added", &icons::CLOCK, Nav::RecentlyAdded),
        ("Artists", &icons::MIC, Nav::Artists),
        ("Albums", &icons::ALBUM, Nav::Albums),
        ("Songs", &icons::NOTE, Nav::Songs),
    ];
    rows = rows.child(side_head(t, "Library"));
    for (label, glyph, nav) in library {
        let key = format!("nav-{label}");
        let selected = picked(&key);
        let lead = icon(glyph, size::ICON).color(t.accent);
        rows = rows.child(side_row(t, key, lead, label, selected, nav));
    }
    // The heading shows with no playlists too: its + makes the first.
    rows = rows.child(
        row()
            .w_full()
            .center_y()
            .child(side_head(t, "Playlists").grow(1.0))
            .child(new_playlist_button(t).mt(space::S2)),
    );
    if !s.lib.playlists.is_empty() {
        rows = rows.child(side_row(
            t,
            "nav-All Playlists".to_owned(),
            icon(&icons::GRID, size::ICON).color(t.accent),
            "All Playlists",
            picked("nav-All Playlists"),
            Nav::Playlists,
        ));
    }
    if let Some(naming) = &s.naming {
        rows = rows.child(naming_row(t, naming));
    }
    for playlist in &s.lib.playlists {
        let nav = Nav::Playlist(playlist.id.clone());
        let key = format!("playlist-{}", playlist.id);
        let selected = picked(&key);
        let lead = if matches!(playlist.name.as_str(), "Favorite Songs" | "Favourite Songs") {
            icon(&icons::STAR, size::ICON).color(t.accent)
        } else {
            side_lead(s, t, &playlist.artwork, &icons::PLAYLIST)
        };
        let line = side_row(t, key, lead, &playlist.name, selected, nav);
        rows = rows.child(with_menu(line, Target::Playlist(playlist.id.clone())));
    }
    col()
        .key("sidebar")
        .w(size::SIDEBAR)
        .h_full()
        .pb(space::S2)
        .fill(t.bg_sidebar)
        // Room for the traffic lights. Dragging it moves the window.
        .child(el().w_full().h(titlebar_inset.max(40.0)).window_drag())
        .child(row().w_full().px(space::S2).child(search_field(s, t)))
        .child(el().h(space::S2))
        // The padding is inside the scrolling list, so its scroll bar sits at the edge.
        .child(rows.px(space::S2).scroll_bar(look.k))
        // The list scrolls under the hairline; the account stays put.
        .child(el().w_full().h(1.0).mb(space::S2).fill(t.separator))
        .child(row().w_full().px(space::S2).child(account_button(s, t)))
}

/// The default avatar: a silhouette on a grey disc, as Apple draws an account without a
/// picture. Apple's API gives no picture, so it is always this.
pub(crate) fn avatar(t: &Theme, side: f32) -> El {
    row()
        .size(side, side)
        .radius(side / 2.0)
        .fill(t.artwork_placeholder)
        .center()
        .child(icon(&icons::SILHOUETTE, (side * 0.6).round()).color(t.text_secondary))
}

/// Under "Apple Music": the account's country once connected, else where it stands.
pub(crate) fn account_status(s: &State) -> String {
    match &s.account {
        Account::Connected => s
            .prefs
            .storefront
            .clone()
            .unwrap_or_else(|| "Connected".to_owned()),
        Account::Connecting => "Connecting".to_owned(),
        Account::Disconnected(_) | Account::Failed(_) => "Not Connected".to_owned(),
    }
}

/// The account, at the foot of the sidebar: the avatar, "Apple Music" and its country. It opens
/// the account menu, which leads to Settings. The user asked for it; the Sidebar spec keeps
/// actions in menus, and this is one.
fn account_button(s: &State, t: &Theme) -> El {
    let names = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text("Apple Music")
                .font(type_::BODY)
                .color(t.text_primary)
                .truncate(),
        )
        .child(
            text(account_status(s))
                .font(type_::CALLOUT)
                .color(t.text_secondary)
                .truncate(),
        );
    row()
        .key("account-button")
        .role("button")
        .label("Apple Music Account")
        .help("Account and Settings")
        .w_full()
        .h(ACCOUNT_ROW)
        .px(space::S1H)
        .gap(space::S2)
        .radius(radius::SM)
        .center_y()
        .hover(t.fill_hover)
        .press(t.fill_press)
        .press_on_down()
        .on_press_tx(|s: &mut State, tx| {
            tx.instant();
            menus::open_account(s, tx);
        })
        .child(avatar(t, 28.0))
        .child(names)
        .child(icon(&icons::CHOOSE, size::ICON).color(t.text_tertiary))
}

/// The account button's height: two lines of text beside a 28px avatar.
const ACCOUNT_ROW: f32 = 40.0;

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
    if s.query().is_some() {
        return false;
    }
    match &s.nav {
        Nav::Album(_) => true,
        Nav::Remote(id) => s
            .remote_item(id)
            .is_some_and(|item| item.kind == Kind::Album),
        _ => false,
    }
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
    let narrow = compact(s);
    let number = text(if narrow { "#" } else { "" })
        .font(type_::SECTION)
        .color(t.text_secondary);
    let mut head = row()
        .key("song-head")
        .w_full()
        .h(HEAD_H)
        .px(space::S2)
        .gap(space::S3)
        .center_y()
        .child(row().w(NUM_W).center().child(number));
    let names = |with_artist: bool| {
        let mut cells = row().grow(2.0).min_w(0.0).gap(space::S3).child(head_cell(
            s,
            t,
            "Title",
            SortKey::Title,
        ));
        if with_artist {
            cells = cells.child(head_cell(s, t, "Artist", SortKey::Artist));
        }
        cells
    };
    if narrow {
        head = head.child(names(false));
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
    // Over the More buttons.
    .child(el().w(MORE_W))
}

/// The column that holds a track number, the play glyph on hover and the now-playing bars.
const NUM_W: f32 = 20.0;
/// The More button at the end of a row.
const MORE_W: f32 = 24.0;

/// Three bars for the song that is playing, 12px square. They move while it plays and hold
/// still when paused, and under Reduce Motion.
fn bars(s: &State, color: Color) -> El {
    const MOVING: [f32; 8] = [4.0, 9.0, 12.0, 7.0, 10.0, 5.0, 11.0, 6.0];
    const PAUSED: [f32; 3] = [5.0, 9.0, 6.0];
    let still = STILL.load(Ordering::Relaxed);
    let mut bars = row().key("bars").h(12.0).gap(2.0);
    for (n, paused) in PAUSED.into_iter().enumerate() {
        let height = if still {
            7.0
        } else if s.player.playing() {
            MOVING[(s.beat as usize + n * 3) % MOVING.len()]
        } else {
            paused
        };
        bars = bars.child(
            col()
                .h(12.0)
                .justify_end()
                .child(el().w(2.67).h(height).radius(1.0).fill(color)),
        );
    }
    bars
}

/// SongList's row. `target` is a row of the track list, or a result from the catalogue, which
/// can be played and queued but not selected.
fn song_line(s: &State, t: &Theme, song: &Song, target: Target, i: usize) -> El {
    let track = matches!(target, Target::Track(_));
    let selected = track && s.selected == Some(i);
    let now_playing = s
        .player
        .current()
        .is_some_and(|current| current.id == song.id);
    // Red while the list is in use, grey once the user is somewhere else.
    let lit = selected && s.list_active;
    let (primary, secondary) = if lit {
        (t.on_accent, t.on_accent)
    } else {
        (t.text_primary, t.text_secondary)
    };
    let narrow = track && compact(s);
    let key = if track {
        format!("track-{i}")
    } else {
        format!("catalog-{}", song.id)
    };
    let select = move |s: &mut State| {
        if track {
            s.selected = Some(i);
            s.list_active = true;
            s.side_active = false;
        }
    };
    let mut line = row()
        .key(key.clone())
        .role("row")
        .label(song.name.clone())
        .w_full()
        .h(if narrow { size::ROW_COMPACT } else { size::ROW })
        .px(space::S2)
        .gap(space::S3)
        .radius(radius::SM)
        .center_y()
        .hover_group_pointer()
        // Hover is instant both ways in a list.
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .press_on_down()
        .on_press_tx(move |s: &mut State, tx| {
            // No animation: selection answers in the frame of the press.
            tx.instant();
            select(s);
        })
        .on_double_press_tx({
            let target = target.clone();
            move |s: &mut State, tx| {
                tx.instant();
                s.play(&target);
            }
        })
        .on_secondary_press({
            let target = target.clone();
            move |s: &mut State, at, tx| {
                tx.instant();
                select(s);
                menus::open(s, target.clone(), at, tx);
            }
        });
    line = if lit {
        line.fill(t.accent_fill)
    } else if selected {
        line.fill(t.fill_selected)
    } else {
        line.fill(Color::TRANSPARENT).hover(t.fill_hover)
    };
    // A hairline above every row but the first. It goes next to a selected row, and under the
    // pointer. The element is always there, so selecting changes colours and nothing else.
    // The first row's hairline is the one under the column headings.
    let hairline = (i > 0 || track) && !selected && !(track && i > 0 && s.selected == Some(i - 1));
    let rule = el()
        .pin(Some(space::S2), Some(0.0), Some(space::S2), None)
        .h(1.0)
        .fill(if hairline {
            t.separator
        } else {
            Color::TRANSPARENT
        });
    line = line.child(if hairline {
        rule.group_opacity(1.0, 0.0)
    } else {
        rule
    });

    // The number column: the bars for the song that is playing, else a play glyph under the
    // pointer, over the track number where there is one. A click on it plays.
    let mut number = row()
        .key(format!("{key}-play"))
        .role("button")
        .label("Play")
        .w(NUM_W)
        .h_full()
        .center()
        .press_on_down()
        .on_press_tx({
            let target = target.clone();
            move |s: &mut State, tx| {
                tx.instant();
                select(s);
                s.play(&target);
            }
        });
    if now_playing {
        number = number.child(bars(s, if lit { t.on_accent } else { t.accent }));
    } else {
        if narrow {
            number = number.child(
                text(song.track_no.to_string())
                    .font(type_::NUMBER)
                    .color(secondary)
                    .group_opacity(1.0, 0.0),
            );
        }
        number = number.child(
            row()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .group_opacity(0.0, 1.0)
                .child(icon(&icons::PLAY, 12.0).color(primary)),
        );
    }
    line = line.child(number);

    let title = text(song.name.clone())
        .font(type_::BODY)
        .color(primary)
        .truncate();
    if narrow {
        line = line.child(title.grow(2.0).min_w(0.0));
    } else {
        let titles = col().grow(2.0).min_w(0.0).gap(1.0).child(title).child(link(
            format!("{key}-artist"),
            text(song.artist.clone())
                .font(type_::CALLOUT)
                .color(secondary)
                .truncate(),
            Link::Artist(song.artist.clone()),
        ));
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
                row().grow(1.4).min_w(0.0).child(link(
                    format!("{key}-album"),
                    text(song.album.clone())
                        .font(type_::BODY)
                        .color(secondary)
                        .truncate(),
                    Link::AlbumOf(target.clone()),
                )),
            );
        if dated(s) {
            let added = if track {
                day(s.track_added(i))
            } else {
                String::new()
            };
            line = line.child(text(added).font(type_::NUMBER).color(secondary).w(ADDED_W));
        }
    }
    // More: shown under the pointer and on the selected row. It opens the menu under itself.
    let more_key = format!("{key}-more");
    let more = row()
        .key(more_key.clone())
        .role("button")
        .label("More")
        .size(MORE_W, MORE_W)
        .radius(radius::SM)
        .center()
        .hover(t.fill_hover)
        .press(t.fill_press)
        .press_on_down()
        .on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            select(s);
            menus::open(s, target.clone(), more_key.clone(), tx);
        })
        .child(icon(&icons::MORE, size::ICON).color(primary));
    line.child(time_cell(
        duration(song.duration_ms),
        secondary,
        type_::NUMBER,
    ))
    .child(if selected {
        more
    } else {
        more.group_opacity(0.0, 1.0)
    })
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
        Nav::Remote(id) => {
            let item = s.remote_item(id)?;
            let what = match item.kind {
                Kind::Album => "Album",
                Kind::Playlist => "Playlist",
            };
            let by = Some(item.by.clone()).filter(|by| !by.is_empty());
            (
                &item.artwork,
                &item.name,
                by,
                format!("{what} · {}", tally(s)),
            )
        }
        _ => return None,
    };
    let shadow = |alpha: f32| Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: alpha,
    };
    // `shadow-artwork`: two layers. The only artwork with a shadow.
    let cover = artwork(s, t, art, Size::Tile, size::HERO_ART, radius::MD)
        .shadow(8.0, 24.0, shadow(if dark { 0.5 } else { 0.16 }))
        .shadow(2.0, 5.0, shadow(if dark { 0.3 } else { 0.08 }));
    let mut words = col().grow(1.0).min_w(0.0).child(
        text(name.clone())
            .key("page-title")
            .font(type_::LARGE_TITLE)
            .color(t.text_primary)
            .truncate()
            .selectable(true),
    );
    if let Some(artist) = artist {
        let name = artist.clone();
        let line = text(artist)
            .key("page-artist")
            .font(type_::TITLE)
            .color(t.accent)
            .truncate();
        // Every artist has a page, in the library or not.
        words = words.child(row().child(link("page-artist-link".into(), line, Link::Artist(name))));
    }
    words = words.child(
        text(facts.to_uppercase())
            .font(type_::CAPTION)
            .color(t.text_secondary)
            .truncate()
            .mt(space::S1),
    );
    // Play and Shuffle: both primary, 120px wide, side by side.
    let play = |key: &str, label: &str, glyph: &'static Icon, shuffle: bool| {
        button(t, key, label, Some(glyph), true)
            .min_w(120.0)
            .press_on_down()
            .on_press_tx(move |s: &mut State, tx| {
                tx.instant();
                s.play_all(shuffle);
            })
    };
    words = words.child(
        row()
            .gap(space::S3)
            .mt(space::S5)
            .child(play("page-play", "Play", &icons::PLAY, false))
            .child(play("page-shuffle", "Shuffle", &icons::SHUFFLE, true)),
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
    let key = format!("tracks-{}", s.page);
    let on_page =
        s.query().is_none() && matches!(s.nav, Nav::Album(_) | Nav::Playlist(_) | Nav::Remote(_));
    let filtering = !s.filter.text.trim().is_empty();
    let title = |under: Option<El>| title_block(t, page_title(s), under);
    let found = s.query().and_then(|_| found_shelves(s, t));
    if count == 0 && !filtering {
        let body = match s.query() {
            Some(_) if found.is_some() || !s.catalog.is_empty() => {
                let mut body = col().w_full().child(title(None)).children(found);
                if !s.catalog.is_empty() {
                    body = body.child(catalog_section(s, t));
                }
                body
            }
            Some(query) => Message::new(
                "No Results",
                format!("Nothing in your library matches “{query}”."),
            )
            .build(t),
            None if on_page => match hero(s, t, look.k.dark) {
                // An album whose tracks are on their way: its header, then the rows.
                Some(header) => header,
                None => Message::new("No Songs", "This playlist is empty.".to_owned()).build(t),
            },
            // An empty library during the first sync: draw the empty view, not a loading message.
            None => title(None),
        };
        return shell(s, look, key, body, true);
    }
    // An album or playlist page leads with its header, which already counts the songs.
    let head = match hero(s, t, look.k.dark) {
        Some(header) if on_page => header,
        _ => title(Some(tally_of(t, count, "song"))),
    };
    if count == 0 {
        let message = format!("Nothing here matches “{}”.", s.filter.text.trim());
        let body = col()
            .w_full()
            .child(head)
            .child(Message::new("No Results", message).build(t));
        return shell(s, look, key, body, true);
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
                Some(song) => song_line(s, t, song, Target::Track(i), i),
                None => el().h(row_height(s)),
            },
        )
        .virtual_rows_version(s.rev);
    // The list runs wider than the text around it, so a row's highlight has room.
    let inset = space::S8 - space::S2;
    let mut body = col().w_full().child(head);
    if let Some(found) = found {
        // Under the shelves, the songs get a heading of their own.
        body = body.child(found).child(
            text("Songs")
                .font(type_::HEADLINE)
                .color(t.text_primary)
                .px(space::S8)
                .pb(space::S2),
        );
    }
    body = body.child(col().w_full().px(inset).child(song_head(s, t)).child(rows));
    if on_page && !filtering {
        body = body.children(album_footer(s, t));
    }
    if s.query().is_some() && !s.catalog.is_empty() {
        body = body.child(catalog_section(s, t));
    }
    shell(s, look, key, body, true)
}

/// Under an album's songs, as Apple Music has it: the release date, then how many songs and
/// how long. Playlists have none.
fn album_footer(s: &State, t: &Theme) -> Option<El> {
    let released = match &s.nav {
        Nav::Album(id) => s
            .albums
            .get(id)
            .map(|full| full.release_date.as_str())
            .filter(|date| !date.is_empty())
            .or_else(|| s.lib.album(id).map(|album| album.release_date.as_str()))?,
        Nav::Remote(id) => match s.remote_item(id)?.kind {
            Kind::Album => s
                .albums
                .get(id)
                .map_or("", |full| full.release_date.as_str()),
            Kind::Playlist => return None,
        },
        _ => return None,
    };
    let line = |words: String| text(words).font(type_::CALLOUT).color(t.text_secondary);
    let mut footer = col()
        .key("album-footer")
        .px(space::S8)
        .pt(space::S4)
        .gap(space::S1);
    // A bare year when that is all Apple gives.
    let date = match day(released) {
        long if long.is_empty() => released.get(..4).unwrap_or_default().to_owned(),
        long => long,
    };
    if !date.is_empty() {
        footer = footer.child(line(date));
    }
    Some(footer.child(line(tally(s))))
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
        list = list.child(song_line(s, t, song, Target::Catalog(i), i));
    }
    list
}

// ---------------------------------------------------------------- grids

/// What an AlbumTile shows and does.
struct Tile<'a> {
    /// Unique among the tiles on screen.
    key: String,
    title: &'a str,
    /// The line under the title. An artist has none.
    sub: Option<String>,
    /// Whose it is, when the line under the title is an artist's name: the line is a link.
    by: Option<String>,
    art: &'a str,
    /// An artist: round artwork, the name centred.
    round: bool,
    /// Where a click goes.
    nav: Nav,
    /// What the play and More buttons act on. Without one the tile has no buttons.
    target: Option<Target>,
}

/// AlbumTile: square artwork with a title and one line under it. Hover shows two round
/// buttons on the artwork, play at bottom left and More at bottom right.
fn tile(s: &State, t: &Theme, tile: Tile, side: f32) -> El {
    let Tile {
        key,
        title,
        sub,
        by,
        art,
        round,
        nav,
        target,
    } = tile;
    let corner = if round { side / 2.0 } else { radius::SM };
    let mut cover = el()
        .size(side, side)
        .child(artwork(s, t, art, Size::Tile, side, corner));
    if let Some(target) = &target {
        let more_key = format!("tile-more-{key}");
        let menu_open = s.menu_key.as_deref() == Some(more_key.as_str());
        cover = cover
            .child(
                tile_button(
                    t,
                    format!("tile-play-{key}"),
                    "Play",
                    &icons::PLAY,
                    menu_open,
                )
                .pin(Some(space::S2), None, None, Some(space::S2))
                .on_press_tx({
                    let target = target.clone();
                    move |s: &mut State, tx| {
                        tx.instant();
                        s.play(&target);
                    }
                }),
            )
            .child(
                tile_button(t, more_key.clone(), "More", &icons::MORE, menu_open)
                    .pin(None, None, Some(space::S2), Some(space::S2))
                    .on_press_tx({
                        let target = target.clone();
                        move |s: &mut State, tx| {
                            tx.instant();
                            s.menu_key = Some(more_key.clone());
                            s.rev += 1;
                            menus::open(s, target.clone(), more_key.clone(), tx);
                        }
                    }),
            );
    }
    let mut name = text(title.to_owned())
        .font(type_::BODY)
        .color(t.text_primary)
        .truncate()
        .w(side)
        .mt(if round { space::S2 } else { space::S1H });
    if round {
        name = name.align(Align::Center);
    }
    let mut tile = col()
        .role("button")
        .label(title.to_owned())
        .size(side, side + TILE_TEXT_H)
        .press_on_down()
        .on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            s.go(nav.clone());
        })
        .hover_group_pointer()
        .child(cover)
        .child(name);
    if let Some(target) = target {
        tile = tile.on_secondary_press(move |s: &mut State, at, tx| {
            tx.instant();
            menus::open(s, target.clone(), at, tx);
        });
    }
    let Some(sub) = sub else { return tile };
    let line = text(sub)
        .font(type_::CALLOUT)
        .color(t.text_secondary)
        .truncate();
    tile.child(match by {
        Some(artist) => {
            row()
                .w(side)
                .mt(1.0)
                .child(link(format!("tile-by-{key}"), line, Link::Artist(artist)))
        }
        None => line.w(side).mt(1.0),
    })
}

/// A round `size-control` button over a tile's cover, on `overlay-scrim`. It shows while the
/// pointer is on the tile, turns `accent-fill` under the pointer and shrinks to 92% when
/// pressed.
fn tile_button(t: &Theme, key: String, label: &str, glyph: &'static Icon, shown: bool) -> El {
    let button = row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .size(size::CONTROL, size::CONTROL)
        .radius(size::CONTROL / 2.0)
        .center()
        .fill(t.overlay_scrim)
        .hover_fill(t.accent_fill)
        // No `hover_alone` here: it rests the tile's group, which hides this very button.
        .press_scale(0.92)
        .press_on_down()
        .child(icon(glyph, 14.0).color(t.on_overlay));
    // While the tile's menu is open the pointer is on the menu, and the buttons stay.
    if shown {
        button
    } else {
        button.group_opacity(0.0, 1.0)
    }
}

fn album_tile(s: &State, t: &Theme, i: usize, side: f32) -> El {
    match s.grid.get(i).and_then(|&a| album_spec(s, a as usize)) {
        Some(spec) => tile(s, t, spec, side),
        None => el().size(side, side + TILE_TEXT_H),
    }
}

/// The tile of library album `a`.
fn album_spec(s: &State, a: usize) -> Option<Tile<'_>> {
    let album = s.lib.albums.get(a)?;
    Some(Tile {
        key: album.id.clone(),
        title: &album.name,
        sub: Some(album.artist.clone()),
        by: Some(album.artist.clone()),
        art: &album.artwork,
        round: false,
        nav: Nav::Album(album.id.clone()),
        target: Some(Target::Album(album.id.clone())),
    })
}

fn artist_tile(s: &State, t: &Theme, i: usize, side: f32) -> El {
    match s
        .artist_rows
        .get(i)
        .and_then(|&a| artist_spec(s, a as usize))
    {
        Some(spec) => tile(s, t, spec, side),
        None => el().size(side, side + TILE_TEXT_H),
    }
}

/// The tile of library artist `a`.
fn artist_spec(s: &State, a: usize) -> Option<Tile<'_>> {
    let artist = s.lib.artists.get(a)?;
    Some(Tile {
        key: artist.id.clone(),
        title: &artist.name,
        sub: None,
        by: None,
        // The artist's picture once their page is known, a cover of theirs until then.
        art: match s.artists.get(&artist.name) {
            Some(page) if !page.artwork.is_empty() => &page.artwork,
            _ => s.lib.artist_art.get(a).map_or("", String::as_str),
        },
        round: true,
        nav: Nav::Artist(artist.name.clone()),
        target: None,
    })
}

fn playlist_tile(s: &State, t: &Theme, i: usize, side: f32) -> El {
    match s
        .artist_rows
        .get(i)
        .and_then(|&p| playlist_spec(s, p as usize))
    {
        Some(spec) => tile(s, t, spec, side),
        None => el().size(side, side + TILE_TEXT_H),
    }
}

/// The tile of library playlist `p`.
fn playlist_spec(s: &State, p: usize) -> Option<Tile<'_>> {
    let list = s.lib.playlists.get(p)?;
    let songs = s.lib.playlist_tracks.get(&list.id).map_or(0, Vec::len);
    Some(Tile {
        key: list.id.clone(),
        title: &list.name,
        sub: Some(if songs == 0 {
            "Playlist".to_owned()
        } else {
            count(songs, "song")
        }),
        by: None,
        art: &list.artwork,
        round: false,
        nav: Nav::Playlist(list.id.clone()),
        target: Some(Target::Playlist(list.id.clone())),
    })
}

/// Builds the tile of one library item by its index.
type SpecOf = for<'a> fn(&'a State, usize) -> Option<Tile<'a>>;

/// What a search finds besides songs: a shelf each of artists, albums and playlists.
fn found_shelves(s: &State, t: &Theme) -> Option<El> {
    if s.found.is_empty() {
        return None;
    }
    // The smallest tile, so the songs below stay in view.
    let side = size::TILE;
    let shelves: [(&str, &[u32], SpecOf); 3] = [
        ("Artists", &s.found.artists, artist_spec),
        ("Albums", &s.found.albums, album_spec),
        ("Playlists", &s.found.playlists, playlist_spec),
    ];
    let mut col_ = col()
        .key("found")
        .w_full()
        .px(space::S8)
        .pb(space::S6)
        .gap(space::S8);
    for (title, found, spec) in shelves {
        if found.is_empty() {
            continue;
        }
        let tiles: Vec<El> = found
            .iter()
            .filter_map(|&i| spec(s, i as usize))
            .map(|mut spec| {
                // Keys stay unique when an album and a playlist share a name.
                spec.key = format!("found-{}", spec.key);
                tile(s, t, spec, side)
            })
            .collect();
        col_ = col_.child(
            col()
                .key(format!("found-{title}"))
                .w_full()
                .gap(space::S3)
                .child(text(title).font(type_::HEADLINE).color(t.text_primary))
                .child(strip(format!("found-strip-{title}"), tiles)),
        );
    }
    Some(col_)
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

/// A page of tiles under a title: the tools line, then a grid that fills each row with as many
/// `size-tile` columns as fit.
fn grid_page(
    s: &State,
    look: Look,
    content_w: f32,
    left: El,
    count: usize,
    key: fn(&State, usize) -> String,
    build: fn(&State, &Theme, usize, f32) -> El,
) -> El {
    let t = look.t;
    let top = title_block(t, page_title(s), Some(left));
    let page = format!("grid-{}", s.page);
    if count == 0 {
        let filter = s.filter.text.trim();
        let body = if filter.is_empty() {
            top
        } else {
            let message = Message::new("No Results", format!("Nothing here matches “{filter}”."));
            col().w_full().child(top).child(message.build(t))
        };
        return shell(s, look, page, body, true);
    }
    let (columns, side) = grid_columns(content_w - 2.0 * space::S8);
    let grid = col()
        .key("album-grid")
        .w_full()
        .gaps(space::S5, space::S4)
        .virtual_grid(
            count,
            (side, side + TILE_TEXT_H),
            move |s: &State, i| Cow::Owned(key(s, i)),
            move |s: &State, i| build(s, t, i, side),
        )
        .virtual_grid_cols(columns)
        // Resizing changes the tile size, so the tiles are rebuilt with the width.
        .virtual_rows_version((s.rev, side.to_bits()));
    let body = col()
        .w_full()
        .child(top)
        .child(col().w_full().px(space::S8).child(grid));
    shell(s, look, page, body, true)
}

fn tally_of(t: &Theme, n: usize, noun: &str) -> El {
    text(count(n, noun))
        .font(type_::CALLOUT)
        .color(t.text_secondary)
}

fn album_grid(s: &State, look: Look, content_w: f32) -> El {
    let left = if s.nav == Nav::RecentlyAdded {
        tally_of(look.t, s.grid.len(), "album")
    } else if s.grid.is_empty() && matches!(s.nav, Nav::Artist(_)) {
        // An artist with nothing in the library, whose page is still on its way: the name
        // alone, with no sorts over an empty grid.
        el()
    } else {
        album_sorts(s, look.t)
    };
    let key = |s: &State, i: usize| match s.grid.get(i).and_then(|&a| s.lib.albums.get(a as usize))
    {
        Some(album) => format!("album-{}", album.id),
        None => format!("gone-{i}"),
    };
    grid_page(s, look, content_w, left, s.grid.len(), key, album_tile)
}

/// A row of tiles that scrolls sideways, as every shelf does. It sits in a page with
/// `space-8` at the sides and runs to both edges of it, so tiles scroll out under nothing.
fn strip(key: String, tiles: Vec<El>) -> El {
    let mut line = row().px(space::S8).gap(space::S4);
    for tile in tiles {
        line = line.child(tile);
    }
    // Where the shelf stands: how far it has scrolled and how far it can.
    let at = Rc::new(Cell::new((0.0_f32, 0.0_f32)));
    let seen = at.clone();
    row()
        .key(key)
        .mx(-space::S8)
        .scroll_x()
        .on_scroll_offset(move |pos: ScrollPos| seen.set((pos.offset[0], pos.max[0])))
        // A sideways scroll moves the shelf while it has somewhere to go. At its end the
        // same swipe goes back or forward, as it does anywhere else on the page.
        .on_wheel(move |s: &mut State, e: rune::WheelEvent, _| {
            let (offset, max) = at.get();
            s.shelf_wheel(&e, offset, max);
            false
        })
        .child(line)
}

/// A heading over a section of a page.
fn section_title(t: &Theme, title: &str) -> El {
    text(title.to_owned())
        .font(type_::HEADLINE)
        .color(t.text_primary)
        .truncate()
}

/// An artist's page: their picture across the top with the name and Play, the latest release
/// beside the top songs, then albums and singles. All of it is Apple Music's, cached.
fn artist_page(s: &State, look: Look, content_w: f32) -> El {
    let t = look.t;
    let Some(page) = s.artist_page() else {
        return el();
    };
    let hero_h = (content_w * 0.46).clamp(300.0, 520.0);
    // The picture stays put behind the page. It is sharp at the top and blurs progressively
    // towards the bottom, where the page's first section lies over it. Scrolling blurs all of
    // it and sinks it into the window.
    let picture_h = hero_h + 200.0;
    let blur = Live::new(0.0_f32);
    let sink = Live::new(0.0_f32);
    let mut picture = el()
        .key("artist-hero")
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(picture_h)
        .fill(t.bg_window);
    let still = STILL.load(Ordering::Relaxed);
    let whole = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let layer = |size: Size| {
        let image = s.art.get(&page.artwork, size)?;
        let opacity = if still {
            1.0
        } else {
            s.art.opacity(&page.artwork, size)
        };
        Some(
            whole()
                .pixels_fit(image.pixels(), SurfaceFit::Fill)
                .opacity(opacity),
        )
    };
    // `blur-hero`: copies of the picture, blurred once when it was downloaded, lie over the
    // sharp one as plain images. Two fade in down the picture, the heavier one lower. The
    // third is all blur and shows as the page scrolls.
    for copy in [
        layer(Size::Hero),
        layer(Size::HeroSoft),
        layer(Size::HeroBlur),
        // The fade is on the image itself: a fading group would cost a pass of its own.
        s.art.get(&page.artwork, Size::HeroFull).map(|image| {
            whole()
                .pixels_fit(image.pixels(), SurfaceFit::Fill)
                .live_opacity(&blur)
        }),
    ]
    .into_iter()
    .flatten()
    {
        picture = picture.child(copy);
    }
    let picture = picture
        // The lower part darkens into the window, so the page reads over it.
        .child(
            el().pin(Some(0.0), Some(picture_h * 0.25), Some(0.0), Some(0.0))
                .gradient(t.bg_window.alpha(0.0), t.bg_window),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(t.bg_window)
                .live_opacity(&sink),
        );
    let backdrop = Backdrop {
        el: picture,
        scrolled: Box::new(move |y: f32| {
            // The blur is whole a third of the way up the picture.
            let k = (y / (hero_h * 0.35)).clamp(0.0, 1.0);
            blur.set(k);
            // It sinks into the window more slowly than it blurs.
            let down = (y / (hero_h * 0.8)).clamp(0.0, 1.0);
            sink.set((down * 1.15 - 0.15).clamp(0.0, 1.0));
        }),
    };
    // The name and Play scroll with the page, over the picture.
    let band = el()
        .w_full()
        .h(hero_h)
        // Up under the top bar.
        .mt(-(BAR_H - space::S4));
    let play = row()
        .key("artist-play")
        .role("button")
        .label("Play")
        .size(48.0, 48.0)
        .radius(24.0)
        .center()
        .fill(t.accent_fill)
        .press_scale(0.94)
        .press_on_down()
        .on_press_tx(|s: &mut State, tx| {
            tx.instant();
            s.play(&Target::Top(0));
        })
        .child(icon(&icons::PLAY, 20.0).color(t.on_accent));
    let band = band.child(
        col()
            .pin(Some(0.0), None, Some(0.0), Some(space::S4))
            .items_center()
            .gap(space::S4)
            .child(
                text(page.name.clone())
                    .key("page-title")
                    .font(type_::LARGE_TITLE)
                    .color(t.text_primary)
                    .truncate()
                    .selectable(true),
            )
            .child(if page.top.is_empty() { el() } else { play }),
    );

    let mut body = col().key("artist").w_full().gap(space::S8).child(band);

    // Latest release beside the top songs.
    let mut lead = row().w_full().px(space::S8).gap(space::S8).items_start();
    if let Some(latest) = &page.latest {
        let nav = s.release_nav(&latest.item);
        let facts = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(space::S1)
            .child(
                text(day(&latest.release_date).to_uppercase())
                    .font(type_::CAPTION)
                    .color(t.text_secondary),
            )
            .child(
                text(latest.item.name.clone())
                    .font(type_::BODY_STRONG)
                    .color(t.text_primary)
                    .truncate(),
            )
            .child(
                text(count(latest.tracks as usize, "song"))
                    .font(type_::CALLOUT)
                    .color(t.text_secondary),
            );
        lead = lead.child(
            col()
                .key("artist-latest")
                .w(300.0)
                .gap(space::S3)
                .child(section_title(t, "Latest Release"))
                .child(
                    row()
                        .key("latest-release")
                        .role("button")
                        .label(latest.item.name.clone())
                        .w_full()
                        .gap(space::S4)
                        .center_y()
                        .press_on_down()
                        .on_press_tx(move |s: &mut State, tx| {
                            tx.instant();
                            s.go(nav.clone());
                        })
                        .child(artwork(
                            s,
                            t,
                            &latest.item.artwork,
                            Size::Tile,
                            120.0,
                            radius::MD,
                        ))
                        .child(facts),
                ),
        );
    }
    if !page.top.is_empty() {
        // Five songs, or ten in two columns when there is room. The heading opens them all.
        let room = content_w
            - 2.0 * space::S8
            - if page.latest.is_some() {
                300.0 + space::S8
            } else {
                0.0
            };
        let columns = if room >= 820.0 { 2 } else { 1 };
        let mut songs = row().w_full().gap(space::S6).items_start();
        for c in 0..columns {
            let mut list = col().grow(1.0).min_w(0.0);
            for (i, song) in page.top.iter().enumerate().skip(c * 5).take(5) {
                list = list.child(song_line(s, t, song, Target::Top(i), i));
            }
            songs = songs.child(list);
        }
        let name = page.name.clone();
        let heading = row()
            .key("artist-top-more")
            .role("link")
            .label("All top songs")
            .gap(space::S1)
            .center_y()
            .press_on_down()
            .on_press_tx(move |s: &mut State, tx| {
                tx.instant();
                s.go(Nav::ArtistTop(name.clone()));
            })
            .child(section_title(t, "Top Songs"))
            .child(icon(&icons::FORWARD, 12.0).color(t.text_secondary));
        lead = lead.child(
            col()
                .key("artist-top")
                .grow(1.0)
                .min_w(0.0)
                .gap(space::S2)
                .child(heading)
                // The rows run wider than the heading, so a row's highlight has room.
                .child(songs.mx(-space::S2)),
        );
    }
    if page.latest.is_some() || !page.top.is_empty() {
        body = body.child(lead);
    }

    let (_, side) = grid_columns(content_w - 2.0 * space::S8);
    for (title, releases) in [("Albums", &page.albums), ("Singles & EPs", &page.singles)] {
        if releases.is_empty() {
            continue;
        }
        let mut tiles = Vec::new();
        {
            for release in releases.iter() {
                let spec = Tile {
                    key: format!("{title}-{}", release.item.id),
                    title: &release.item.name,
                    sub: Some(release.release_date.get(..4).unwrap_or_default().to_owned()),
                    by: None,
                    art: &release.item.artwork,
                    round: false,
                    nav: s.release_nav(&release.item),
                    target: Some(Target::Remote(release.item.id.clone())),
                };
                tiles.push(tile(s, t, spec, side));
            }
        }
        body = body.child(
            col()
                .w_full()
                .px(space::S8)
                .gap(space::S3)
                .child(section_title(t, title))
                .child(strip(format!("strip-{title}"), tiles)),
        );
    }
    shell_over(
        s,
        look,
        format!("artist-{}", s.page),
        body,
        false,
        Some(backdrop),
    )
}

/// Home: Apple Music's recommendations as shelves. Each is a `headline` over one row of tiles,
/// as many as fit, with `space-10` between shelves. All of it comes from the cache.
fn home_page(s: &State, look: Look, content_w: f32) -> El {
    let t = look.t;
    let top = title_block(t, page_title(s), None);
    let page = format!("home-{}", s.page);
    if s.home.shelves.is_empty() {
        let message = "Home fills in the next time Musa syncs with Apple Music.".to_owned();
        let body = col()
            .w_full()
            .child(top)
            .child(Message::new("Nothing Here Yet", message).build(t));
        return shell(s, look, page, body, false);
    }
    let (_, side) = grid_columns(content_w - 2.0 * space::S8);
    let mut shelves = col().key("home").w_full().px(space::S8).gap(space::S10);
    for (n, shelf) in s.home.shelves.iter().enumerate() {
        let mut tiles = Vec::new();
        for item in &shelf.items {
            let spec = Tile {
                // The same album can sit on two shelves.
                key: format!("{n}-{}", item.id),
                title: &item.name,
                sub: Some(item.by.clone()),
                // An album's line is its artist. A playlist's is a curator, with no page.
                by: (item.kind == Kind::Album).then(|| item.by.clone()),
                art: &item.artwork,
                round: false,
                nav: Nav::Remote(item.id.clone()),
                target: Some(Target::Remote(item.id.clone())),
            };
            tiles.push(tile(s, t, spec, side));
        }
        shelves = shelves.child(
            col()
                .key(format!("shelf-{n}"))
                .w_full()
                .gap(space::S3)
                .child(
                    text(shelf.title.clone())
                        .font(type_::HEADLINE)
                        .color(t.text_primary)
                        .truncate(),
                )
                .child(strip(format!("strip-{n}"), tiles)),
        );
    }
    shell(
        s,
        look,
        page,
        col().w_full().child(top).child(shelves),
        false,
    )
}

/// Artists as round tiles. Apple gives a library artist no picture, so each shows the cover of
/// one of their albums.
fn artist_grid(s: &State, look: Look, content_w: f32) -> El {
    let left = tally_of(look.t, s.artist_rows.len(), "artist");
    let key = |s: &State, i: usize| {
        let artist = s
            .artist_rows
            .get(i)
            .and_then(|&a| s.lib.artists.get(a as usize));
        match artist {
            Some(artist) => format!("artist-{}", artist.id),
            None => format!("gone-{i}"),
        }
    };
    grid_page(
        s,
        look,
        content_w,
        left,
        s.artist_rows.len(),
        key,
        artist_tile,
    )
}

/// All Playlists.
fn playlist_grid(s: &State, look: Look, content_w: f32) -> El {
    let left = tally_of(look.t, s.artist_rows.len(), "playlist");
    let key = |s: &State, i: usize| {
        let list = s
            .artist_rows
            .get(i)
            .and_then(|&p| s.lib.playlists.get(p as usize));
        match list {
            Some(list) => format!("playlist-tile-{}", list.id),
            None => format!("gone-{i}"),
        }
    };
    grid_page(
        s,
        look,
        content_w,
        left,
        s.artist_rows.len(),
        key,
        playlist_tile,
    )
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
                button(t, "connect", label, None, true)
                    .mt(space::S3)
                    .on_press(|s: &mut State| s.connect()),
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

// ---------------------------------------------------------------- controls

const QUEUE_W: f32 = 300.0;
/// Artwork in the transport bar, and the height of the well it sits in.
const BAR_ART: f32 = 36.0;
/// The now-playing well's height: the artwork, then the progress line under it.
const WELL_H: f32 = 44.0;
/// The scrubber under the pointer: how thick it is and how far it lifts off the bottom.
const HOT_BAR: f32 = 8.0;
const HOT_LIFT: f32 = 5.0;

/// "3:07".
fn clock(seconds: f64) -> String {
    let whole = seconds.max(0.0) as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// The states of an icon button.
#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Normal,
    /// A toggle that is on: `accent` on `fill-selected`.
    On,
    /// `text-tertiary`, no hover, no press.
    Disabled,
}

/// IconButton: a `size-control` square holding one glyph in `text-primary`. `large` is the 36px
/// play button with its 20px glyph.
fn icon_button(
    t: &Theme,
    key: &str,
    label: &str,
    glyph: &'static Icon,
    state: Btn,
    large: bool,
) -> El {
    let (side, glyph_side) = if large {
        (36.0, 20.0)
    } else {
        (size::CONTROL, size::ICON)
    };
    let button = row()
        .key(key.to_owned())
        .label(label.to_owned())
        .size(side, side)
        .radius(radius::SM)
        .center();
    let ink = match state {
        Btn::Normal => t.text_primary,
        Btn::On => t.accent,
        Btn::Disabled => t.text_tertiary,
    };
    let button = button.child(icon(glyph, glyph_side).color(ink));
    if state == Btn::Disabled {
        return button.disabled(true);
    }
    button
        .role("button")
        .help(label.to_owned())
        .fill(if state == Btn::On {
            t.fill_selected
        } else {
            Color::TRANSPARENT
        })
        .hover(t.fill_hover)
        .press(t.fill_press)
        .press_on_down()
}

/// Button: a labelled action, `size-control` tall. Primary is `accent-fill` with `on-accent`
/// text, secondary is `fill-control` with `accent` text. Hover and press lay their fills over it.
pub(crate) fn button(
    t: &Theme,
    key: &str,
    label: &str,
    glyph: Option<&'static Icon>,
    primary: bool,
) -> El {
    let (fill, ink) = if primary {
        (t.accent_fill, t.on_accent)
    } else {
        (t.fill_control, t.accent)
    };
    let mut button = row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .focus_ring(2.0, 2.0, t.focus_ring)
        .h(size::CONTROL)
        .px(14.0)
        .gap(space::S1H)
        .radius(radius::SM)
        .center()
        .fill(fill)
        .hover(t.fill_hover)
        .press(t.fill_press);
    if let Some(glyph) = glyph {
        button = button.child(icon(glyph, size::ICON).color(ink));
    }
    button.child(text(label.to_owned()).font(type_::BODY_STRONG).color(ink))
}

/// What a slider reports: where the pointer is as a fraction, a step from the arrow keys, or
/// that the drag was called off.
#[derive(Clone, Copy)]
enum Slide {
    /// The value under the pointer. `done` is true on release.
    To {
        value: f32,
        done: bool,
    },
    /// Left or right arrow: 5% down or up.
    Step(f32),
    Cancelled,
}

/// The scrubber: a bar `thick` points tall in `fill-press`, filled with `text-primary` up to
/// the value. No thumb, as in Apple Music's player. The bar lies `lift` points above the
/// bottom of its `hit` height, and a press anywhere in that height jumps there and drags
/// from it. Neutral, never the accent.
#[allow(clippy::too_many_arguments)]
fn slider(
    t: &Theme,
    key: &str,
    label: &str,
    value: f32,
    hit: f32,
    thick: f32,
    lift: f32,
    on: fn(&mut State, Slide),
) -> El {
    let value = if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    };
    // Two flexible parts share the width in the value's proportion.
    let (done, left) = (value.max(0.0001), (1.0 - value).max(0.0001));
    let track = row()
        .key(format!("{key}-track"))
        .w_full()
        .h(thick)
        .clip_rounded(thick / 2.0)
        .fill(t.fill_press)
        .child(el().grow(done).h_full().fill(t.text_primary))
        .child(el().grow(left));
    row()
        .key(key.to_owned())
        .role("slider")
        .label(label.to_owned())
        .w_full()
        .h(hit)
        .pb(lift)
        .items_end()
        .focusable(true)
        .focus_ring(2.0, 2.0, t.focus_ring)
        .on_drag(move |s: &mut State, drag: &mut Drag, tx| {
            tx.instant();
            let value = (drag.x / drag.w.max(1.0)).clamp(0.0, 1.0);
            let up = drag.phase == Phase::Up;
            on(
                s,
                if up && drag.cancelled() {
                    Slide::Cancelled
                } else {
                    Slide::To { value, done: up }
                },
            );
        })
        .on_key(move |s: &mut State, event, tx| {
            let step = match event.key {
                Key::Left => -0.05,
                Key::Right => 0.05,
                _ => return false,
            };
            tx.instant();
            on(s, Slide::Step(step));
            true
        })
        .child(track)
}

// ---------------------------------------------------------------- transport bar

/// The scrubber follows the pointer while it drags and seeks once, on release.
fn scrub(s: &mut State, slide: Slide) {
    let duration = s.player.duration();
    match slide {
        Slide::To { value, done: false } => s.scrub = Some(value * duration as f32),
        Slide::To { value, done: true } => {
            s.scrub = None;
            s.player.seek(f64::from(value) * duration);
        }
        Slide::Step(by) => {
            let to = s.player.position() + f64::from(by) * duration;
            s.player.seek(to.clamp(0.0, duration));
        }
        Slide::Cancelled => s.scrub = None,
    }
}

/// The now-playing well: artwork flush left, the title between the two times, artist and
/// album under it, the scrubber along the bottom. With nothing playing, one note glyph.
fn well(s: &State, t: &Theme) -> El {
    let well = el().key("now-playing").grow(1.0).min_w(0.0).h(WELL_H);
    let player = &s.player;
    let Some(song) = player.current() else {
        return well.child(
            row()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .child(icon(&icons::NOTE, size::ICON).color(t.text_tertiary)),
        );
    };
    let duration = player.duration();
    let at = s.scrub.map_or(player.position(), f64::from);
    // An error is a plain sentence where the artist was.
    let by = if player.error.is_some() {
        "Couldn't play this song. Check your connection and your Apple Music subscription."
            .to_owned()
    } else if song.album.is_empty() {
        song.artist.clone()
    } else {
        format!("{} — {}", song.artist, song.album)
    };
    // The pointer is on the scrubber, or dragging it: the bar grows, the times come in over
    // it, and the song steps back behind them.
    let hot = s.scrub_hover || s.scrub.is_some();
    // A click on the title, on the artist and album, or on More opens the song's menu under
    // it: Go to Album, Go to Artist, Show in.
    let menu = |key: &'static str, words: El| {
        row()
            .key(key)
            .role("button")
            .min_w(0.0)
            .cursor(Cursor::Pointer)
            .press_on_down()
            .on_press_tx(move |s: &mut State, tx| {
                tx.instant();
                menus::open(s, Target::Playing, key, tx);
            })
            .child(words.min_w(0.0))
    };
    // On glass the page shows through, so every word here is `text-primary`.
    let titles = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .justify_center()
        .child(
            row().child(menu(
                "playing-title",
                text(song.name.clone())
                    .font(type_::BODY_STRONG)
                    .color(t.text_primary)
                    .truncate(),
            )),
        )
        .child(
            row().child(menu(
                "playing-by",
                text(by)
                    .font(type_::CALLOUT)
                    .color(t.text_primary)
                    .truncate(),
            )),
        );
    let more = icon_button(t, "playing-more", "More", &icons::MORE, Btn::Normal, false)
        .on_press_tx(|s: &mut State, tx| {
            tx.instant();
            menus::open(s, Target::Playing, "playing-more", tx);
        });
    let cover = artwork(s, t, &song.artwork, Size::Thumb, BAR_ART, radius::SM);
    let info = row()
        .key("playing-info")
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(BAR_ART)
        .gap(space::S3)
        .center_y()
        .child(cover)
        .child(titles)
        .child(more)
        .opacity(if hot { 0.12 } else { 1.0 })
        .scale(if hot { 0.94 } else { 1.0 })
        .blur(if hot { 5.0 } else { 0.0 });
    let time = |label: String| text(label).font(type_::TIME_LARGE).color(t.text_primary);
    let times = row()
        .key("playing-times")
        .pin(
            Some(space::S1),
            None,
            Some(space::S1),
            Some(HOT_LIFT + HOT_BAR + space::S1),
        )
        .child(time(clock(at)))
        .child(el().grow(1.0))
        .child(time(format!("-{}", clock(duration - at))))
        .opacity(if hot { 1.0 } else { 0.0 })
        .scale(if hot { 1.0 } else { 0.92 })
        .blur(if hot { 0.0 } else { 4.0 });
    let fraction = if duration > 0.0 {
        (at / duration) as f32
    } else {
        0.0
    };
    let (hit, thick, lift) = if hot {
        (WELL_H - space::S2, HOT_BAR, HOT_LIFT)
    } else {
        (12.0, 3.0, 1.0)
    };
    let scrubber = el().pin(Some(0.0), None, Some(0.0), Some(0.0)).child(
        slider(t, "scrubber", "Position", fraction, hit, thick, lift, scrub).on_hover_change(
            |s: &mut State, on, _| {
                s.scrub_hover = on;
            },
        ),
    );
    // A right-click on what is playing opens its menu too.
    well.child(info)
        .child(times)
        .child(scrubber)
        .on_secondary_press(|s: &mut State, at, tx| {
            tx.instant();
            menus::open(s, Target::Playing, at, tx);
        })
}

/// The player: a capsule of glass floating over the bottom of the content area, with the
/// controls, the now-playing well and Playing Next. The page scrolls under it. This is the
/// user's choice over the design system's fixed TransportBar. The controls inside follow it.
fn transport(s: &State, look: Look, content_w: f32) -> El {
    let t = look.t;
    let player = &s.player;
    let idle = player.current().is_none();
    let act = |button: El, action: fn(&mut State)| {
        button.on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            action(s);
        })
    };
    let toggle = |on: bool| if on { Btn::On } else { Btn::Normal };
    // A disabled control takes no press.
    let needs =
        |button: El, action: fn(&mut State)| if idle { button } else { act(button, action) };
    // With nothing playing, Previous, Play and Next are disabled.
    let needs_song = if idle { Btn::Disabled } else { Btn::Normal };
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
                toggle(player.queue.shuffle),
                false,
            ),
            |s| s.player.toggle_shuffle(),
        ))
        .child(needs(
            icon_button(
                t,
                "previous",
                "Previous",
                &icons::PREVIOUS,
                needs_song,
                false,
            ),
            |s| s.player.previous(),
        ))
        .child(needs(
            icon_button(t, "play", play_label, play_glyph, needs_song, true),
            State::play_pause,
        ))
        .child(needs(
            icon_button(t, "next", "Next", &icons::NEXT, needs_song, false),
            |s| s.player.next(),
        ))
        .child(act(
            icon_button(
                t,
                "repeat",
                repeat_label,
                repeat_glyph,
                toggle(player.queue.repeat != Repeat::Off),
                false,
            ),
            |s| s.player.cycle_repeat(),
        ));
    let queue = act(
        icon_button(
            t,
            "queue-button",
            "Playing Next",
            &icons::QUEUE,
            toggle(s.queue_open),
            false,
        ),
        |s| s.toggle_queue(),
    );
    let width = (content_w - 2.0 * space::S6).clamp(360.0, 760.0);
    row()
        .key("transport")
        .pin(
            Some(((content_w - width) / 2.0).max(0.0)),
            None,
            None,
            Some(PLAYER_GAP),
        )
        .w(width)
        .h(PLAYER_H)
        .px(space::S3)
        .gap(space::S3)
        .center_y()
        .radius(PLAYER_H / 2.0)
        // Liquid glass: a lens over the page, leaning to `bg-raised`. It bends the page at the
        // rim and frosts the middle a little.
        .child(
            crate::glass::player(t.bg_raised)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(PLAYER_H / 2.0),
        )
        // The player is solid to the pointer: a click between its controls stops here and
        // never reaches the page under it.
        .press_on_down()
        .on_press_tx(|_: &mut State, tx| tx.instant())
        .on_secondary_press(|_: &mut State, _, tx| tx.instant())
        .child(controls)
        .child(well(s, t))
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
        .child(
            text("Playing Next")
                .font(type_::HEADLINE)
                .color(t.text_primary),
        );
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
                // By tag: the list may have moved since the drag began, as when the song
                // that was first in it started playing.
                let queue = &mut s.player.queue;
                let from = moved
                    .item_id
                    .parse()
                    .ok()
                    .and_then(|tag| queue.find(Section::Next, tag));
                let Some(from) = from else { return };
                let to = moved.to_index.min(queue.next.len().saturating_sub(1));
                queue.reorder(from, to);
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
                // A plain button: no background, `accent` text.
                .font(type_::BODY_STRONG)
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
                .color(t.text_primary)
                .truncate(),
        )
        .child(link(
            format!("queue-artist-{}", song.id),
            text(song.artist.clone())
                .font(type_::CALLOUT)
                .color(t.text_secondary)
                .truncate(),
            Link::Artist(song.artist.clone()),
        ));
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
        icon_button(t, &key, label, glyph, Btn::Normal, false).group_opacity(0.0, 1.0)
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
