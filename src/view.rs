//! View function for the app.
//! Under `rune dev`, edits to function bodies in this file patch live without restarting.

use rune::tok::{self, type_};
use rune::{Cx, El, col, el, text};

use crate::musickit::AuthStatus;
use crate::{Account, State};

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);

    let (status, action) = match &s.account {
        Account::Disconnected(AuthStatus::Denied | AuthStatus::Restricted) => (
            "Apple Music access is off for Cadence. Turn it on in System Settings, Privacy & Security, Media & Apple Music.".to_owned(),
            Some("Try again"),
        ),
        Account::Disconnected(_) => ("Not connected to Apple Music.".to_owned(), Some("Connect Apple Music")),
        Account::Connecting => ("Connecting…".to_owned(), None),
        Account::Connected { can_play_catalog: true } => ("Connected to Apple Music.".to_owned(), None),
        Account::Connected { can_play_catalog: false } => {
            ("Connected, but this account has no Apple Music subscription.".to_owned(), None)
        }
        Account::Failed(err) => (format!("Couldn't connect: {err}"), Some("Try again")),
    };

    let mut body = col()
        .w_full()
        .h_full()
        .center()
        .gap(16.0)
        .padding(24.0)
        .fill(t.bg)
        .child(text("Cadence").font(type_::TITLE).color(t.text))
        .child(
            text(status)
                .key("status")
                .font(type_::BODY)
                .color(t.text_secondary),
        );

    if let Some(label) = action {
        body = body.child(
            el().key("connect")
                .role("button")
                .label(label)
                .focusable(true)
                .padding(10.0)
                .radius(8.0)
                .fill(tok::accent(0, dark))
                .on_press(|s: &mut State| s.connect())
                .child(text(label).font(type_::LABEL).color(t.text)),
        );
    }
    body
}
