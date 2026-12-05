//! The library in memory: what every view draws from. Built once per load, off the UI thread,
//! with the lookups the views need already made.

use std::collections::HashMap;

use crate::model::{Album, Artist, Playlist, Song};
use crate::store::Snapshot;

#[derive(Default)]
pub struct Library {
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    pub playlists: Vec<Playlist>,
    pub artists: Vec<Artist>,
    /// Tracks of each playlist, by playlist ID.
    pub playlist_tracks: HashMap<String, Vec<Song>>,
    /// One lowercased "name artist album" string per song, for search.
    haystacks: Vec<String>,
    /// Song indices of each album, in disc and track order.
    album_songs: HashMap<String, Vec<u32>>,
    /// Album indices, newest addition first.
    pub recent_albums: Vec<u32>,
}

impl Library {
    pub fn new(snapshot: Snapshot, playlist_tracks: HashMap<String, Vec<Song>>) -> Self {
        let Snapshot {
            songs,
            albums,
            playlists,
            artists,
        } = snapshot;
        let haystacks = songs
            .iter()
            .map(|s| format!("{}\n{}\n{}", s.name, s.artist, s.album).to_lowercase())
            .collect();
        let mut album_songs: HashMap<String, Vec<u32>> = HashMap::new();
        for (i, song) in songs.iter().enumerate() {
            if !song.album_id.is_empty() {
                album_songs
                    .entry(song.album_id.clone())
                    .or_default()
                    .push(i as u32);
            }
        }
        for indices in album_songs.values_mut() {
            indices.sort_by_key(|&i| (songs[i as usize].disc_no, songs[i as usize].track_no));
        }
        let mut recent_albums: Vec<u32> = (0..albums.len() as u32).collect();
        recent_albums.sort_by(|&a, &b| {
            albums[b as usize]
                .date_added
                .cmp(&albums[a as usize].date_added)
        });
        Self {
            songs,
            albums,
            playlists,
            artists,
            playlist_tracks,
            haystacks,
            album_songs,
            recent_albums,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.songs.is_empty() && self.albums.is_empty() && self.playlists.is_empty()
    }

    /// Indices of songs whose name, artist or album contain every word of `query`.
    pub fn search(&self, query: &str) -> Vec<u32> {
        let query = query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        (0..self.songs.len() as u32)
            .filter(|&i| words.iter().all(|w| self.haystacks[i as usize].contains(w)))
            .collect()
    }

    pub fn album_songs(&self, album_id: &str) -> &[u32] {
        self.album_songs.get(album_id).map_or(&[], Vec::as_slice)
    }

    pub fn album(&self, album_id: &str) -> Option<&Album> {
        self.albums.iter().find(|a| a.id == album_id)
    }

    pub fn playlist(&self, playlist_id: &str) -> Option<&Playlist> {
        self.playlists.iter().find(|p| p.id == playlist_id)
    }

    /// Album indices by one artist, in library order.
    pub fn albums_by(&self, artist: &str) -> Vec<u32> {
        (0..self.albums.len() as u32)
            .filter(|&i| self.albums[i as usize].artist == artist)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(name: &str, artist: &str, album_id: &str, track_no: u32) -> Song {
        Song {
            name: name.into(),
            artist: artist.into(),
            album_id: album_id.into(),
            track_no,
            ..Song::default()
        }
    }

    #[test]
    fn search_needs_every_word_and_ignores_case() {
        let songs = vec![
            song("Blue Monday", "New Order", "", 0),
            song("Blue", "Joni Mitchell", "", 0),
        ];
        let lib = Library::new(
            Snapshot {
                songs,
                ..Snapshot::default()
            },
            HashMap::new(),
        );
        assert_eq!(lib.search("blue"), [0, 1]);
        assert_eq!(lib.search("BLUE order"), [0]);
        assert_eq!(lib.search("green"), [] as [u32; 0]);
        assert_eq!(lib.search(""), [0, 1]);
    }

    #[test]
    fn album_songs_come_in_track_order() {
        let songs = vec![
            song("b", "", "l.1", 2),
            song("x", "", "l.2", 1),
            song("a", "", "l.1", 1),
        ];
        let lib = Library::new(
            Snapshot {
                songs,
                ..Snapshot::default()
            },
            HashMap::new(),
        );
        assert_eq!(lib.album_songs("l.1"), [2, 0]);
        assert_eq!(lib.album_songs("nope"), [] as [u32; 0]);
    }
}
