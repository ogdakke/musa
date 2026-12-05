//! Playback. Musa's queue decides what plays; MusicKit's player is given the current song and
//! the one after it, so songs follow each other without a gap. Every call here returns at
//! once. The player answers through [`Player::on_event`].

use std::path::PathBuf;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::model::Song;
use crate::musickit::{self, PlayItem, PlayerEvent, PlayerStatus};
use crate::queue::{Entry, Queue, Repeat, Section};

/// How long a fresh start may take before Musa believes a report that says it isn't playing.
const SETTLE_LIMIT: std::time::Duration = std::time::Duration::from_secs(8);

/// Previous restarts the song when it is further in than this, like every player.
const RESTART_AFTER: f64 = 3.0;

/// The queue and where the current song stopped, kept between launches.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub queue: Queue,
    pub time: f64,
}

impl Saved {
    pub fn default_path() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join("Library/Application Support/Musa/queue.json")
    }

    /// Reads `path`. A missing or unreadable file gives an empty queue. Blocking.
    pub fn load(path: &std::path::Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }
}

pub struct Player {
    pub queue: Queue,
    pub status: PlayerStatus,
    /// Seconds into the song at `as_of`.
    time: f64,
    as_of: Instant,
    /// What went wrong last, in the player's words.
    pub error: Option<String>,
    /// Whether to drive MusicKit. Off in tests and benchmarks, where only the queue moves.
    audio: bool,
    /// Counts fresh starts, to drop the player's reports about an earlier one.
    generation: u64,
    /// Whether MusicKit holds the current song. Not yet after a restore from disk.
    loaded: bool,
    /// The tag of the song MusicKit has lined up after the current one.
    lined_up: Option<u64>,
    /// Set by a fresh start until MusicKit reports the new song playing. On the way there it
    /// still names the old song, then stops, then pauses; none of that is news.
    settling: Option<Instant>,
    /// Where the queue is saved, if anywhere.
    path: Option<PathBuf>,
}

fn item(entry: &Entry) -> PlayItem {
    let song = &entry.song;
    PlayItem {
        tag: entry.tag,
        id: song.id.clone(),
        catalog_id: song.catalog_id.clone(),
        name: song.name.clone(),
        artist: song.artist.clone(),
        album: song.album.clone(),
        duration_ms: song.duration_ms,
    }
}

/// Whether the player's name for a song means this one. It reports the catalogue id when the
/// song has one and the library id otherwise.
fn is(entry: &Entry, id: &str) -> bool {
    !id.is_empty() && (entry.song.catalog_id == id || entry.song.id == id)
}

impl Player {
    /// A player that only moves its queue.
    pub fn silent() -> Self {
        Self {
            queue: Queue::new(),
            status: PlayerStatus::Stopped,
            time: 0.0,
            as_of: Instant::now(),
            error: None,
            audio: false,
            generation: 0,
            loaded: false,
            lined_up: None,
            settling: None,
            path: None,
        }
    }

    /// A player that drives MusicKit, picking up the saved queue, paused where it stopped.
    pub fn restored(saved: Saved, path: PathBuf) -> Self {
        let status = if saved.queue.current.is_some() {
            PlayerStatus::Paused
        } else {
            PlayerStatus::Stopped
        };
        Self {
            queue: saved.queue,
            status,
            time: saved.time,
            audio: true,
            path: Some(path),
            ..Self::silent()
        }
    }

    pub fn current(&self) -> Option<&Song> {
        self.queue.current.as_ref().map(|entry| &entry.song)
    }

    pub fn playing(&self) -> bool {
        self.status == PlayerStatus::Playing
    }

    /// Length of the current song in seconds.
    pub fn duration(&self) -> f64 {
        self.current()
            .map_or(0.0, |song| f64::from(song.duration_ms) / 1000.0)
    }

