//! The on-disk library cache. SQLite, one file. Blocking: keep it off the UI thread.

use std::path::Path;

use rusqlite::{Connection, params};

use crate::model::{Album, Artist, Playlist, Song};

/// Bump when the tables change. An older cache is dropped and refilled by the next sync.
const VERSION: i32 = 1;

const SCHEMA: &str = "
CREATE TABLE songs (
    pos INTEGER PRIMARY KEY, id TEXT NOT NULL, name TEXT NOT NULL, artist TEXT NOT NULL,
    album TEXT NOT NULL, album_id TEXT NOT NULL, duration_ms INTEGER NOT NULL,
    track_no INTEGER NOT NULL, disc_no INTEGER NOT NULL, genre TEXT NOT NULL,
    release_date TEXT NOT NULL, artwork TEXT NOT NULL, catalog_id TEXT NOT NULL,
    explicit INTEGER NOT NULL);
CREATE TABLE playlist_tracks (
    playlist_id TEXT NOT NULL, pos INTEGER NOT NULL, id TEXT NOT NULL, name TEXT NOT NULL,
    artist TEXT NOT NULL, album TEXT NOT NULL, album_id TEXT NOT NULL,
    duration_ms INTEGER NOT NULL, track_no INTEGER NOT NULL, disc_no INTEGER NOT NULL,
    genre TEXT NOT NULL, release_date TEXT NOT NULL, artwork TEXT NOT NULL,
    catalog_id TEXT NOT NULL, explicit INTEGER NOT NULL,
    PRIMARY KEY (playlist_id, pos)) WITHOUT ROWID;
CREATE TABLE albums (
    pos INTEGER PRIMARY KEY, id TEXT NOT NULL, name TEXT NOT NULL, artist TEXT NOT NULL,
    artwork TEXT NOT NULL, date_added TEXT NOT NULL, release_date TEXT NOT NULL,
    track_count INTEGER NOT NULL, genre TEXT NOT NULL);
CREATE TABLE playlists (
    pos INTEGER PRIMARY KEY, id TEXT NOT NULL, name TEXT NOT NULL, artwork TEXT NOT NULL,
    description TEXT NOT NULL, can_edit INTEGER NOT NULL, date_added TEXT NOT NULL,
    last_modified TEXT NOT NULL,
    -- last_modified of the playlist when its tracks were cached; NULL until they are.
    tracks_as_of TEXT);
CREATE TABLE artists (pos INTEGER PRIMARY KEY, id TEXT NOT NULL, name TEXT NOT NULL);
";

const SONG_COLUMNS: &str = "id, name, artist, album, album_id, duration_ms, track_no, disc_no, genre, release_date, artwork, catalog_id, explicit";

pub struct Store {
    db: Connection,
}

/// Everything the library views draw from, read in one go at launch.
#[derive(Default)]
pub struct Snapshot {
    /// Newest addition first when `in_added_order`, as Apple sorts them.
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    pub playlists: Vec<Playlist>,
    pub artists: Vec<Artist>,
    /// When each song was first seen in the library, in step with `songs`: an ISO date-time,
    /// or empty for songs that were there when Musa started keeping track. Apple gives no
    /// date for a song, only the order songs were added in.
    pub seen: Vec<String>,
    /// Whether `songs` is in the order they were added. A cache from before it was isn't
    /// until its next sync.
    pub in_added_order: bool,
}

/// Now, as Apple writes dates: `2026-12-05T18:10:32Z`.
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now')";

