//! Settings: a window of its own, opened from the account menu in the sidebar or with ⌘,. It
//! shares the app's state, so what it shows is always current and what it changes shows at
//! once in the main window.

use rune::{
    Chrome, Cx, El, PopupItem, PopupMenu, SharedWindowSpec, Tx, WindowOptions, col, el, icon, row,
    text,
};

use crate::prefs::Appearance;
use crate::theme::{Theme, icons, radius, size, space, type_};
use crate::view::{button, count};
use crate::{Account, State};

const WIDTH: f32 = 460.0;
/// A row of a settings group.
const ROW: f32 = 40.0;

/// Seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// When the library last synced, said the way a person would: "Just now", "5 minutes ago".
pub fn synced_text(synced_at: Option<u64>, now: u64) -> String {
    let Some(at) = synced_at else {
        return "Never".to_owned();
    };
    let ago = now.saturating_sub(at);
    let plural = |n: u64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match ago {
        0..60 => "Just now".to_owned(),
        60..3_600 => plural(ago / 60, "minute"),
        3_600..86_400 => plural(ago / 3_600, "hour"),
        86_400..172_800 => "Yesterday".to_owned(),
        _ => plural(ago / 86_400, "day"),
    }
}

impl State {
    /// Opens Settings, or brings it forward if it is open.
    pub fn open_settings(&mut self, tx: &mut Tx) {
        if let Some(window) = &self.settings {
            window.open();
            window.focus();
            return;
        }
        // A plain titled window, as every Mac app's Settings: the title in the titlebar, the
        // content under it, a fixed size that fits the content.
        let chrome = Chrome {
            full_size_content: false,
            traffic_lights: None,
            drag_regions: false,
        };
        let options = WindowOptions {
            resizable: false,
            ..WindowOptions::default()
        };
        let spec = SharedWindowSpec::new("settings", "Settings", (WIDTH, 360.0), view)
            .chrome(chrome)
            .options(options)
            .fit_content_height()
            .centered()
            .keep_running();
        self.settings = Some(tx.open_shared_window(spec));
    }

    /// Refreshes the library from Apple Music now, unless it is already.
    pub fn sync_now(&mut self) {
        if self.syncing || self.account != Account::Connected {
            return;
        }
        // Set here too, so a second press before the sync thread starts does nothing.
        self.syncing = true;
        self.sync_error = None;
        crate::start_sync(self.handle.clone());
    }

    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.prefs.appearance = appearance;
        self.handle.set_color_scheme(appearance.scheme());
    }
}

/// The Appearance pop-up's menu: one choice per appearance, the current one checked.
fn open_appearance(s: &State, tx: &mut Tx) {
    let mut menu = PopupMenu::new();
    for choice in Appearance::ALL {
        menu = menu.item(
            PopupItem::new(choice.label(), choice.label()).checked(s.prefs.appearance == choice),
        );
    }
    tx.popup_menu(menu, "appearance-button", |s: &mut State, picked, tx| {
        tx.instant();
        if let Some(choice) = Appearance::ALL
            .into_iter()
            .find(|a| Some(a.label()) == picked)
        {
            s.set_appearance(choice);
        }
    });
}

/// A section heading over a group, as the sidebar's.
fn heading(t: &Theme, title: &str) -> El {
    text(title.to_owned())
        .font(type_::SECTION)
        .color(t.text_secondary)
        .px(space::S3)
        .pb(space::S1H)
}

/// Rows on one rounded fill, with a hairline between each.
fn group(t: &Theme, rows: Vec<El>) -> El {
    let mut group = col().w_full().radius(radius::MD).fill(t.fill_control);
    for (i, line) in rows.into_iter().enumerate() {
        if i > 0 {
            group = group.child(el().h(1.0).mx(space::S3).fill(t.separator));
        }
        group = group.child(line);
    }
    group
}

/// A label on the left, what it is set to on the right.
fn line(t: &Theme, label: &str, value: El) -> El {
    row()
        .w_full()
        .h(ROW)
        .px(space::S3)
        .gap(space::S3)
        .center_y()
        .child(
            text(label.to_owned())
                .font(type_::BODY)
                .color(t.text_primary)
                .grow(1.0),
        )
        .child(value)
}

fn value(t: &Theme, text_: String) -> El {
    text(text_)
        .font(type_::BODY)
        .color(t.text_secondary)
        .truncate()
}

/// A secondary button that can't be pressed: `text-tertiary` on `fill-control`.
fn disabled_button(t: &Theme, key: &str, label: &str) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .h(size::CONTROL)
        .px(14.0)
        .radius(radius::SM)
        .center()
        .fill(t.fill_control)
        .child(
            text(label.to_owned())
                .font(type_::BODY_STRONG)
                .color(t.text_tertiary),
        )
}