    /// Seconds into the current song, now.
    pub fn position(&self) -> f64 {
        let elapsed = if self.playing() {
            self.as_of.elapsed().as_secs_f64()
        } else {
            0.0
        };
        (self.time + elapsed).clamp(0.0, self.duration().max(0.0))
    }

    fn set_time(&mut self, seconds: f64) {
        self.time = seconds;
        self.as_of = Instant::now();
    }

    /// Hands the current song and the one after it to MusicKit and plays.
    fn start(&mut self, at: f64) {
        self.error = None;
        self.set_time(at);
        let Some(current) = &self.queue.current else {
            self.stop();
            return;
        };
        self.status = PlayerStatus::Playing;
        self.generation += 1;
        self.loaded = true;
        self.settling = Some(Instant::now());
        let next = self.queue.peek();
        self.lined_up = next.map(|entry| entry.tag);
        if self.audio {
            let items: Vec<PlayItem> = std::iter::once(current).chain(next).map(item).collect();
            musickit::player_play(self.generation, &items, at, true);
            musickit::player_repeat_one(self.queue.repeat == Repeat::One);
        }
        self.save();
    }

    /// Stops and empties the queue, as on disconnecting.
    pub fn clear(&mut self) {
        self.queue = Queue::new();
        self.stop();
    }

    fn stop(&mut self) {
        self.status = PlayerStatus::Stopped;
        self.set_time(0.0);
        self.loaded = false;
        self.lined_up = None;
        if self.audio {
            musickit::player_stop();
        }
        self.save();
    }

    /// After the queue changed under the current song: tells MusicKit what follows now.
    pub fn sync(&mut self) {
        let next = self.queue.peek();
        let tag = next.map(|entry| entry.tag);
        if self.loaded && tag != self.lined_up {
            self.lined_up = tag;
            if self.audio {
                let items: Vec<PlayItem> = next.map(item).into_iter().collect();
                musickit::player_set_next(&items);
            }
        }
        self.save();
    }

    /// Plays `songs[start]` and lines up the rest after it.
    pub fn play_list(&mut self, songs: Vec<Song>, start: usize, source: impl Into<String>) {
        self.queue.play_list(songs, start, source);
        self.start(0.0);
    }

    pub fn play_next(&mut self, songs: Vec<Song>) {
        let idle = self.queue.current.is_none();
        self.queue.play_next(songs);
        if idle { self.start(0.0) } else { self.sync() }
    }

    pub fn play_last(&mut self, songs: Vec<Song>) {
        let idle = self.queue.current.is_none();
        self.queue.play_last(songs);
        if idle { self.start(0.0) } else { self.sync() }
    }

    /// Play or pause.
    pub fn toggle(&mut self) {
        if self.queue.current.is_none() {
            return;
        }
        if self.playing() {
            let now = self.position();
            self.set_time(now);
            self.status = PlayerStatus::Paused;
            if self.audio {
                musickit::player_pause();
            }
            self.save();
        } else if self.loaded {
            self.set_time(self.time);
            self.status = PlayerStatus::Playing;
            if self.audio {
                musickit::player_resume();
            }
        } else {
            self.start(self.time);
        }
    }

    pub fn next(&mut self) {
        if self.queue.advance() {
            self.start(0.0);
        } else {
            self.stop();
        }
    }

    /// Back to the start of the song, or to the song before when already near the start.
    pub fn previous(&mut self) {
        if self.position() > RESTART_AFTER || !self.queue.back() {
            self.seek(0.0);
        } else {
            self.start(0.0);
        }
    }

    pub fn seek(&mut self, seconds: f64) {
        let seconds = seconds.clamp(0.0, self.duration());
        self.set_time(seconds);
        if self.audio && self.loaded {
            musickit::player_seek(seconds);
        }
    }

    /// Plays one song of the queue now.
    pub fn jump(&mut self, section: Section, i: usize) {
        if self.queue.jump(section, i) {
            self.start(0.0);
        }
    }

    pub fn toggle_shuffle(&mut self) {
        self.queue.set_shuffle(!self.queue.shuffle);
        self.sync();
    }