fn song_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Song> {
    Ok(Song {
        id: row.get(0)?,
        name: row.get(1)?,
        artist: row.get(2)?,
        album: row.get(3)?,
        album_id: row.get(4)?,
        duration_ms: row.get(5)?,
        track_no: row.get(6)?,
        disc_no: row.get(7)?,
        genre: row.get(8)?,
        release_date: row.get(9)?,
        artwork: row.get(10)?,
        catalog_id: row.get(11)?,
        explicit: row.get(12)?,
    })
}

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::init(Connection::open(path)?)
    }

    #[cfg(test)]
    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> rusqlite::Result<Self> {
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        let version: i32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version != VERSION {
            let tables: Vec<String> = db
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            for table in tables {
                db.execute_batch(&format!("DROP TABLE \"{table}\";"))?;
            }
            db.execute_batch(SCHEMA)?;
            db.pragma_update(None, "user_version", VERSION)?;
        }
        // Kept across library refreshes, so they are made here and never dropped with them.
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS song_seen (id TEXT PRIMARY KEY, at TEXT NOT NULL) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;",
        )?;
        Ok(Self { db })
    }

    pub fn snapshot(&self) -> rusqlite::Result<Snapshot> {
        let columns: Vec<String> = SONG_COLUMNS.split(", ").map(|c| format!("s.{c}")).collect();
        let rows: Vec<(Song, String)> = self
            .db
            .prepare(&format!(
                "SELECT {}, IFNULL(seen.at, '') FROM songs s LEFT JOIN song_seen seen ON seen.id = s.id ORDER BY s.pos",
                columns.join(", ")
            ))?
            .query_map([], |row| Ok((song_from_row(row)?, row.get(13)?)))?
            .collect::<Result<_, _>>()?;
        let (songs, seen) = rows.into_iter().unzip();
        let in_added_order = self
            .db
            .prepare("SELECT 1 FROM meta WHERE key = 'songs in added order'")?
            .exists([])?;
        let albums = self
            .db
            .prepare(
                "SELECT id, name, artist, artwork, date_added, release_date, track_count, genre FROM albums ORDER BY pos",
            )?
            .query_map([], |r| {
                Ok(Album {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    artist: r.get(2)?,
                    artwork: r.get(3)?,
                    date_added: r.get(4)?,
                    release_date: r.get(5)?,
                    track_count: r.get(6)?,
                    genre: r.get(7)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        let playlists = self
            .db
            .prepare(
                "SELECT id, name, artwork, description, can_edit, date_added, last_modified FROM playlists ORDER BY pos",
            )?
            .query_map([], |r| {
                Ok(Playlist {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    artwork: r.get(2)?,
                    description: r.get(3)?,
                    can_edit: r.get(4)?,
                    date_added: r.get(5)?,
                    last_modified: r.get(6)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        let artists = self
            .db
            .prepare("SELECT id, name FROM artists ORDER BY pos")?
            .query_map([], |r| {
                Ok(Artist {
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(Snapshot {
            seen,
            in_added_order,
            songs,
            albums,
            playlists,
            artists,
        })
    }

    /// Replaces the whole library. Library IDs change when an item is removed and re-added, so
    /// there is nothing stable to patch against. Playlists that still exist keep their cached
    /// tracks.
    pub fn replace_library(&mut self, new: &Snapshot) -> rusqlite::Result<()> {
        let tx = self.db.transaction()?;
        tx.execute_batch(
            "CREATE TEMP TABLE kept AS SELECT id, tracks_as_of FROM playlists;
             DELETE FROM songs; DELETE FROM albums; DELETE FROM playlists; DELETE FROM artists;",
        )?;
        {
            let mut insert = tx.prepare(&format!(
                "INSERT INTO songs (pos, {SONG_COLUMNS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)"
            ))?;
            for (pos, s) in new.songs.iter().enumerate() {
                insert.execute(params![
                    pos as i64,
                    s.id,
                    s.name,
                    s.artist,
                    s.album,
                    s.album_id,
                    s.duration_ms,
                    s.track_no,
                    s.disc_no,
                    s.genre,
                    s.release_date,
                    s.artwork,
                    s.catalog_id,
                    s.explicit
                ])?;
            }
            let mut insert =
                tx.prepare("INSERT INTO albums VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)")?;
            for (pos, a) in new.albums.iter().enumerate() {
                insert.execute(params![
                    pos as i64,
                    a.id,
                    a.name,
                    a.artist,
                    a.artwork,
                    a.date_added,
                    a.release_date,
                    a.track_count,
                    a.genre
                ])?;
            }
            let mut insert = tx.prepare(
                "INSERT INTO playlists VALUES (?1,?2,?3,?4,?5,?6,?7,?8, (SELECT tracks_as_of FROM kept WHERE id = ?2))",
            )?;
            for (pos, p) in new.playlists.iter().enumerate() {
                insert.execute(params![
                    pos as i64,
                    p.id,
                    p.name,
                    p.artwork,
                    p.description,
                    p.can_edit,
                    p.date_added,
                    p.last_modified
                ])?;
            }
            let mut insert = tx.prepare("INSERT INTO artists VALUES (?1,?2,?3)")?;
            for (pos, a) in new.artists.iter().enumerate() {
                insert.execute(params![pos as i64, a.id, a.name])?;
            }
        }
        tx.execute_batch(
            "DELETE FROM playlist_tracks WHERE playlist_id NOT IN (SELECT id FROM playlists);
             DROP TABLE kept;",
        )?;
        // A song not seen before was added since the last sync. On the first sync that keeps
        // track, every song was there already and its date isn't known.
        let tracking = tx
            .prepare("SELECT 1 FROM meta WHERE key = 'seen since'")?
            .exists([])?;
        let at = if tracking { NOW } else { "''" };
        tx.execute_batch(&format!(
            "INSERT OR IGNORE INTO song_seen SELECT id, {at} FROM songs;
             DELETE FROM song_seen WHERE id NOT IN (SELECT id FROM songs);
             INSERT OR IGNORE INTO meta VALUES ('seen since', {NOW});"
        ))?;
        if new.in_added_order {
            tx.execute(
                "INSERT OR IGNORE INTO meta VALUES ('songs in added order', '')",
                [],
            )?;
        } else {
            tx.execute("DELETE FROM meta WHERE key = 'songs in added order'", [])?;
        }
        tx.commit()
    }

    /// IDs of playlists whose cached tracks are missing or older than the playlist.
    pub fn stale_playlists(&self) -> rusqlite::Result<Vec<String>> {
        self.db
            .prepare(
                "SELECT id FROM playlists WHERE tracks_as_of IS NOT last_modified ORDER BY pos",
            )?
            .query_map([], |r| r.get(0))?
            .collect()
    }

    pub fn playlist_tracks(&self, playlist_id: &str) -> rusqlite::Result<Vec<Song>> {
        self.db
            .prepare(&format!(
                "SELECT {SONG_COLUMNS} FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY pos"
            ))?
            .query_map([playlist_id], song_from_row)?
            .collect()
    }

    pub fn replace_playlist_tracks(
        &mut self,
        playlist_id: &str,
        tracks: &[Song],
    ) -> rusqlite::Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "DELETE FROM playlist_tracks WHERE playlist_id = ?1",
            [playlist_id],
        )?;
        {
            let mut insert = tx.prepare(&format!(
                "INSERT INTO playlist_tracks (playlist_id, pos, {SONG_COLUMNS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)"
            ))?;
            for (pos, s) in tracks.iter().enumerate() {
                insert.execute(params![
                    playlist_id,
                    pos as i64,
                    s.id,
                    s.name,
                    s.artist,
                    s.album,
                    s.album_id,
                    s.duration_ms,
                    s.track_no,
                    s.disc_no,
                    s.genre,
                    s.release_date,
                    s.artwork,
                    s.catalog_id,
                    s.explicit
                ])?;
            }
        }
        tx.execute(
            "UPDATE playlists SET tracks_as_of = last_modified WHERE id = ?1",
            [playlist_id],
        )?;
        tx.commit()
    }
}

impl Store {
    /// Every playlist's name, in sidebar order.
    pub fn playlist_names(&self) -> rusqlite::Result<Vec<String>> {
        self.db
            .prepare("SELECT name FROM playlists ORDER BY pos")?
            .query_map([], |r| r.get(0))?
            .collect()
    }

    /// Puts a playlist the user just made into the cache at `at`, its place in the sidebar,
    /// with its tracks. The playlists after it move down one.
    pub fn put_playlist(
        &mut self,
        at: usize,
        p: &Playlist,
        tracks: &[Song],
    ) -> rusqlite::Result<()> {
        {
            let tx = self.db.transaction()?;
            // Two steps, so no two rows hold the same place on the way.
            // One already cached stays as it is.
            let known = tx
                .prepare("SELECT 1 FROM playlists WHERE id = ?1")?
                .exists([&p.id])?;
            if known {
                return Ok(());
            }
            tx.execute(
                "UPDATE playlists SET pos = -pos - 1 WHERE pos >= ?1",
                [at as i64],
            )?;
            tx.execute("UPDATE playlists SET pos = -pos WHERE pos < 0", [])?;
            tx.execute(
                "INSERT INTO playlists VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8)",
                params![
                    at as i64,
                    p.id,
                    p.name,
                    p.artwork,
                    p.description,
                    p.can_edit,
                    p.date_added,
                    p.last_modified
                ],
            )?;
            tx.commit()?;
        }
        self.replace_playlist_tracks(&p.id, tracks)
    }

    /// Adds songs and albums the user just added to the library: the songs first, as the
    /// newest additions, the albums after the rest. Ones already cached are skipped.
    pub fn add_to_library(&mut self, songs: &[Song], albums: &[Album]) -> rusqlite::Result<()> {
        let tx = self.db.transaction()?;
        {
            let mut known = tx.prepare("SELECT 1 FROM songs WHERE id = ?1")?;
            let mut fresh: Vec<&Song> = Vec::new();
            for s in songs {
                if !known.exists([&s.id])? && !fresh.iter().any(|f| f.id == s.id) {
                    fresh.push(s);
                }
            }
            // Room at the top. Two steps, so no two rows hold the same place on the way.
            tx.execute("UPDATE songs SET pos = -pos - 1", [])?;
            tx.execute("UPDATE songs SET pos = -pos - 1 + ?1", [fresh.len() as i64])?;
            let mut insert = tx.prepare(&format!(
                "INSERT INTO songs (pos, {SONG_COLUMNS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)"
            ))?;
            let mut seen = tx.prepare(&format!(
                "INSERT OR REPLACE INTO song_seen VALUES (?1, {NOW})"
            ))?;
            for (pos, s) in fresh.into_iter().enumerate() {
                seen.execute([&s.id])?;
                insert.execute(params![
                    pos as i64,
                    s.id,
                    s.name,
                    s.artist,
                    s.album,
                    s.album_id,
                    s.duration_ms,
                    s.track_no,
                    s.disc_no,
                    s.genre,
                    s.release_date,
                    s.artwork,
                    s.catalog_id,
                    s.explicit
                ])?;
            }
            let mut known = tx.prepare("SELECT 1 FROM albums WHERE id = ?1")?;
            let mut insert = tx.prepare(
                "INSERT INTO albums VALUES ((SELECT IFNULL(MAX(pos) + 1, 0) FROM albums),?1,?2,?3,?4,?5,?6,?7,?8)",
            )?;
            for a in albums {
                if known.exists([&a.id])? {
                    continue;
                }
                insert.execute(params![
                    a.id,
                    a.name,
                    a.artist,
                    a.artwork,
                    a.date_added,
                    a.release_date,
                    a.track_count,
                    a.genre
                ])?;
            }
        }
        tx.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Song {
        Song {
            id: id.into(),
            name: format!("song {id}"),
            duration_ms: 1000,
            explicit: true,
            ..Song::default()
        }
    }

    fn playlist(id: &str, modified: &str) -> Playlist {
        Playlist {
            id: id.into(),
            name: id.into(),
            last_modified: modified.into(),
            ..Playlist::default()
        }
    }

    #[test]
    fn a_song_is_dated_from_the_sync_that_first_sees_it() {
        let mut store = Store::in_memory().unwrap();
        let sync = |songs: &[&str]| Snapshot {
            songs: songs.iter().map(|id| song(id)).collect(),
            in_added_order: true,
            ..Snapshot::default()
        };
        store.replace_library(&sync(&["i.2", "i.1"])).unwrap();
        let first = store.snapshot().unwrap();
        assert!(first.in_added_order);
        assert_eq!(
            first.seen,
            ["", ""],
            "there before Musa kept track: unknown"
        );
        store
            .replace_library(&sync(&["i.3", "i.2", "i.1"]))
            .unwrap();
        let second = store.snapshot().unwrap();
        assert!(
            second.seen[0].starts_with("20"),
            "new since: {:?}",
            second.seen
        );
        assert_eq!(second.seen[1..], ["", ""]);
        // Added from Musa: at the top, dated now.
        store.add_to_library(&[song("i.4")], &[]).unwrap();
        let third = store.snapshot().unwrap();
        let ids: Vec<&str> = third.songs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["i.4", "i.3", "i.2", "i.1"]);
        assert!(third.seen[0].starts_with("20"));
        // A sync in the old order says so.
        store
            .replace_library(&Snapshot {
                in_added_order: false,
                ..sync(&["i.1"])
            })
            .unwrap();
        assert!(!store.snapshot().unwrap().in_added_order);
    }

    #[test]
    fn a_new_playlist_goes_in_at_its_place_and_library_adds_skip_what_is_cached() {
        let mut store = Store::in_memory().unwrap();
        let snapshot = Snapshot {
            songs: vec![song("i.1")],
            playlists: vec![playlist("a", "1"), playlist("c", "1")],
            ..Snapshot::default()
        };
        store.replace_library(&snapshot).unwrap();
        store
            .put_playlist(1, &playlist("b", "2"), &[song("i.1")])
            .unwrap();
        // Again: already cached, nothing moves.
        store.put_playlist(0, &playlist("b", "2"), &[]).unwrap();
        assert_eq!(store.playlist_names().unwrap(), ["a", "b", "c"]);
        assert_eq!(store.playlist_tracks("b").unwrap(), [song("i.1")]);
        assert!(store.stale_playlists().unwrap().iter().all(|id| id != "b"));
        store
            .add_to_library(&[song("i.1"), song("i.2")], &[])
            .unwrap();
        let ids: Vec<String> = store
            .snapshot()
            .unwrap()
            .songs
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(ids, ["i.2", "i.1"], "the new song is the newest addition");
    }

    #[test]
    fn a_snapshot_round_trips_in_order() {
        let mut store = Store::in_memory().unwrap();
        let snapshot = Snapshot {
            songs: vec![song("b"), song("a")],
            albums: vec![Album {
                id: "l.1".into(),
                track_count: 3,
                ..Album::default()
            }],
            playlists: vec![playlist("p.1", "t1")],
            artists: vec![Artist {
                id: "r.1".into(),
                name: "A".into(),
            }],
            ..Snapshot::default()
        };
        store.replace_library(&snapshot).unwrap();
        let read = store.snapshot().unwrap();
        assert_eq!(read.songs, snapshot.songs);
        assert_eq!(read.albums, snapshot.albums);
        assert_eq!(read.playlists, snapshot.playlists);
        assert_eq!(read.artists, snapshot.artists);
    }

    #[test]
    fn playlist_tracks_survive_a_sync_until_the_playlist_changes() {
        let mut store = Store::in_memory().unwrap();
        let library = |modified| Snapshot {
            playlists: vec![playlist("p.1", modified)],
            ..Snapshot::default()
        };
        store.replace_library(&library("t1")).unwrap();
        assert_eq!(store.stale_playlists().unwrap(), ["p.1"]);

        store
            .replace_playlist_tracks("p.1", &[song("x"), song("y")])
            .unwrap();
        assert!(store.stale_playlists().unwrap().is_empty());

        store.replace_library(&library("t1")).unwrap();
        assert!(store.stale_playlists().unwrap().is_empty());
        assert_eq!(
            store.playlist_tracks("p.1").unwrap(),
            [song("x"), song("y")]
        );

        store.replace_library(&library("t2")).unwrap();
        assert_eq!(store.stale_playlists().unwrap(), ["p.1"]);

        store.replace_library(&Snapshot::default()).unwrap();
        assert!(store.playlist_tracks("p.1").unwrap().is_empty());
    }
}
