//! The Apple Music account: where it is, and disconnecting from it. Apple Music's API has no
//! profile, so there is no name or picture to show; the storefront's country is all Apple says.
//! It is kept in prefs and drawn from there; a refresh after launch picks up changes.

use rune::AppHandle;

use crate::State;

/// The storefront's country, from `/v1/me/storefront`.
fn storefront_name(json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    value["data"][0]["attributes"]["name"]
        .as_str()
        .map(str::to_owned)
}

/// Asks Apple Music where the account is, on a background thread, and lands it if it changed.
pub fn refresh(handle: AppHandle<State>) {
    let _ = std::thread::Builder::new()
        .name("account".into())
        .spawn(move || {
            let client = crate::api::Client::new();
            let Some(country) = client
                .get("/v1/me/storefront")
                .ok()
                .and_then(|json| storefront_name(&json))
            else {
                return;
            };
            handle.update(move |s, _| {
                if s.prefs.storefront.as_deref() != Some(&country) {
                    s.prefs.storefront = Some(country);
                    s.prefs.save();
                }
            });
        });
}

impl State {
    /// Once the window is up: the account's country, then a sync. Neither after the user
    /// disconnected.
    pub fn after_launch(&mut self) {
        if self.account == crate::Account::Connected {
            refresh(self.handle.clone());
            crate::start_sync(self.handle.clone());
        }
    }

    /// Whether Disconnect can run now. Not while a sync is running: it would write the
    /// library back to disk after Disconnect cleared it.
    pub fn can_disconnect(&self) -> bool {
        self.account == crate::Account::Connected && !self.syncing
    }

    /// Asks first, then disconnects: playback stops, and the library and everything cached
    /// from Apple Music are cleared from memory and disk. Musa stays disconnected across
    /// launches until the user connects again. macOS has no way for an app to give up its
    /// Apple Music access, so the confirmation says where to turn it off.
    pub fn disconnect(&mut self) {
        if !self.can_disconnect() {
            return;
        }
        let answer = rune::MessageDialog::warning("Disconnect Apple Music?")
            .detail(
                "Musa stops playing, forgets your library and stops syncing. Your music stays \
                 in Apple Music. To take away Musa's access entirely, turn it off in System \
                 Settings, Privacy & Security, Media & Apple Music.",
            )
            .button(rune::MessageButton::destructive("Disconnect"))
            .button(rune::MessageButton::cancel("Cancel"))
            .show();
        if answer != Some(0) {
            return;
        }
        self.player.clear();
        self.home = Default::default();
        self.albums = Default::default();
        self.artists = Default::default();
        self.catalog.clear();
        self.back.clear();
        self.forward.clear();
        self.set_library(crate::library::Library::default());
        self.account = crate::Account::Disconnected(crate::musickit::auth_status());
        self.sync_error = None;
        let prefs = &mut self.prefs;
        prefs.disconnected = true;
        prefs.pins.clear();
        prefs.playing_from = None;
        prefs.page = None;
        prefs.synced_at = None;
        prefs.storefront = None;
        prefs.save();
        let db = crate::sync::cache_path();
        let files = [
            db.with_extension("db-wal"),
            db.with_extension("db-shm"),
            db,
            crate::home::Home::default_path(),
            crate::albums::Albums::default_path(),
            crate::artists::Artists::default_path(),
        ];
        let _ = rune::task::spawn("disconnect", move || {
            for file in files {
                let _ = std::fs::remove_file(file);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storefront_reads_the_country() {
        let json = r#"{"data":[{"id":"fi","type":"storefronts","attributes":{"name":"Finland"}}]}"#;
        assert_eq!(storefront_name(json).as_deref(), Some("Finland"));
        assert_eq!(storefront_name(r#"{"data":[]}"#), None);
    }
}
