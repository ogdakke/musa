//! What plays next. Musa owns the queue and hands the player one song ahead, so the queue can
//! do what the system one can't: keep what the user queued when they start another album,
//! reorder and remove anything, step back through history, and shuffle without losing the
//! original order.
//!
//! Two lists follow the current song. `next` is what the user queued by hand. `later` is the
//! rest of the album, playlist or list they started from. `next` always plays first, and
//! starting something else replaces `later` and leaves `next` alone.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::Song;

/// The most songs a list contributes to the queue. Keeps starting playback from a library of
/// any size inside a frame.
pub const LIST_CAP: usize = 1000;
const HISTORY_CAP: usize = 200;

/// One place in the queue. The tag tells two copies of a song apart, and is in list order for
/// songs that came from a list, so sorting by it undoes a shuffle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub tag: u64,
    pub song: Song,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    History,
    Next,
    Later,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Queue {
    /// Played songs, oldest first.
    pub history: Vec<Entry>,
    pub current: Option<Entry>,
    /// Queued by hand. Plays before `later`.
    pub next: Vec<Entry>,
    /// The rest of the list playback started from.
    pub later: Vec<Entry>,
    /// The name of that list, for "Playing From".
    pub source: String,
    /// The whole list, for Repeat All to start over.
    cycle: Vec<Song>,
    pub shuffle: bool,
    pub repeat: Repeat,
    tag: u64,
    seed: u64,
}

