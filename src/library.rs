//! The library in memory: what every view draws from. Built once per load, off the UI thread,
//! with the lookups the views need already made.

use std::collections::HashMap;

use crate::model::{Album, Artist, Playlist, Song};
use crate::prefs::{AlbumSort, Sort, SortKey};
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
    /// Each album's name and artist, lowercased, for filtering and search.
    album_haystacks: Vec<String>,
    /// Song indices of each album, in disc and track order.
    album_songs: HashMap<String, Vec<u32>>,
    /// Album indices, newest addition first.
    pub recent_albums: Vec<u32>,
    /// Each song's place when the library is sorted by title, artist and album. Sorting any
    /// list of songs is then a sort of small integers.
    ranks: [Vec<u32>; 4],
    /// The day each song was added, as `YYYY-MM-DD`, or empty. See [`added_days`].
    added: Vec<String>,
    /// "track-0", "track-1" and so on, one for every row a track list can have. A list of
    /// 50,000 rows asks for every key when it changes, so the keys are made once.
    pub row_keys: Vec<String>,
    /// A cover to stand for each artist, in step with `artists`: one of their albums'. Apple
    /// gives library artists no picture of their own.
    pub artist_art: Vec<String>,
}

/// What sorting and filtering compare: case folded, with a leading "The " dropped the way
/// Music does.
fn sort_text(text: &str) -> String {
    let folded = text.to_lowercase();
    folded
        .strip_prefix("the ")
        .map(str::to_owned)
        .unwrap_or(folded)
}

fn ranks(songs: &[Song], key: impl Fn(&Song) -> String) -> Vec<u32> {
    let mut order: Vec<u32> = (0..songs.len() as u32).collect();
    order.sort_by_cached_key(|&i| key(&songs[i as usize]));
    let mut rank = vec![0; songs.len()];
    for (place, &i) in order.iter().enumerate() {
        rank[i as usize] = place as u32;
    }
    rank
}

/// `YYYY-MM-DD` of an ISO date-time.
fn day_of(iso: &str) -> &str {
    iso.get(..10).unwrap_or(iso)
}

/// The day each song was added, for songs in the order they were added, newest first.
///
/// Apple gives that order but no dates. A song Musa saw arrive has the time it was first seen;
/// any other has only its album's date, which is usually right and sometimes not: Apple moves
/// some albums' dates when a song is added to them and leaves others. So the order is the
/// truth and the dates are hints. The most songs whose hints agree with the order, never going
/// back in time down the list, keep them. Every other song takes the date of the nearest of
/// those added before it, the earliest it can have been added.
pub fn added_days<'a>(
    songs: &'a [Song],
    seen: &'a [String],
    album_added: impl Fn(&'a Song) -> &'a str,
) -> Vec<String> {
    let hint = |i: usize| match seen.get(i).map(String::as_str) {
        Some(at) if !at.is_empty() => at,
        _ => album_added(&songs[i]),
    };
    // Oldest first, the songs with a hint: the longest run whose hints never decrease.
    let known: Vec<usize> = (0..songs.len())
        .rev()
        .filter(|&i| !hint(i).is_empty())
        .collect();
    let mut tails: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = vec![None; known.len()];
    for (k, &i) in known.iter().enumerate() {
        let at = tails.partition_point(|&t| hint(known[t]) <= hint(i));
        before[k] = at.checked_sub(1).map(|p| tails[p]);
        if at == tails.len() {
            tails.push(k);
        } else {
            tails[at] = k;
        }
    }
    let mut trusted = vec![false; songs.len()];
    let mut k = tails.last().copied();
    while let Some(at) = k {
        trusted[known[at]] = true;
        k = before[at];
    }
    // From the oldest up, each song takes its own date if trusted, else the last trusted one.
    // Songs older than every trusted date take the oldest of them.
    let mut days = vec![String::new(); songs.len()];
    let mut floor = known
        .iter()
        .find(|&&i| trusted[i])
        .map_or("", |&i| day_of(hint(i)));
    for i in (0..songs.len()).rev() {
        if trusted[i] {
            floor = day_of(hint(i));
        }
        days[i] = floor.to_owned();
    }
    days
}

