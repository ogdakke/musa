//! Artwork: downloaded once to a disk cache, decoded at the size it is drawn, and kept in memory
//! up to a byte budget. Views ask with `get`, which never blocks. A miss queues the load, so
//! exactly what the view mounts gets loaded.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long a cover that failed to download waits before it is asked for again.
const RETRY: Duration = Duration::from_secs(30);

use rune::{Image, ImageCache};

use crate::model::artwork_url;

/// Decoded artwork kept in memory. Past this, the least recently drawn images go.
const MEMORY_BUDGET: usize = 192 << 20;
const WORKERS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Size {
    /// 40 pt, in track rows.
    Thumb,
    /// Up to 200 pt, in grids and page headers.
    Tile,
    /// The picture across the top of an artist page.
    Hero,
    /// The hero picture, lightly blurred. Made from the hero file once and kept on disk.
    HeroSoft,
    /// The hero picture, heavily blurred. Made the same way.
    HeroBlur,
    /// The heavy blur over all of the picture, for when the page has scrolled.
    HeroFull,
}

/// How a blurred copy of a picture is made.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Blur {
    /// The Gaussian's sigma as a fraction of the picture's width.
    sigma: f32,
    /// Where down the picture the copy starts to show and where it shows in full, as
    /// fractions of its height. It is clear above. None shows all of it.
    fade: Option<(f32, f32)>,
}

impl Size {
    /// Pixels on the longest side, for a 2x display.
    fn px(self) -> u32 {
        match self {
            Self::Thumb => 80,
            Self::Tile => 400,
            Self::Hero => 1400,
            Self::HeroSoft => 512,
            Self::HeroBlur | Self::HeroFull => 256,
        }
    }

    /// For a blurred copy, how it is made. The copies are small and the blur and the fade are
    /// already in their pixels, so laying them over the sharp picture is three plain images:
    /// the GPU does no blurring and no extra passes. The fades suit the middle band of a
    /// square picture, which is what an artist page shows.
    fn blur(self) -> Option<Blur> {
        let blur = |sigma, fade| Some(Blur { sigma, fade });
        match self {
            Self::HeroSoft => blur(0.006, Some((0.35, 0.49))),
            Self::HeroBlur => blur(0.045, Some((0.45, 0.65))),
            Self::HeroFull => blur(0.045, None),
            _ => None,
        }
    }
}

type Key = (u64, Size);

/// FNV-1a. The disk cache names files by this, so it has to give the same answer in every build.
fn hash(text: &str) -> u64 {
    hash_more(0xcbf2_9ce4_8422_2325, text.as_bytes())
}