impl Queue {
    pub fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        Self::with_seed(nanos)
    }

    pub fn with_seed(seed: u64) -> Self {
        Self {
            seed: seed | 1,
            ..Self::default()
        }
    }

    fn entry(&mut self, song: Song) -> Entry {
        self.tag += 1;
        Entry {
            tag: self.tag,
            song,
        }
    }

    fn random(&mut self) -> u64 {
        // xorshift64*
        if self.seed == 0 {
            self.seed = 0x9E37_79B9_7F4A_7C15;
        }
        self.seed ^= self.seed >> 12;
        self.seed ^= self.seed << 25;
        self.seed ^= self.seed >> 27;
        self.seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A random index below `len`, or 0 when there is nothing to pick from.
    pub fn pick(&mut self, len: usize) -> usize {
        if len == 0 {
            return 0;
        }
        (self.random() % len as u64) as usize
    }

    fn shuffle_later(&mut self) {
        for i in (1..self.later.len()).rev() {
            let j = (self.random() % (i as u64 + 1)) as usize;
            self.later.swap(i, j);
        }
    }

    fn retire_current(&mut self) {
        if let Some(entry) = self.current.take() {
            self.history.push(entry);
            if self.history.len() > HISTORY_CAP {
                let extra = self.history.len() - HISTORY_CAP;
                self.history.drain(..extra);
            }
        }
    }

    /// Plays `songs[start]` and lines up the rest of `songs` after it. What the user queued by
    /// hand stays. With shuffle on, every other song of the list follows in random order.
    pub fn play_list(&mut self, songs: Vec<Song>, start: usize, source: impl Into<String>) {
        if start >= songs.len() {
            return;
        }
        self.retire_current();
        self.source = source.into();
        self.cycle.clone_from(&songs);
        // Tags go out in list order, whatever plays first, so unshuffling restores that order.
        let mut entries: Vec<Entry> = songs.into_iter().map(|song| self.entry(song)).collect();
        let mut later = entries.split_off(start);
        self.current = Some(later.remove(0));
        if self.shuffle {
            later.append(&mut entries);
            self.later = later;
            self.shuffle_later();
        } else {
            self.later = later;
        }
    }

    /// Queues songs to play right after the current one.
    pub fn play_next(&mut self, songs: Vec<Song>) {
        let entries: Vec<Entry> = songs.into_iter().map(|song| self.entry(song)).collect();
        if self.current.is_none() {
            let mut entries = entries;
            if !entries.is_empty() {
                self.current = Some(entries.remove(0));
            }
            self.next.splice(0..0, entries);
            return;
        }
        self.next.splice(0..0, entries);
    }

    /// Queues songs after everything else the user queued.
    pub fn play_last(&mut self, songs: Vec<Song>) {
        for song in songs {
            let entry = self.entry(song);
            if self.current.is_none() {
                self.current = Some(entry);
            } else {
                self.next.push(entry);
            }
        }
    }

    /// The song that follows the current one, if it is known. Repeat One isn't counted here:
    /// the player loops the song itself.
    pub fn peek(&self) -> Option<&Entry> {
        self.next.first().or_else(|| self.later.first())
    }

    /// Moves to the following song. False when the queue has run out, which leaves nothing
    /// current.
    pub fn advance(&mut self) -> bool {
        self.retire_current();
        if !self.next.is_empty() {
            self.current = Some(self.next.remove(0));
        } else if !self.later.is_empty() {
            self.current = Some(self.later.remove(0));
        } else if self.repeat == Repeat::All && !self.cycle.is_empty() {
            let songs = self.cycle.clone();
            self.later = songs.into_iter().map(|song| self.entry(song)).collect();
            if self.shuffle {
                self.shuffle_later();
            }
            self.current = Some(self.later.remove(0));
        }
        self.current.is_some()
    }

    /// Steps back to the song played before. The current one goes back to the front of the
    /// line. False when there is no history.
    pub fn back(&mut self) -> bool {
        let Some(previous) = self.history.pop() else {
            return false;
        };
        if let Some(current) = self.current.replace(previous) {
            self.later.insert(0, current);
        }
        true
    }

    /// Plays one song of the queue now. From `next` it is taken out of the line and the rest
    /// stay. From `later` the songs before it are skipped. From history it plays again.
    pub fn jump(&mut self, section: Section, i: usize) -> bool {
        match section {
            Section::Next if i < self.next.len() => {
                let entry = self.next.remove(i);
                self.retire_current();
                self.current = Some(entry);
            }
            Section::Later if i < self.later.len() => {
                let entry = self.later.drain(..=i).next_back();
                self.retire_current();
                self.current = entry;
            }
            Section::History if i < self.history.len() => {
                let again = self.entry(self.history[i].song.clone());
                if let Some(current) = self.current.replace(again) {
                    self.later.insert(0, current);
                }
            }
            _ => return false,
        }
        true
    }

    /// Where the entry tagged `tag` is in `section` now. Handlers find their song this way, so
    /// a click lands on the right one even if the queue moved since the row was drawn.
    pub fn find(&self, section: Section, tag: u64) -> Option<usize> {
        let list = match section {
            Section::History => &self.history,
            Section::Next => &self.next,
            Section::Later => &self.later,
        };
        list.iter().position(|entry| entry.tag == tag)
    }

    pub fn remove(&mut self, section: Section, i: usize) {
        let list = match section {
            Section::History => &mut self.history,
            Section::Next => &mut self.next,
            Section::Later => &mut self.later,
        };
        if i < list.len() {
            list.remove(i);
        }
    }

    /// Moves a song of `later` or history to the front of what the user queued.
    pub fn promote(&mut self, section: Section, i: usize) {
        let entry = match section {
            Section::Later if i < self.later.len() => self.later.remove(i),
            Section::Next if i < self.next.len() => self.next.remove(i),
            Section::History if i < self.history.len() => {
                let song = self.history[i].song.clone();
                self.entry(song)
            }
            _ => return,
        };
        self.next.insert(0, entry);
    }

    /// Moves one hand-queued song to another place among them.
    pub fn reorder(&mut self, from: usize, to: usize) {
        if from < self.next.len() && to < self.next.len() && from != to {
            let entry = self.next.remove(from);
            self.next.insert(to, entry);
        }
    }

    pub fn clear_next(&mut self) {
        self.next.clear();
    }

    pub fn clear_later(&mut self) {
        self.later.clear();
        self.cycle.clear();
    }

    /// Shuffle changes only the rest of the list. Turning it off puts that back in list order.
    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        if on {
            self.shuffle_later();
        } else {
            self.later.sort_by_key(|entry| entry.tag);
        }
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
    }

    pub fn is_empty(&self) -> bool {
        self.current.is_none() && self.next.is_empty() && self.later.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(names: &str) -> Vec<Song> {
        names
            .split(' ')
            .map(|name| Song {
                id: name.to_owned(),
                name: name.to_owned(),
                ..Song::default()
            })
            .collect()
    }

    fn names(entries: &[Entry]) -> String {
        entries
            .iter()
            .map(|e| e.song.name.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn now(queue: &Queue) -> &str {
        queue.current.as_ref().map_or("", |e| e.song.name.as_str())
    }

    #[test]
    fn a_list_plays_from_the_chosen_song_to_its_end() {
        let mut queue = Queue::with_seed(7);
        queue.play_list(songs("a b c d"), 1, "Album");
        assert_eq!((now(&queue), names(&queue.later).as_str()), ("b", "c d"));
        assert!(queue.advance());
        assert!(queue.advance());
        assert_eq!(now(&queue), "d");
        assert!(!queue.advance(), "nothing follows the last song");
        assert_eq!(names(&queue.history), "b c d");
    }

    #[test]
    fn what_the_user_queued_plays_first_and_survives_starting_another_list() {
        let mut queue = Queue::with_seed(7);
        queue.play_list(songs("a b c"), 0, "One");
        queue.play_last(songs("x"));
        queue.play_next(songs("y z"));
        queue.play_last(songs("w"));
        assert_eq!(names(&queue.next), "y z x w");
        queue.play_list(songs("m n"), 0, "Two");
        assert_eq!(
            (
                now(&queue),
                names(&queue.next).as_str(),
                names(&queue.later).as_str()
            ),
            ("m", "y z x w", "n")
        );
        queue.advance();
        assert_eq!(
            now(&queue),
            "y",
            "the hand-queued songs come before the rest of the list"
        );
    }

    #[test]
    fn shuffle_keeps_the_current_song_and_turning_it_off_restores_the_order() {
        let mut queue = Queue::with_seed(42);
        queue.play_list(songs("a b c d e f g h"), 2, "List");
        queue.set_shuffle(true);
        assert_eq!(now(&queue), "c");
        assert_ne!(names(&queue.later), "d e f g h");
        queue.advance();
        queue.set_shuffle(false);
        let rest = names(&queue.later);
        let mut sorted: Vec<&str> = rest.split(' ').collect();
        sorted.sort_unstable();
        assert_eq!(rest, sorted.join(" "), "back in list order");
        assert_eq!(queue.later.len(), 4);
    }

    #[test]
    fn starting_a_list_with_shuffle_on_plays_every_other_song_of_it() {
        let mut queue = Queue::with_seed(3);
        queue.shuffle = true;
        queue.play_list(songs("a b c d e"), 3, "List");
        assert_eq!(now(&queue), "d");
        let mut rest: Vec<String> = queue.later.iter().map(|e| e.song.name.clone()).collect();
        rest.sort();
        assert_eq!(rest.join(" "), "a b c e");
    }

    #[test]
    fn back_returns_to_the_last_song_and_keeps_the_current_one_in_line() {
        let mut queue = Queue::with_seed(7);
        queue.play_list(songs("a b c"), 0, "List");
        queue.advance();
        assert!(queue.back());
        assert_eq!((now(&queue), names(&queue.later).as_str()), ("a", "b c"));
        assert!(!queue.back(), "no history left");
    }

    #[test]
    fn repeat_all_starts_the_list_over() {
        let mut queue = Queue::with_seed(7);
        queue.repeat = Repeat::All;
        queue.play_list(songs("a b"), 1, "List");
        assert!(queue.advance());
        assert_eq!((now(&queue), names(&queue.later).as_str()), ("a", "b"));
    }

    #[test]
    fn jumping_reordering_promoting_and_removing() {
        let mut queue = Queue::with_seed(7);
        queue.play_list(songs("a b c d"), 0, "List");
        queue.play_last(songs("x y z"));
        queue.reorder(2, 0);
        assert_eq!(names(&queue.next), "z x y");
        queue.promote(Section::Later, 2);
        assert_eq!(
            (names(&queue.next).as_str(), names(&queue.later).as_str()),
            ("d z x y", "b c")
        );
        queue.remove(Section::Next, 1);
        queue.jump(Section::Next, 1);
        assert_eq!((now(&queue), names(&queue.next).as_str()), ("x", "d y"));
        queue.jump(Section::Later, 1);
        assert_eq!((now(&queue), names(&queue.later).as_str()), ("c", ""));
        queue.jump(Section::History, 0);
        assert_eq!((now(&queue), names(&queue.later).as_str()), ("a", "c"));
    }

    #[test]
    fn a_queue_survives_a_round_trip_through_json() {
        let mut queue = Queue::with_seed(7);
        queue.play_list(songs("a b c"), 1, "List");
        queue.play_last(songs("x"));
        let read: Queue = serde_json::from_slice(&serde_json::to_vec(&queue).unwrap()).unwrap();
        assert_eq!(read, queue);
    }
}
