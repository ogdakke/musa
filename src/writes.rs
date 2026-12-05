//! What the user changes in their library: new playlists, songs added to playlists and to the
//! library, and favourites.
//!
//! Every change shows at once. Apple hears about it on a task thread, and the cache is written
//! there too. If Apple says no, the change is taken back and an alert says why.
//!
//! Apple's public API can't remove, rename or reorder anything, so neither can Musa.

use rune::{MessageDialog, TextEdit, Tx};

use crate::model::{Album, Playlist, Song};
use crate::{Nav, State, Target, api, catalog_client, store, sync};

/// The name a playlist gets when it is left blank, as in Music.
pub const UNTITLED: &str = "Untitled Playlist";

/// A playlist made here that Apple hasn't answered for yet has an ID starting with this.
const PENDING: &str = "new.";

/// A playlist being named in the sidebar, and the songs it starts with.
pub struct Naming {
    pub name: TextEdit,
    pub songs: Vec<Song>,
}

/// Where a playlist named `name` goes among the others, which are in sidebar order: by name,
/// ignoring case.
pub fn playlist_slot<'a>(names: impl IntoIterator<Item = &'a str>, name: &str) -> usize {
    let name = name.to_lowercase();
    names
        .into_iter()
        .take_while(|other| other.to_lowercase() <= name)
        .count()
}

/// Whether two songs are the same recording: the same ID, or the same catalogue song.
fn same(a: &Song, b: &Song) -> bool {
    a.id == b.id
        || (!a.catalog_id.is_empty() && a.catalog_id == b.catalog_id)
        || (a.catalog_id.is_empty() && !b.catalog_id.is_empty() && a.id == b.catalog_id)
        || (b.catalog_id.is_empty() && !a.catalog_id.is_empty() && b.id == a.catalog_id)
}

/// Tells the user a change didn't go through. A native alert; nothing in a headless run.
fn alert(title: &str, err: &api::Error) {
    let _ = MessageDialog::error(title)
        .detail(format!("{err}."))
        .try_show();
}

impl State {
    /// Playlists songs can be added to: the user's own, in sidebar order, once Apple has them.
    pub fn editable_playlists(&self) -> impl Iterator<Item = &Playlist> {
        self.lib
            .playlists
            .iter()
            .filter(|p| p.can_edit && !p.id.starts_with(PENDING))
    }

    /// The playlist Music keeps of the songs the user favourited.
    pub fn favorites_playlist(&self) -> Option<&Playlist> {
        self.lib.playlists.iter().find(|p| {
            !p.can_edit && matches!(p.name.as_str(), "Favorite Songs" | "Favourite Songs")
        })
    }

    /// Whether `song` is a favourite: it is in the Favourite Songs playlist.
    pub fn is_favorite(&self, song: &Song) -> bool {
        self.favorites_playlist()
            .and_then(|p| self.lib.playlist_tracks.get(&p.id))
            .is_some_and(|tracks| tracks.iter().any(|t| same(t, song)))
    }

    /// Whether `song` is in the library already.
    pub fn in_library(&self, song: &Song) -> bool {
        song.id.starts_with("i.") || self.lib.songs.iter().any(|t| same(t, song))
    }

    /// Opens the field in the sidebar that names a new playlist holding `songs`.
    pub fn start_new_playlist(&mut self, songs: Vec<Song>, tx: &mut Tx) {
        let mut name = TextEdit::new(UNTITLED);
        name.set_selection(0, UNTITLED.len());
        self.naming = Some(Naming { name, songs });
        tx.focus("new-playlist", false);
        tx.scroll_into_view("new-playlist");
    }

    /// Closes the naming field without making anything.
    pub fn cancel_new_playlist(&mut self) {
        self.naming = None;
    }

    /// Makes the playlist being named and opens it. It shows at once; Apple gives it its ID a
    /// moment later.
    pub fn create_playlist(&mut self) {
        let Some(Naming { name, songs }) = self.naming.take() else {
            return;
        };
        let name = match name.text.trim() {
            "" => UNTITLED.to_owned(),
            name => name.to_owned(),
        };
        self.made += 1;
        let pending = format!("{PENDING}{}", self.made);
        let made = Playlist {
            id: pending.clone(),
            name: name.clone(),
            can_edit: true,
            ..Playlist::default()
        };
        let at = playlist_slot(self.lib.playlists.iter().map(|p| p.name.as_str()), &name);
        self.lib.playlists.insert(at, made);
        self.lib
            .playlist_tracks
            .insert(pending.clone(), songs.clone());
        self.go(Nav::Playlist(pending.clone()));
        self.side_key = Some(format!("playlist-{pending}"));
        if !self.online {
            return;
        }
        let handle = self.handle.clone();
        let _ = rune::task::spawn("create playlist", move || {
            let made = catalog_client().create_playlist(&name, &songs);
            if let Ok(made) = &made
                && let Ok(mut store) = store::Store::open(&sync::cache_path())
            {
                let names = store.playlist_names().unwrap_or_default();
                let at = playlist_slot(names.iter().map(String::as_str), &made.name);
                let _ = store.put_playlist(at, made, &songs);
            }
            handle.update(move |s, _| match made {
                Ok(made) => s.playlist_made(&pending, made),
                Err(err) => {
                    s.drop_playlist(&pending);
                    alert("Couldn't Make the Playlist", &err);
                }
            });
        });
    }

