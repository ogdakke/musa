//! The app's menus. They are native: an `NSMenu` at the pointer or under a button, as the
//! design system's Menu component asks. Every menu resolves what it acts on when it opens, so
//! a list that changes while the menu is up can't redirect the choice.

use rune::{PopupAnchor, PopupItem, PopupMenu, Tx};

use crate::model::Song;
use crate::prefs::SortKey;
use crate::{Nav, State, Target};

/// Ahead of a playlist's ID in the Add to Playlist submenu.
const TO: &str = "to:";

/// The account menu, from the button at the foot of the sidebar: where Musa stands with Apple
/// Music, then syncing, then Settings.
pub fn open_account(s: &State, tx: &mut Tx) {
    let connected = s.account == crate::Account::Connected;
    let status = if connected {
        "Connected to Apple Music"
    } else {
        "Not Connected to Apple Music"
    };
    let mut menu = PopupMenu::new().item(PopupItem::new("status", status).enabled(false));
    if !connected {
        menu = menu.item(PopupItem::new("connect", "Connect Apple Music").symbol("link"));
    }
    let menu = menu
        .separator()
        .item(
            PopupItem::new("sync", "Sync Library")
                .symbol("arrow.clockwise")
                .enabled(connected && !s.syncing),
        )
        .separator()
        .item(
            PopupItem::new("settings", "Settings…")
                .symbol("gearshape")
                .key_equivalent("cmd+comma".parse().expect("a shortcut")),
        );
    // Last, as what removes always is. It asks first.
    let menu = if connected {
        menu.separator().item(
            PopupItem::new("disconnect", "Disconnect…")
                .symbol("rectangle.portrait.and.arrow.right")
                .enabled(s.can_disconnect()),
        )
    } else {
        menu
    };
    tx.popup_menu(menu, "account-button", |s: &mut State, picked, tx| {
        tx.instant();
        match picked {
            Some("disconnect") => s.disconnect(),
            Some("connect") => s.connect(),
            Some("sync") => s.sync_now(),
            Some("settings") => s.open_settings(tx),
            _ => {}
        }
    });
}

/// The sort menu of the album grid.
fn open_album_sort(s: &State, tx: &mut Tx) {
    use crate::prefs::AlbumSort;
    let by = |id: &str, title: &str, sort: AlbumSort| {
        PopupItem::new(id, title).checked(s.prefs.album_sort == sort)
    };
    let menu = PopupMenu::new()
        .item(by("added", "Date Added", AlbumSort::Added))
        .item(by("title", "Title", AlbumSort::Title))
        .item(by("artist", "Artist", AlbumSort::Artist))
        .item(by("year", "Year", AlbumSort::Year));
    tx.popup_menu(menu, "sort-button", |s: &mut State, picked, tx| {
        tx.instant();
        match picked {
            Some("added") => s.sort_albums(AlbumSort::Added),
            Some("title") => s.sort_albums(AlbumSort::Title),
            Some("artist") => s.sort_albums(AlbumSort::Artist),
            Some("year") => s.sort_albums(AlbumSort::Year),
            _ => {}
        }
    });
}