/// FNV-1a over more bytes, from where [`hash`] left off.
fn hash_more(h: u64, bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(h, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// An image's key: its URL without the signing, which changes on every sync, hashed in place
/// since covers are looked up every frame. A cover the user uploaded is signed for S3
/// (`X-Amz-*`); a cover Apple drew for a playlist is signed with `signature`, and its colours
/// and title are the rest of its query, so that stays: every drawn cover has the same path.
fn key(url: &str, size: Size) -> Key {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let mut h = hash(path);
    let mut first = true;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let name = pair.split('=').next().unwrap_or(pair);
        if name == "signature" || name.starts_with("X-Amz-") {
            continue;
        }
        h = hash_more(h, if first { b"?" } else { b"&" });
        h = hash_more(h, pair.as_bytes());
        first = false;
    }
    (h, size)
}

struct Entry {
    image: Image,
    used: Cell<u64>,
    /// When a cover that had to be downloaded arrived. It fades in from then.
    arrived: Option<Instant>,
}

struct Job {
    /// Requests made close together, one screenful, share a batch.
    batch: u64,
    key: Key,
    url: String,
    path: PathBuf,
    /// For a blurred copy: the file it is made from, which `url` downloads, and the sigma.
    from: Option<(PathBuf, Blur)>,
}

/// Called on a worker thread once the file for `key` is on disk, or failed to get there.
/// The flag says whether the file had to be downloaded.
pub type Landed = Arc<dyn Fn(Key, Option<PathBuf>, bool) + Send + Sync>;

/// `duration-base`: how long a late cover takes to fade in.
pub const FADE: std::time::Duration = std::time::Duration::from_millis(200);

/// How long a pause between requests starts a new batch.
const BATCH_GAP: std::time::Duration = std::time::Duration::from_millis(30);

#[derive(Default)]
struct Jobs {
    waiting: Vec<Job>,
    batch: u64,
    last_request: Option<std::time::Instant>,
}

impl Jobs {
    fn push(&mut self, key: Key, url: String, path: PathBuf, from: Option<(PathBuf, Blur)>) {
        let now = std::time::Instant::now();
        if self
            .last_request
            .is_none_or(|last| now.duration_since(last) > BATCH_GAP)
        {
            self.batch += 1;
        }
        self.last_request = Some(now);
        self.waiting.push(Job {
            batch: self.batch,
            key,
            url,
            path,
            from,
        });
    }

    /// The newest batch first, so what is on screen now beats what scrolled past. Within a
    /// batch, the order the view asked in: top of the screen first.
    fn pop(&mut self) -> Option<Job> {
        let newest = self.waiting.iter().map(|job| job.batch).max()?;
        let at = self.waiting.iter().position(|job| job.batch == newest)?;
        Some(self.waiting.remove(at))
    }
}

struct Queue {
    jobs: Mutex<Jobs>,
    ready: Condvar,
}

pub struct Art {
    cache: Option<ImageCache>,
    dir: PathBuf,
    images: HashMap<Key, Entry>,
    /// Requested and not landed yet (`None`), or failed at a moment (`Some`). A failed image
    /// is asked for again after `RETRY`, so covers come back once the network does.
    asked: RefCell<HashMap<Key, Option<Instant>>>,
    bytes: usize,
    tick: Cell<u64>,
    queue: Arc<Queue>,
    landed: Option<Landed>,
    /// When the last fade ends. Frames keep coming until then.
    fading_until: Option<Instant>,
}

impl Art {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            cache: None,
            dir,
            images: HashMap::new(),
            asked: RefCell::new(HashMap::new()),
            bytes: 0,
            tick: Cell::new(0),
            queue: Arc::new(Queue {
                jobs: Mutex::new(Jobs::default()),
                ready: Condvar::new(),
            }),
            landed: None,
            fading_until: None,
        }
    }

    /// Where artwork files live.
    pub fn default_dir() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join("Library/Caches/Musa/artwork")
    }

    /// Connects the decoder and the download workers. Until then `want` does nothing.
    pub fn start(&mut self, cache: ImageCache, landed: Landed) {
        self.cache = Some(cache);
        self.landed = Some(landed.clone());
        let _ = std::fs::create_dir_all(&self.dir);
        for n in 0..WORKERS {
            let (queue, landed) = (self.queue.clone(), landed.clone());
            let _ = std::thread::Builder::new()
                .name(format!("artwork-{n}"))
                .spawn(move || worker(&queue, &landed));
        }
    }

    /// The image for `url`, if it is in memory. Marks it as recently drawn. On a miss, queues the
    /// load and returns `None`; the view re-runs when it lands.
    pub fn get(&self, url: &str, size: Size) -> Option<&Image> {
        let Some(entry) = self.images.get(&key(url, size)) else {
            self.want(url, size);
            return None;
        };
        entry.used.set(self.tick.get());
        Some(&entry.image)
    }

    /// How opaque to draw the image for `url`: 1 for a cover from the cache, rising from 0 over
    /// [`FADE`] for one that was just downloaded. Eases out.
    pub fn opacity(&self, url: &str, size: Size) -> f32 {
        let arrived = self
            .images
            .get(&key(url, size))
            .and_then(|entry| entry.arrived);
        let Some(arrived) = arrived else { return 1.0 };
        let left = 1.0 - (arrived.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0);
        1.0 - left * left
    }

    /// Whether a cover is fading in right now.
    pub fn fading(&self) -> bool {
        self.fading_until
            .is_some_and(|until| Instant::now() < until)
    }

    /// Starts loading `url` unless it is loaded, loading or failed.
    pub fn want(&self, url: &str, size: Size) {
        if url.is_empty() || self.cache.is_none() {
            return;
        }
        let key = key(url, size);
        if self.images.contains_key(&key) {
            return;
        }
        {
            let mut asked = self.asked.borrow_mut();
            let waiting = match asked.get(&key) {
                Some(None) => true,
                Some(Some(failed)) => failed.elapsed() < RETRY,
                None => false,
            };
            if waiting {
                return;
            }
            asked.insert(key, None);
        }
        let file = |px: u32| self.dir.join(format!("{:016x}-{px}", key.0));
        let job = match size.blur() {
            // A blurred copy comes from the hero file, downloaded first if it isn't there.
            Some(blur) => (
                artwork_url(url, Size::Hero.px()),
                // The recipe is in the name, so changing it makes new files.
                self.dir.join(format!(
                    "{:016x}-{}-blur{:.0}-{:.0}-{:.0}.png",
                    key.0,
                    size.px(),
                    blur.sigma * 1000.0,
                    blur.fade.map_or(0.0, |fade| fade.0 * 100.0),
                    blur.fade.map_or(0.0, |fade| fade.1 * 100.0),
                )),
                Some((file(Size::Hero.px()), blur)),
            ),
            None => (artwork_url(url, size.px()), file(size.px()), None),
        };
        self.queue
            .jobs
            .lock()
            .unwrap()
            .push(key, job.0, job.1, job.2);
        self.queue.ready.notify_one();
    }

    /// Advances the clock eviction goes by. Call once per batch of landed images.
    pub fn touch(&self) {
        self.tick.set(self.tick.get() + 1);
    }

    /// A worker finished `key`. On the UI thread: hands the file to the decoder.
    pub fn land(&mut self, key: Key, path: Option<PathBuf>, downloaded: bool) {
        let (Some(path), Some(cache)) = (path, &self.cache) else {
            self.asked.borrow_mut().insert(key, Some(Instant::now()));
            return;
        };
        self.asked.borrow_mut().remove(&key);
        let px = key.1.px();
        let image = cache.file_scaled(path, px as f32 / 2.0, 2.0);
        self.bytes += (px * px * 4) as usize;
        self.images.insert(
            key,
            Entry {
                image,
                used: Cell::new(self.tick.get()),
                arrived: downloaded.then(Instant::now),
            },
        );
        if downloaded {
            self.fading_until = Some(Instant::now() + FADE);
        }
        self.evict();
    }

    fn evict(&mut self) {
        if self.bytes <= MEMORY_BUDGET {
            return;
        }
        let mut by_age: Vec<(u64, Key)> = self
            .images
            .iter()
            .map(|(k, e)| (e.used.get(), *k))
            .collect();
        by_age.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in by_age {
            if self.bytes <= MEMORY_BUDGET * 3 / 4 {
                break;
            }
            self.images.remove(&key);
            self.bytes -= (key.1.px() * key.1.px() * 4) as usize;
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.images.len()
    }
}

