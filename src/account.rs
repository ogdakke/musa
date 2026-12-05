//! The Apple Music account: connecting is in `lib.rs`, disconnecting is here. Apple Music's
//! API has no profile, so there is no name or picture to show.

use crate::State;

impl State {
    /// Once the window is up: a sync, unless the user disconnected.
    pub fn after_launch(&mut self) {
        if self.account == crate::Account::Connected {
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