    /// Apple made the playlist shown as `pending`: it takes Apple's ID everywhere it is used.
    fn playlist_made(&mut self, pending: &str, made: Playlist) {
        let id = made.id.clone();
        if let Some(slot) = self.lib.playlists.iter_mut().find(|p| p.id == pending) {
            *slot = Playlist {
                name: slot.name.clone(),
                ..made
            };
        }
        if let Some(tracks) = self.lib.playlist_tracks.remove(pending) {
            self.lib.playlist_tracks.insert(id.clone(), tracks);
        }
        let old = Nav::Playlist(pending.to_owned());
        let new = Nav::Playlist(id.clone());
        for place in self.back.iter_mut().chain(self.forward.iter_mut()) {
            if place.nav == old {
                place.nav = new.clone();
            }
        }
        if self.side_key.as_deref() == Some(&format!("playlist-{pending}")) {
            self.side_key = Some(format!("playlist-{id}"));
        }
        if self.nav == old {
            self.nav = new;
            self.refresh();
        }
    }

    /// Takes back a playlist Apple wouldn't make.
    fn drop_playlist(&mut self, pending: &str) {
        self.lib.playlists.retain(|p| p.id != pending);
        self.lib.playlist_tracks.remove(pending);
        let gone = Nav::Playlist(pending.to_owned());
        self.back.retain(|place| place.nav != gone);
        self.forward.retain(|place| place.nav != gone);
        if self.nav == gone {
            self.go_back();
        }
    }

    /// Adds `songs` to the end of playlist `id`, leaving out any it has already.
    pub fn add_to_playlist(&mut self, id: &str, songs: Vec<Song>) {
        let Some(tracks) = self.lib.playlist_tracks.get_mut(id) else {
            // Its tracks aren't cached yet, so what it holds isn't known: add them all.
            self.lib
                .playlist_tracks
                .insert(id.to_owned(), songs.clone());
            return self.send_to_playlist(id, songs, 0);
        };
        let before = tracks.len();
        let mut new: Vec<Song> = Vec::new();
        for song in songs {
            if !tracks.iter().chain(&new).any(|t| same(t, &song)) {
                new.push(song);
            }
        }
        if new.is_empty() {
            return;
        }
        tracks.extend(new.iter().cloned());
        if self.nav == Nav::Playlist(id.to_owned()) {
            self.refresh();
        }
        self.send_to_playlist(id, new, before);
    }

    /// Tells Apple about songs just added to playlist `id` after its first `before` tracks.
    fn send_to_playlist(&mut self, id: &str, songs: Vec<Song>, before: usize) {
        if !self.online {
            return;
        }
        let handle = self.handle.clone();
        let id = id.to_owned();
        let _ = rune::task::spawn("add to playlist", move || {
            let sent = catalog_client().add_to_playlist(&id, &songs);
            handle.update(move |s, _| match sent {
                Ok(()) => s.cache_playlist(&id),
                Err(err) => {
                    if let Some(tracks) = s.lib.playlist_tracks.get_mut(&id) {
                        tracks.truncate(before);
                    }
                    s.refresh();
                    alert("Couldn't Add to the Playlist", &err);
                }
            });
        });
    }

    /// Writes playlist `id`'s tracks as shown to the cache, off the UI thread.
    fn cache_playlist(&self, id: &str) {
        let Some(tracks) = self.lib.playlist_tracks.get(id).cloned() else {
            return;
        };
        let id = id.to_owned();
        let _ = rune::task::spawn("cache playlist", move || {
            if let Ok(mut store) = store::Store::open(&sync::cache_path()) {
                let _ = store.replace_playlist_tracks(&id, &tracks);
            }
        });
    }

    /// Favourites `song`, or takes it back. The Favourite Songs playlist shows it at once.
    pub fn set_favorite(&mut self, song: Song, on: bool) {
        let Some(list) = self.favorites_playlist().map(|p| p.id.clone()) else {
            return self.send_favorite(song, on, None);
        };
        let tracks = self.lib.playlist_tracks.entry(list.clone()).or_default();
        let before = tracks.clone();
        if on {
            if !tracks.iter().any(|t| same(t, &song)) {
                tracks.push(song.clone());
            }
        } else {
            tracks.retain(|t| !same(t, &song));
        }
        if self.nav == Nav::Playlist(list.clone()) {
            self.refresh();
        }
        self.send_favorite(song, on, Some((list, before)));
    }