    pub fn cycle_repeat(&mut self) {
        self.queue.cycle_repeat();
        if self.audio {
            musickit::player_repeat_one(self.queue.repeat == Repeat::One);
        }
        self.sync();
    }

    /// Takes in what MusicKit reports. Returns whether anything on screen changed.
    pub fn on_event(&mut self, event: &PlayerEvent) -> bool {
        if event.generation != self.generation || !self.loaded {
            return false;
        }
        if let Some(error) = &event.error {
            self.error = Some(error.clone());
            self.status = PlayerStatus::Paused;
            return true;
        }
        let before = (
            self.status,
            self.queue.current.as_ref().map(|entry| entry.tag),
        );
        if let Some(since) = self.settling {
            let started = event.status == PlayerStatus::Playing
                && self
                    .queue
                    .current
                    .as_ref()
                    .is_some_and(|entry| is(entry, &event.song));
            // If it never starts, take MusicKit's word after a while and show it stopped.
            if !started && since.elapsed() < SETTLE_LIMIT {
                return false;
            }
            self.settling = None;
        }
        let was_at = self.position();
        let near_end = self.duration() - was_at < RESTART_AFTER;
        let on_current = self
            .queue
            .current
            .as_ref()
            .is_some_and(|entry| is(entry, &event.song));
        let on_next = self
            .queue
            .peek()
            .is_some_and(|entry| is(entry, &event.song));
        // The same song twice in a row: the id doesn't change, the clock starts over.
        let same_again = on_current && on_next && near_end && event.time + RESTART_AFTER < was_at;
        if (!on_current && on_next) || same_again {
            self.queue.advance();
            self.lined_up = None;
            self.set_time(event.time);
            self.status = event.status;
            self.sync();
        } else if !on_current
            && self
                .queue
                .history
                .last()
                .is_some_and(|entry| is(entry, &event.song))
        {
            // A media key stepped back inside MusicKit's own queue.
            self.queue.back();
            self.lined_up = None;
            self.set_time(event.time);
            self.status = event.status;
            self.sync();
        } else if on_current {
            let finished = event.status != PlayerStatus::Playing && self.playing() && near_end;
            if finished && self.queue.peek().is_none() {
                // The last song ran out. Repeat All starts the list over.
                self.next();
            } else {
                self.status = event.status;
                self.set_time(event.time);
            }
        } else {
            return false;
        }
        let after = (
            self.status,
            self.queue.current.as_ref().map(|entry| entry.tag),
        );
        // The clock moving is a change too, once a second.
        before != after || (self.position() - was_at).abs() > 0.25 || self.playing()
    }