/// A Mac pop-up button: what is chosen, then the up-and-down glyph. It opens a native menu.
fn popup_button(t: &Theme, key: &'static str, label: &str) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .focus_ring(2.0, 2.0, t.focus_ring)
        .h(size::CONTROL)
        .pl(space::S3)
        .pr(space::S1H)
        .gap(space::S1)
        .radius(radius::SM)
        .center_y()
        .fill(t.fill_control)
        .hover(t.fill_hover)
        .press(t.fill_press)
        .press_on_down()
        .child(
            text(label.to_owned())
                .font(type_::BODY)
                .color(t.text_primary),
        )
        .child(icon(&icons::CHOOSE, size::ICON).color(t.text_secondary))
}

/// The account, at the top: the avatar, "Apple Music", where it is or that it isn't
/// connected, and the button that connects or disconnects.
fn account_card(s: &State, t: &Theme) -> El {
    let action = match &s.account {
        Account::Connected if s.can_disconnect() => {
            button(t, "disconnect", "Disconnect…", None, false)
                .on_press(|s: &mut State| s.disconnect())
        }
        Account::Connected | Account::Connecting => disabled_button(t, "disconnect", "Disconnect…"),
        Account::Disconnected(_) | Account::Failed(_) => {
            button(t, "settings-connect", "Connect", None, true).on_press(|s: &mut State| {
                s.connect();
            })
        }
    };
    let names = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::HALF)
        .child(
            text("Apple Music")
                .font(type_::HEADLINE)
                .color(t.text_primary),
        )
        .child(
            text(crate::view::account_status(s))
                .font(type_::BODY)
                .color(t.text_secondary)
                .truncate(),
        );
    row()
        .key("account-card")
        .w_full()
        .padding(space::S4)
        .gap(space::S3)
        .radius(radius::MD)
        .fill(t.fill_control)
        .center_y()
        .child(crate::view::avatar(t, 48.0))
        .child(names)
        .child(action)
}

fn library_line(s: &State, t: &Theme) -> El {
    let lib = &s.lib;
    let summary = format!(
        "{}, {}, {}",
        count(lib.songs.len(), "song"),
        count(lib.albums.len(), "album"),
        count(lib.playlists.len(), "playlist"),
    );
    line(t, "In Your Library", value(t, summary))
}

fn sync_line(s: &State, t: &Theme) -> El {
    let when = value(t, synced_text(s.prefs.synced_at, now()));
    let sync = if s.syncing || s.account != Account::Connected {
        disabled_button(t, "sync-now", "Sync Now")
    } else {
        button(t, "sync-now", "Sync Now", None, false).on_press(|s: &mut State| s.sync_now())
    };
    line(
        t,
        "Last Synced",
        row().gap(space::S3).center_y().child(when).child(sync),
    )
}

/// The Settings window.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = Theme::get(cx.system_dark());
    let mut music = col()
        .w_full()
        .child(heading(t, "Library"))
        .child(group(t, vec![library_line(s, t), sync_line(s, t)]));
    // An error says what happened and what to do.
    if let Some(err) = &s.sync_error {
        music = music.child(
            text(format!("{err}. Check your connection and try again."))
                .key("sync-error")
                .font(type_::CALLOUT)
                .color(t.text_secondary)
                .wrap()
                .px(space::S3)
                .pt(space::S1H),
        );
    }
    let appearance = popup_button(t, "appearance-button", s.prefs.appearance.label()).on_press_tx(
        |s: &mut State, tx| {
            tx.instant();
            open_appearance(s, tx);
        },
    );
    let look = col()
        .w_full()
        .child(heading(t, "General"))
        .child(group(t, vec![line(t, "Appearance", appearance)]));
    col()
        .key("settings")
        .w(WIDTH)
        .padding(space::S6)
        .gap(space::S6)
        .fill(t.bg_window)
        .child(account_card(s, t))
        .child(music)
        .child(look)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_synced_reads_as_a_person_would_say_it() {
        let now = 1_000_000;
        assert_eq!(synced_text(None, now), "Never");
        assert_eq!(synced_text(Some(now - 5), now), "Just now");
        assert_eq!(synced_text(Some(now - 60), now), "1 minute ago");
        assert_eq!(synced_text(Some(now - 300), now), "5 minutes ago");
        assert_eq!(synced_text(Some(now - 7_200), now), "2 hours ago");
        assert_eq!(synced_text(Some(now - 90_000), now), "Yesterday");
        assert_eq!(synced_text(Some(now - 3 * 86_400), now), "3 days ago");
        // A clock set back doesn't make a sync from the future.
        assert_eq!(synced_text(Some(now + 50), now), "Just now");
    }
}