/// The words of a filter or search, lowercased.
pub fn words(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// Whether a song outside the library's own list (a playlist track) matches every word.
pub fn song_matches(song: &Song, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let haystack = format!("{}\n{}\n{}", song.name, song.artist, song.album).to_lowercase();
    words.iter().all(|w| haystack.contains(w.as_str()))
}

/// Sorts indices into a playlist's `songs` in place.
pub fn sort_tracks(order: &mut [u32], songs: &[Song], sort: Sort) {
    let song = |i: u32| &songs[i as usize];
    match sort.key {
        SortKey::Title => order.sort_by_cached_key(|&i| sort_text(&song(i).name)),
        SortKey::Artist => order.sort_by_cached_key(|&i| sort_text(&song(i).artist)),
        SortKey::Album => order.sort_by_cached_key(|&i| sort_text(&song(i).album)),
        // Apple gives no date for a playlist track. A playlist grows at its end, so its order
        // is the order songs were added, and the newest is the last.
        SortKey::Added => order.sort_unstable_by_key(|&i| std::cmp::Reverse(i)),
        SortKey::Time => order.sort_by_key(|&i| song(i).duration_ms),
    }
    if sort.descending {
        order.reverse();
    }
}

impl Library {
    pub fn new(snapshot: Snapshot, playlist_tracks: HashMap<String, Vec<Song>>) -> Self {
        let Snapshot {
            songs,
            albums,
            playlists,
            artists,
            seen,
            in_added_order,
        } = snapshot;
        let album_haystacks = albums
            .iter()
            .map(|album| format!("{}\n{}", album.name, album.artist).to_lowercase())
            .collect();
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
        let album_at: HashMap<&str, u32> = albums
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.as_str(), i as u32))
            .collect();
        let album_added = |s: &Song| {
            album_at
                .get(s.album_id.as_str())
                .map_or("", |&a| albums[a as usize].date_added.as_str())
        };
        let (added, by_added) = if in_added_order {
            // Apple's order is the order songs were added: newest first.
            let days = added_days(&songs, &seen, album_added);
            (days, (0..songs.len() as u32).collect())
        } else {
            // A cache from before Musa kept that order: by album, newest album first, then the
            // album's songs in track order. Dates are ISO text, so flipping every byte sorts
            // them newest first.
            let by_album = |s: &Song| {
                let newest_first: String =
                    album_added(s).bytes().map(|b| (255 - b) as char).collect();
                format!(
                    "{newest_first:\u{ff}<24}\n{}\n{:02}{:04}",
                    s.album_id, s.disc_no, s.track_no
                )
            };
            let days = songs
                .iter()
                .map(|s| day_of(album_added(s)).to_owned())
                .collect();
            (days, ranks(&songs, by_album))
        };
        let rows = playlist_tracks
            .values()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(songs.len());
        let row_keys = (0..rows).map(|i| format!("track-{i}")).collect();
        let mut cover_of: HashMap<&str, &str> = HashMap::new();
        for album in albums.iter().filter(|album| !album.artwork.is_empty()) {
            cover_of
                .entry(album.artist.as_str())
                .or_insert(album.artwork.as_str());
        }
        let artist_art: Vec<String> = artists
            .iter()
            .map(|artist| {
                cover_of
                    .get(artist.name.as_str())
                    .map(|url| (*url).to_owned())
                    .unwrap_or_default()
            })
            .collect();
        let ranks = [
            ranks(&songs, |s| sort_text(&s.name)),
            ranks(&songs, |s| {
                format!(
                    "{}\n{}\n{:02}{:04}",
                    sort_text(&s.artist),
                    sort_text(&s.album),
                    s.disc_no,
                    s.track_no
                )
            }),
            ranks(&songs, |s| {
                format!("{}\n{:02}{:04}", sort_text(&s.album), s.disc_no, s.track_no)
            }),
            by_added,
        ];
        Self {
            songs,
            albums,
            playlists,
            artists,
            playlist_tracks,
            haystacks,
            album_haystacks,
            album_songs,
            recent_albums,
            ranks,
            added,
            row_keys,
            artist_art,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.songs.is_empty() && self.albums.is_empty() && self.playlists.is_empty()
    }

    /// Indices of songs whose name, artist or album contain every word of `query`.
    pub fn search(&self, query: &str) -> Vec<u32> {
        let mut all: Vec<u32> = (0..self.songs.len() as u32).collect();
        self.filter(&mut all, &words(query));
        all
    }

    /// Keeps the library songs in `indices` that match every word.
    pub fn filter(&self, indices: &mut Vec<u32>, words: &[String]) {
        if !words.is_empty() {
            indices.retain(|&i| {
                words
                    .iter()
                    .all(|w| self.haystacks[i as usize].contains(w.as_str()))
            });
        }
    }

    /// Sorts indices of library songs in place. `indices` must not repeat a song.
    pub fn sort(&self, indices: &mut [u32], sort: Sort) {
        match sort.key {
            SortKey::Title => self.by_rank(indices, &self.ranks[0]),
            SortKey::Artist => self.by_rank(indices, &self.ranks[1]),
            SortKey::Album => self.by_rank(indices, &self.ranks[2]),
            SortKey::Added => self.by_rank(indices, &self.ranks[3]),
            // Ties in length fall back to title order.
            SortKey::Time => indices.sort_unstable_by_key(|&i| {
                (u64::from(self.songs[i as usize].duration_ms) << 32)
                    | u64::from(self.ranks[0][i as usize])
            }),
        }
        if sort.descending {
            indices.reverse();
        }
    }

    /// Orders `indices` by each song's place in `rank`. A big list drops every song into its
    /// place and reads them back, which is linear. A small one sorts.
    fn by_rank(&self, indices: &mut [u32], rank: &[u32]) {
        if indices.len() * 8 < rank.len() {
            indices.sort_unstable_by_key(|&i| rank[i as usize]);
            return;
        }
        const EMPTY: u32 = u32::MAX;
        let mut places = vec![EMPTY; rank.len()];
        for &i in indices.iter() {
            places[rank[i as usize] as usize] = i;
        }
        for (slot, song) in indices
            .iter_mut()
            .zip(places.into_iter().filter(|&i| i != EMPTY))
        {
            *slot = song;
        }
    }

    /// Keeps the albums in `indices` whose name or artist match every word, then sorts them.
    pub fn arrange_albums(
        &self,
        indices: &mut Vec<u32>,
        words: &[String],
        sort: Option<AlbumSort>,
    ) {
        let album = |i: u32| &self.albums[i as usize];
        if !words.is_empty() {
            indices.retain(|&i| {
                let haystack = &self.album_haystacks[i as usize];
                words.iter().all(|w| haystack.contains(w.as_str()))
            });
        }
        match sort {
            None => {}
            Some(AlbumSort::Title) => indices.sort_by_cached_key(|&i| sort_text(&album(i).name)),
            Some(AlbumSort::Artist) => {
                indices.sort_by_cached_key(|&i| {
                    (sort_text(&album(i).artist), album(i).release_date.clone())
                });
            }
            Some(AlbumSort::Year) => {
                indices.sort_by(|&a, &b| album(b).release_date.cmp(&album(a).release_date));
            }
            Some(AlbumSort::Added) => {
                indices.sort_by(|&a, &b| album(b).date_added.cmp(&album(a).date_added))
            }
        }
    }

    /// Indices of artists whose name matches every word.
    pub fn filter_artists(&self, words: &[String]) -> Vec<u32> {
        (0..self.artists.len() as u32)
            .filter(|&i| {
                let name = self.artists[i as usize].name.to_lowercase();
                words.iter().all(|w| name.contains(w.as_str()))
            })
            .collect()
    }

    /// Playlists whose name has every word, in sidebar order.
    pub fn filter_playlists(&self, words: &[String]) -> Vec<u32> {
        (0..self.playlists.len() as u32)
            .filter(|&i| {
                let name = self.playlists[i as usize].name.to_lowercase();
                words.iter().all(|w| name.contains(w.as_str()))
            })
            .collect()
    }

    /// The day song `i` of the library was added, as `YYYY-MM-DD`, or empty.
    pub fn song_added(&self, i: u32) -> &str {
        self.added.get(i as usize).map_or("", String::as_str)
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

    /// Songs newest first, each on its own album dated `date`, with album `"same"` shared.
    fn dated(albums: &[(&str, &str)]) -> (Vec<Song>, HashMap<String, String>) {
        let songs = albums
            .iter()
            .enumerate()
            .map(|(i, (album, _))| song(&format!("s{i}"), "x", album, 1))
            .collect();
        let dates = albums
            .iter()
            .map(|(album, date)| ((*album).to_owned(), (*date).to_owned()))
            .collect();
        (songs, dates)
    }

    #[test]
    fn a_song_added_to_an_old_album_is_dated_by_when_it_came_not_by_its_album() {
        // Newest first, as Apple orders them. "late" joined album A long after "early" did.
        let (songs, dates) = dated(&[
            ("A", "2025-01-01"),
            ("B", "2026-03-01"),
            ("A", "2025-01-01"),
        ]);
        let album = |s: &Song| dates[&s.album_id].as_str();
        // Musa saw "late" arrive; the others were there before it kept track.
        let seen = vec![
            "2026-12-05T18:00:00Z".to_owned(),
            String::new(),
            String::new(),
        ];
        assert_eq!(
            added_days(&songs, &seen, album),
            ["2026-12-05", "2026-03-01", "2025-01-01"]
        );
    }

    #[test]
    fn an_album_date_out_of_step_with_the_order_is_not_believed() {
        // Apple kept AM's old date when a song of it was added in August.
        let (songs, dates) = dated(&[
            ("X", "2026-08-20"),
            ("AM", "2025-08-31"),
            ("Y", "2026-08-03"),
            ("Z", "2026-07-28"),
        ]);
        let album = |s: &Song| dates[&s.album_id].as_str();
        assert_eq!(
            added_days(&songs, &[], album),
            ["2026-08-20", "2026-08-03", "2026-08-03", "2026-07-28"],
            "no earlier than the song added before it"
        );
        // Apple moved an album's date to today when another song of it was added, so its
        // October song looks new.
        let (songs, dates) = dated(&[
            ("GGGB", "2026-12-05"),
            ("V", "2026-11-28"),
            ("W", "2026-11-11"),
            ("GGGB", "2026-12-05"),
            ("Q", "2026-10-29"),
        ]);
        let album = |s: &Song| dates[&s.album_id].as_str();
        assert_eq!(
            added_days(&songs, &[], album),
            [
                "2026-12-05",
                "2026-11-28",
                "2026-11-11",
                "2026-10-29",
                "2026-10-29"
            ]
        );
    }

    #[test]
    fn date_added_keeps_apples_order_instead_of_grouping_albums() {
        let songs = vec![
            song("late", "x", "A", 2),
            song("other", "x", "B", 1),
            song("early", "x", "A", 1),
        ];
        let lib = Library::new(
            Snapshot {
                songs,
                in_added_order: true,
                ..Snapshot::default()
            },
            HashMap::new(),
        );
        let mut order = vec![2, 0, 1];
        lib.sort(
            &mut order,
            Sort {
                key: SortKey::Added,
                descending: false,
            },
        );
        assert_eq!(order, [0, 1, 2], "album A's two songs stay apart");
    }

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
    fn sorting_ignores_case_and_a_leading_the_and_reverses() {
        let songs = vec![
            song("beta", "The Zeds", "", 0),
            song("Alpha", "abba", "", 0),
            song("The Crown", "Mid", "", 0),
        ];
        let lib = Library::new(
            Snapshot {
                songs,
                ..Snapshot::default()
            },
            HashMap::new(),
        );
        let sorted = |key, descending| {
            let mut all = vec![0, 1, 2];
            lib.sort(&mut all, Sort { key, descending });
            all
        };
        assert_eq!(
            sorted(SortKey::Title, false),
            [1, 0, 2],
            "Alpha, beta, (The) Crown"
        );
        assert_eq!(
            sorted(SortKey::Artist, false),
            [1, 2, 0],
            "abba, Mid, (The) Zeds"
        );
        assert_eq!(sorted(SortKey::Artist, true), [0, 2, 1]);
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