    fn send_favorite(&mut self, song: Song, on: bool, undo: Option<(String, Vec<Song>)>) {
        if !self.online {
            return;
        }
        let handle = self.handle.clone();
        let _ = rune::task::spawn("favorite", move || {
            let sent = catalog_client().set_favorite(&song, on);
            handle.update(move |s, _| match (sent, undo) {
                (Ok(()), Some((list, _))) => s.cache_playlist(&list),
                (Ok(()), None) => {}
                (Err(err), undo) => {
                    if let Some((list, before)) = undo {
                        s.lib.playlist_tracks.insert(list, before);
                        s.refresh();
                    }
                    alert("Couldn't Change the Favorite", &err);
                }
            });
        });
    }

    /// What Add to Library would add for `target`: catalogue songs not in the library yet, or
    /// a catalogue album or playlist. None when there is nothing to add.
    pub fn library_add(&self, target: &Target) -> Option<LibraryAdd> {
        match target {
            Target::Remote(id) => {
                let item = self.remote_item(id)?;
                let kind = match item.kind {
                    crate::home::Kind::Album => "albums",
                    crate::home::Kind::Playlist => "playlists",
                };
                Some(LibraryAdd {
                    kind,
                    ids: vec![item.id.clone()],
                    name: item.name.clone(),
                })
            }
            Target::Album(_) | Target::Playlist(_) => None,
            _ => {
                let song = self.target_song(target)?;
                if self.in_library(song) {
                    return None;
                }
                let id = if song.catalog_id.is_empty() {
                    song.id.clone()
                } else {
                    song.catalog_id.clone()
                };
                Some(LibraryAdd {
                    kind: "songs",
                    ids: vec![id],
                    name: song.name.clone(),
                })
            }
        }
    }

    /// Adds catalogue items to the library, then brings their library copies into the cache
    /// and the views. The library takes a moment to list a new item, so this asks a few times.
    pub fn add_to_library(&mut self, add: LibraryAdd) {
        if !self.online || self.adding.contains(&add.ids) {
            return;
        }
        self.adding.push(add.ids.clone());
        let handle = self.handle.clone();
        let _ = rune::task::spawn("add to library", move || {
            let client = catalog_client();
            let result = client
                .add_to_library(add.kind, &add.ids)
                .and_then(|()| fetch_added(client, &add));
            let ids = add.ids.clone();
            match result {
                Ok(Some(lib)) => handle.update(move |s, _| {
                    s.adding.retain(|held| *held != ids);
                    s.set_library(lib);
                }),
                // Added, but not listed yet: the next sync brings it.
                Ok(None) => handle.update(move |s, _| s.adding.retain(|held| *held != ids)),
                Err(err) => handle.update(move |s, _| {
                    s.adding.retain(|held| *held != ids);
                    alert(&format!("Couldn't Add “{}” to the Library", add.name), &err);
                }),
            }
        });
    }
}

/// Catalogue items to add to the library, all of one kind.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryAdd {
    /// "songs", "albums" or "playlists".
    pub kind: &'static str,
    pub ids: Vec<String>,
    /// What the alert calls it if adding fails.
    pub name: String,
}

/// Fetches the library copies of what was just added, writes them to the cache and reads the
/// library back. None if the library doesn't list them after a few tries.
fn fetch_added(
    client: &api::Client,
    add: &LibraryAdd,
) -> Result<Option<crate::library::Library>, api::Error> {
    let mut store =
        store::Store::open(&sync::cache_path()).map_err(|e| api::Error::Decode(e.to_string()))?;
    let cache = |e: rusqlite::Error| api::Error::Decode(e.to_string());
    for wait in [300, 700, 1500, 3000] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        let found = match add.kind {
            "songs" => {
                let mut songs = Vec::new();
                for id in &add.ids {
                    songs.extend(client.library_song_of(id)?);
                }
                if songs.len() < add.ids.len() {
                    continue;
                }
                let albums: Vec<String> = songs
                    .iter()
                    .map(|s| s.album_id.clone())
                    .filter(|id| !id.is_empty())
                    .collect();
                let albums: Vec<Album> = client.library_albums_by_id(&albums)?;
                store.add_to_library(&songs, &albums).map_err(cache)?;
                true
            }
            "albums" => {
                let mut found = true;
                for id in &add.ids {
                    match client.library_album_of(id)? {
                        Some((album, songs)) if !songs.is_empty() => {
                            store.add_to_library(&songs, &[album]).map_err(cache)?
                        }
                        _ => found = false,
                    }
                }
                found
            }
            _ => {
                let mut found = true;
                for id in &add.ids {
                    match client.library_playlist_of(id)? {
                        Some((list, tracks)) => {
                            let names = store.playlist_names().map_err(cache)?;
                            let at = playlist_slot(names.iter().map(String::as_str), &list.name);
                            store.put_playlist(at, &list, &tracks).map_err(cache)?;
                        }
                        None => found = false,
                    }
                }
                found
            }
        };
        if found {
            return sync::load_library(&store).map(Some).map_err(cache);
        }
    }
    Ok(None)
}