fn worker(queue: &Queue, landed: &Landed) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .build()
        .into();
    loop {
        let job = {
            let mut jobs = queue.jobs.lock().unwrap();
            loop {
                if let Some(job) = jobs.pop() {
                    break job;
                }
                jobs = queue.ready.wait(jobs).unwrap();
            }
        };
        let cached = job.path.exists();
        let on_disk = cached
            || match &job.from {
                Some((source, blur)) => {
                    (source.exists() || download(&agent, &job.url, source).is_some())
                        && blurred(source, &job.path, job.key.1.px(), *blur).is_some()
                }
                None => download(&agent, &job.url, &job.path).is_some(),
            };
        landed(job.key, on_disk.then_some(job.path), !cached);
    }
}

/// Writes a small, Gaussian-blurred copy of the picture at `source` to `path`. Runs on an
/// artwork worker, once per picture.
fn blurred(source: &std::path::Path, path: &std::path::Path, px: u32, blur: Blur) -> Option<()> {
    let picture = image::ImageReader::open(source)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let small = picture.thumbnail(px, px).to_rgba8();
    let mut soft = image::imageops::blur(&small, blur.sigma * small.width() as f32);
    let height = soft.height().max(2) as f32 - 1.0;
    for (_, y, pixel) in soft.enumerate_pixels_mut() {
        let shown = blur.fade.map_or(1.0, |(from, to)| {
            let t = ((y as f32 / height - from) / (to - from).max(0.001)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        });
        pixel.0[3] = (shown * 255.0).round() as u8;
    }
    let partial = path.with_extension("part");
    soft.save_with_format(&partial, image::ImageFormat::Png)
        .ok()?;
    std::fs::rename(&partial, path).ok()
}

fn download(agent: &ureq::Agent, url: &str, path: &std::path::Path) -> Option<()> {
    let bytes = agent
        .get(url)
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(16 << 20)
        .read_to_vec()
        .ok()?;
    // Write beside the target and rename, so a half-written file is never read as artwork.
    let partial = path.with_extension("part");
    std::fs::write(&partial, bytes).ok()?;
    std::fs::rename(&partial, path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawn_playlist_covers_differ_by_their_query_and_signing_is_ignored() {
        let drawn = |c1: &str, t: &str, sig: &str| {
            format!(
                "https://is1-ssl.mzstatic.com/image/thumb/gen/1200x1200AM.PDCXS11.jpg?c1={c1}&c2=E21072&signature={sig}&t={t}&tc=000000&vkey=1"
            )
        };
        assert_ne!(
            key(&drawn("24B28F", "a2lycA", "x"), Size::Thumb),
            key(&drawn("CCCCCC", "TGF0", "x"), Size::Thumb),
            "two playlists, two covers"
        );
        assert_eq!(
            key(&drawn("24B28F", "a2lycA", "one"), Size::Thumb),
            key(&drawn("24B28F", "a2lycA", "two"), Size::Thumb),
            "re-signed, the same cover"
        );
        let upload = "https://store-033.blobstore.apple.com/sq/94/02/image";
        assert_eq!(
            key(
                &format!("{upload}?X-Amz-Date=1&X-Amz-Signature=abc"),
                Size::Thumb
            ),
            key(upload, Size::Thumb),
            "an uploaded cover keys by its path, as before"
        );
    }

    fn started() -> Art {
        let dir = std::env::temp_dir().join(format!("musa-art-test-{}", std::process::id()));
        let mut art = Art::new(dir);
        art.cache = Some(ImageCache::new(Arc::new(|| {})));
        art
    }

    #[test]
    fn the_newest_screenful_loads_first_and_top_down() {
        let mut jobs = Jobs::default();
        let push = |jobs: &mut Jobs, n: u64| {
            jobs.push((n, Size::Thumb), String::new(), PathBuf::new(), None)
        };
        push(&mut jobs, 1);
        push(&mut jobs, 2);
        std::thread::sleep(BATCH_GAP * 2);
        push(&mut jobs, 3);
        push(&mut jobs, 4);
        let order: Vec<u64> = std::iter::from_fn(|| jobs.pop())
            .map(|job| job.key.0)
            .collect();
        assert_eq!(order, [3, 4, 1, 2]);
    }

    #[test]
    fn signed_urls_share_a_key_and_sizes_do_not() {
        assert_eq!(
            key("https://a/b?X-Amz-Signature=1", Size::Tile),
            key("https://a/b?X-Amz-Signature=2", Size::Tile)
        );
        assert_ne!(
            key("https://a/b", Size::Tile),
            key("https://a/b", Size::Thumb)
        );
    }

    #[test]
    fn memory_stays_inside_the_budget_and_keeps_what_was_drawn_last() {
        let mut art = started();
        let tile = (400 * 400 * 4) as usize;
        let fits = MEMORY_BUDGET / tile;
        for i in 0..fits + 50 {
            art.touch();
            art.land(
                key(&format!("u{i}"), Size::Tile),
                Some(PathBuf::from("/nonexistent")),
                false,
            );
        }
        assert!(art.bytes <= MEMORY_BUDGET);
        assert!(art.len() < fits + 50);
        assert!(art.get(&format!("u{}", fits + 49), Size::Tile).is_some());
        assert!(art.get("u0", Size::Tile).is_none());
    }
}
