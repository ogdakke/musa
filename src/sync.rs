//! Fills the cache from Apple Music. Blocking: runs on a task thread.

use std::path::PathBuf;

use std::collections::HashMap;

use crate::api::{Client, Error};
use crate::library::Library;
use crate::store::{Snapshot, Store};

/// Where the library cache lives.
pub fn cache_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let dir = home.join("Library/Application Support/Musa");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("library.db")
}

/// Fetches the whole library, the four collections side by side.
pub fn fetch_library(client: &Client) -> Result<Snapshot, Error> {
    std::thread::scope(|scope| {
        let songs = scope.spawn(|| client.library_songs());
        let albums = scope.spawn(|| client.library_albums());
        let playlists = scope.spawn(|| client.library_playlists());
        let artists = scope.spawn(|| client.library_artists());
        Ok(Snapshot {
            songs: songs.join().expect("songs fetch panicked")?,
            albums: albums.join().expect("albums fetch panicked")?,
            playlists: playlists.join().expect("playlists fetch panicked")?,
            artists: artists.join().expect("artists fetch panicked")?,
            // Apple lists them newest addition first.
            in_added_order: true,
            seen: Vec::new(),
        })
    })
}

#[derive(Debug)]
pub enum SyncError {
    Api(Error),
    Cache(rusqlite::Error),
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Api(e) => e.fmt(f),
            Self::Cache(e) => write!(f, "library cache: {e}"),
        }
    }
}

impl From<Error> for SyncError {
    fn from(e: Error) -> Self {
        Self::Api(e)
    }
}

impl From<rusqlite::Error> for SyncError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Cache(e)
    }
}

/// Refreshes the cached library and returns it.
pub fn sync_library(client: &Client, store: &mut Store) -> Result<Snapshot, SyncError> {
    let library = fetch_library(client)?;
    store.replace_library(&library)?;
    Ok(library)
}

/// Fetches tracks for every playlist whose cached tracks are missing or out of date, so opening
/// a playlist never waits on the network. Calls `done` with each playlist ID as it lands.
pub fn sync_playlist_tracks(
    client: &Client,
    store: &mut Store,
    mut done: impl FnMut(&str),
) -> Result<(), SyncError> {
    // Six playlists at a time. The fetches run side by side and the cache is written here.
    const WORKERS: usize = 6;
    let stale = store.stale_playlists()?;
    for batch in stale.chunks(WORKERS) {
        let fetched: Vec<_> = std::thread::scope(|scope| {
            let jobs: Vec<_> = batch
                .iter()
                .map(|id| scope.spawn(move || client.playlist_tracks(id)))
                .collect();
            jobs.into_iter().map(|job| job.join()).collect()
        });
        for (id, tracks) in batch.iter().zip(fetched) {
            // A playlist that fails stays stale and is asked for again next sync. It doesn't
            // stop the others, or what the sync does after them.
            let Ok(Ok(tracks)) = tracks else { continue };
            store.replace_playlist_tracks(id, &tracks)?;
            done(id);
        }
    }
    Ok(())
}

/// Reads the whole cached library, playlist tracks included, ready to draw.
pub fn load_library(store: &Store) -> Result<Library, rusqlite::Error> {
    let snapshot = store.snapshot()?;
    let mut tracks = HashMap::with_capacity(snapshot.playlists.len());
    for playlist in &snapshot.playlists {
        tracks.insert(playlist.id.clone(), store.playlist_tracks(&playlist.id)?);
    }
    Ok(Library::new(snapshot, tracks))
}