/// Opens the menu for a song, an album or a playlist.
///
/// The order is the design system's: playback, library, navigation, then what removes. An
/// action Musa can't perform is there but disabled, so the menu keeps its shape: Apple's API
/// can't remove from the library.
pub fn open(s: &State, target: Target, anchor: impl Into<PopupAnchor>, tx: &mut Tx) {
    let song: Option<Song> = s.target_song(&target).cloned();
    // Songs from the catalogue have no album or artist page in Musa yet.
    let in_library = song.as_ref().is_some_and(|song| song.id.starts_with("i."));
    // Where "Go to Album" and "Go to Artist" lead, if anywhere.
    let (album, artist) = match (&target, &song) {
        (Target::Album(id), _) => (
            Some(id.clone()),
            s.lib.album(id).map(|album| album.artist.clone()),
        ),
        // Every song has an artist page. A library song names its album too. Any other
        // song's album is looked up when asked for.
        (_, Some(song)) => (
            Some(song.album_id.clone()).filter(|id| in_library && !id.is_empty()),
            Some(song.artist.clone()).filter(|name| !name.is_empty()),
        ),
        _ => (None, None),
    };
    // Any other song has an album too: the catalogue's, fetched when asked for.
    let lookup = song.clone().filter(|_| album.is_none());
    let on_album = album
        .as_ref()
        .is_some_and(|id| s.nav == Nav::Album(id.clone()));
    let on_artist = artist
        .as_ref()
        .is_some_and(|name| s.nav == Nav::Artist(name.clone()));
    let item = |id: &str, title: &str, symbol: &str| PopupItem::new(id, title).symbol(symbol);
    let songs = s.songs_of(&target);
    let library_add = s.library_add(&target);
    // Add to Playlist: a new one, then every playlist of the user's own, as in Music.
    let mut playlists = PopupMenu::new()
        .item(item("new-playlist", "New Playlist…", "plus"))
        .separator();
    for list in s.editable_playlists() {
        playlists = playlists.item(PopupItem::new(format!("{TO}{}", list.id), &list.name));
    }
    let mut menu = PopupMenu::new()
        .item(item(
            "next",
            "Play Next",
            "text.line.first.and.arrowtriangle.forward",
        ))
        .item(item(
            "last",
            "Add to Queue",
            "text.line.last.and.arrowtriangle.forward",
        ))
        .separator()
        .item(item("add", "Add to Library", "plus").enabled(library_add.is_some()))
        .submenu_enabled("Add to Playlist", playlists, !songs.is_empty());
    // Songs only: Apple's API rates albums and playlists, but doesn't say which are favourites.
    menu = match &song {
        Some(song) if s.is_favorite(song) => {
            menu.item(item("unfavorite", "Undo Favorite", "star.slash"))
        }
        Some(_) => menu.item(item("favorite", "Favorite", "star")),
        None => menu.item(item("favorite", "Favorite", "star").enabled(false)),
    };
    if State::pin_of(&target).is_some() {
        let title = if s.is_pinned(&target) { "Unpin" } else { "Pin" };
        menu = menu.item(item("pin", title, "pin"));
    }
    if !matches!(target, Target::Playlist(_) | Target::Remote(_)) {
        menu = menu.separator();
        // On the song that is playing: where it is playing from.
        let playing = s.player.current().map(|song| &song.id) == song.as_ref().map(|song| &song.id);
        if playing && s.playing_from().is_some_and(|nav| *nav != s.nav) {
            let title = format!("Show in {}", s.player.queue.source);
            menu = menu.item(item("show", &title, "arrow.up.forward.square"));
        }
        menu = menu
            .item(
                item("album", "Go to Album", "square.stack")
                    .enabled((album.is_some() || lookup.is_some()) && !on_album),
            )
            .item(
                item("artist", "Go to Artist", "music.mic").enabled(artist.is_some() && !on_artist),
            );
    }
    menu = menu
        .separator()
        .item(item("remove", "Remove from Library", "trash").enabled(false));
    tx.popup_menu(menu, anchor, move |s: &mut State, picked, tx| {
        tx.instant();
        if s.menu_key.take().is_some() {
            s.rev += 1;
        }
        match picked {
            Some("next") => s.player.play_next(songs.clone()),
            Some("last") => s.player.play_last(songs.clone()),
            Some("add") => {
                if let Some(add) = library_add.clone() {
                    s.add_to_library(add);
                }
            }
            Some("new-playlist") => s.start_new_playlist(songs.clone(), tx),
            Some(picked) if picked.starts_with(TO) => {
                s.add_to_playlist(&picked[TO.len()..], songs.clone());
            }
            Some("favorite") | Some("unfavorite") => {
                if let Some(song) = song.clone() {
                    s.set_favorite(song, picked == Some("favorite"));
                }
            }
            Some("pin") => s.toggle_pin(&target),
            Some("show") => s.show_playing(tx),
            Some("album") => {
                if let Some(id) = album {
                    s.go(Nav::Album(id));
                } else if let Some(song) = &lookup {
                    s.go_to_album(song);
                }
            }
            Some("artist") => {
                if let Some(name) = artist {
                    s.go(Nav::Artist(name));
                }
            }
            _ => {}
        }
    });
}

/// Opens the menu under the sort button: every order the track list can take. On a view with
/// no Play and Shuffle buttons of its own, those are here too.
pub fn open_sort(s: &State, tx: &mut Tx) {
    if s.query().is_none() && s.nav == Nav::Albums {
        return open_album_sort(s, tx);
    }
    let sort = s.sort();
    let by = |id: &str, title: &str, key: SortKey| {
        PopupItem::new(id, title).checked(sort.is_some_and(|sort| sort.key == key))
    };
    let mut menu = PopupMenu::new()
        .item(by("added", "Date Added", SortKey::Added))
        .item(by("title", "Title", SortKey::Title))
        .item(by("artist", "Artist", SortKey::Artist))
        .item(by("album", "Album", SortKey::Album))
        .item(by("time", "Time", SortKey::Time))
        .separator()
        .item(
            PopupItem::new("reverse", "Reverse Order")
                .checked(sort.is_some_and(|sort| sort.descending))
                .enabled(sort.is_some()),
        );
    let has_buttons =
        s.query().is_none() && matches!(s.nav, Nav::Album(_) | Nav::Playlist(_) | Nav::Remote(_));
    if !has_buttons {
        menu = menu
            .separator()
            .item(PopupItem::new("play", "Play").symbol("play.fill"))
            .item(PopupItem::new("shuffle", "Shuffle").symbol("shuffle"));
    }
    tx.popup_menu(menu, "sort-button", |s: &mut State, picked, tx| {
        tx.instant();
        match picked {
            Some("added") => s.set_sort(SortKey::Added),
            Some("title") => s.set_sort(SortKey::Title),
            Some("artist") => s.set_sort(SortKey::Artist),
            Some("album") => s.set_sort(SortKey::Album),
            Some("time") => s.set_sort(SortKey::Time),
            Some("reverse") => s.reverse_sort(),
            Some("play") => s.play_all(false),
            Some("shuffle") => s.play_all(true),
            _ => {}
        }
    });
}