    /// Writes the queue on a task thread.
    pub fn save(&self) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let saved = Saved {
            queue: self.queue.clone(),
            time: self.position(),
        };
        let _ = rune::task::spawn("queue", move || {
            let Ok(json) = serde_json::to_vec(&saved) else {
                return;
            };
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let partial = path.with_extension("part");
            if std::fs::write(&partial, json).is_ok() {
                let _ = std::fs::rename(&partial, &path);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(names: &str) -> Vec<Song> {
        names
            .split(' ')
            .map(|name| Song {
                id: format!("i.{name}"),
                catalog_id: format!("c.{name}"),
                name: name.to_owned(),
                duration_ms: 200_000,
                ..Song::default()
            })
            .collect()
    }

    fn event(player: &Player, song: &str, time: f64, status: PlayerStatus) -> PlayerEvent {
        PlayerEvent {
            generation: player.generation,
            status,
            time,
            song: song.to_owned(),
            error: None,
        }
    }

    fn names(entries: &[Entry]) -> String {
        entries
            .iter()
            .map(|entry| entry.song.name.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn now(player: &Player) -> &str {
        player.current().map_or("", |song| song.name.as_str())
    }

    #[test]
    fn the_queue_follows_the_player_into_the_next_song() {
        let mut player = Player::silent();
        player.play_list(songs("a b c"), 0, "List");
        assert!(player.playing());
        player.on_event(&event(&player, "c.a", 12.0, PlayerStatus::Playing));
        assert!((player.position() - 12.0).abs() < 0.5);
        player.on_event(&event(&player, "c.b", 0.2, PlayerStatus::Playing));
        assert_eq!(now(&player), "b");
        assert_eq!(
            player.lined_up,
            player.queue.peek().map(|e| e.tag),
            "c is handed over as the next song"
        );
    }

    #[test]
    fn a_skip_ignores_what_the_player_says_on_its_way_to_the_new_song() {
        let mut player = Player::silent();
        player.play_list(songs("a b c"), 0, "List");
        player.on_event(&event(&player, "c.a", 2.0, PlayerStatus::Playing));
        player.next();
        // What MusicKit reported after a skip, in order: the old song, stopped, nothing, the
        // new song stopped, paused, then playing.
        for (song, status) in [
            ("c.a", PlayerStatus::Playing),
            ("c.a", PlayerStatus::Stopped),
            ("", PlayerStatus::Stopped),
            ("c.b", PlayerStatus::Stopped),
            ("c.b", PlayerStatus::Paused),
        ] {
            assert!(!player.on_event(&event(&player, song, 0.0, status)));
            assert_eq!((now(&player), player.status), ("b", PlayerStatus::Playing));
        }
        player.on_event(&event(&player, "c.b", 0.1, PlayerStatus::Playing));
        assert_eq!(
            (now(&player), names(&player.queue.history)),
            ("b", "a".to_owned())
        );
        player.on_event(&event(&player, "c.b", 5.0, PlayerStatus::Paused));
        assert_eq!(
            player.status,
            PlayerStatus::Paused,
            "after that a pause is believed"
        );
    }

    #[test]
    fn reports_from_an_earlier_start_are_dropped() {
        let mut player = Player::silent();
        player.play_list(songs("a b"), 0, "List");
        let stale = event(&player, "c.b", 0.0, PlayerStatus::Playing);
        player.play_list(songs("x y"), 0, "Other");
        assert!(!player.on_event(&stale));
        assert_eq!(now(&player), "x");
    }

    #[test]
    fn previous_restarts_a_song_that_is_under_way_and_steps_back_at_its_start() {
        let mut player = Player::silent();
        player.play_list(songs("a b"), 0, "List");
        player.next();
        player.on_event(&event(&player, "c.b", 0.1, PlayerStatus::Playing));
        player.on_event(&event(&player, "c.b", 40.0, PlayerStatus::Paused));
        player.previous();
        assert_eq!((now(&player), player.position() as u32), ("b", 0));
        player.previous();
        assert_eq!(now(&player), "a");
    }

    #[test]
    fn the_last_song_ending_stops_or_starts_over_with_repeat_all() {
        let mut player = Player::silent();
        player.play_list(songs("a"), 0, "List");
        player.on_event(&event(&player, "c.a", 199.0, PlayerStatus::Playing));
        player.on_event(&event(&player, "c.a", 199.5, PlayerStatus::Paused));
        assert_eq!((player.status, now(&player)), (PlayerStatus::Stopped, ""));

        let mut player = Player::silent();
        player.queue.repeat = Repeat::All;
        player.play_list(songs("a b"), 1, "List");
        player.on_event(&event(&player, "c.b", 199.0, PlayerStatus::Playing));
        player.on_event(&event(&player, "c.b", 199.5, PlayerStatus::Paused));
        assert_eq!((player.status, now(&player)), (PlayerStatus::Playing, "a"));
    }

    #[test]
    fn pausing_holds_the_clock() {
        let mut player = Player::silent();
        player.play_list(songs("a"), 0, "List");
        player.on_event(&event(&player, "c.a", 30.0, PlayerStatus::Playing));
        player.toggle();
        let held = player.position();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(player.position(), held);
        assert_eq!(player.status, PlayerStatus::Paused);
    }
}
