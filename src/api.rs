//! Apple Music REST client. Blocking: call it from task threads, never the UI thread.

use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::home::{Item, Kind, Shelf};
use crate::model::{Album, Artist, Playlist, Song};
use crate::musickit::{self, Tokens};

/// The most items one library request returns.
const PAGE: usize = 100;
/// Requests in flight while paging. Apple's rate limit is unpublished and shared by every user of
/// the app, so stay modest.
const PARALLEL: usize = 4;

const BASE: &str = "https://api.music.apple.com";

#[derive(Debug)]
pub enum Error {
    /// MusicKit wouldn't give us tokens.
    Auth(String),
    /// The request never got an answer.
    Network(String),
    /// Apple answered with a failure status.
    Status(u16, String),
    /// The body wasn't the JSON we expected.
    Decode(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Auth(e) => write!(f, "sign-in failed: {e}"),
            Self::Network(e) => write!(f, "network: {e}"),
            Self::Status(code, body) => write!(f, "Apple Music answered {code}: {body}"),
            Self::Decode(e) => write!(f, "unexpected response: {e}"),
        }
    }
}

pub struct Client {
    agent: ureq::Agent,
    tokens: Mutex<Option<Tokens>>,
    /// The account's storefront, such as "fi". Catalogue requests are per storefront.
    storefront: Mutex<Option<String>>,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(30)))
            .build();
        Self {
            agent: config.into(),
            tokens: Mutex::new(None),
            storefront: Mutex::new(None),
        }
    }

    fn tokens(&self, refresh: bool) -> Result<Tokens, Error> {
        let mut slot = self.tokens.lock().unwrap();
        if refresh || slot.is_none() {
            *slot = Some(musickit::tokens(refresh).map_err(Error::Auth)?);
        }
        Ok(slot.clone().unwrap())
    }

    /// GETs `path` (starting with `/v1/`, as the API's own `next` links do) and returns the body.
    /// Refetches tokens once on 401 or 403, and waits out 429s.
    pub fn get(&self, path: &str) -> Result<String, Error> {
        let url = format!("{BASE}{path}");
        let mut refreshed = false;
        let mut waits = 0;
        loop {
            let tokens = self.tokens(refreshed)?;
            let mut response = self
                .agent
                .get(&url)
                .header("Authorization", format!("Bearer {}", tokens.developer))
                .header("Music-User-Token", &tokens.user)
                .call()
                .map_err(|e| Error::Network(e.to_string()))?;
            let status = response.status().as_u16();
            let body = response
                .body_mut()
                .read_to_string()
                .map_err(|e| Error::Network(e.to_string()))?;
            match status {
                200..=299 => return Ok(body),
                401 | 403 if !refreshed => refreshed = true,
                429 if waits < 5 => {
                    waits += 1;
                    std::thread::sleep(Duration::from_millis(500 << waits));
                }
                _ => return Err(Error::Status(status, body)),
            }
        }
    }
}

#[derive(Deserialize)]
struct Page<A> {
    #[serde(default = "Vec::new")]
    data: Vec<Resource<A>>,
    meta: Option<Meta>,
}

#[derive(Deserialize)]
struct Meta {
    total: Option<usize>,
}

#[derive(Deserialize)]
struct Resource<A> {
    id: String,
    attributes: Option<A>,
    relationships: Option<Relationships>,
}

#[derive(Deserialize)]
struct Relationships {
    albums: Option<Related>,
}

#[derive(Deserialize)]
struct Related {
    #[serde(default)]
    data: Vec<Ref>,
}

#[derive(Deserialize)]
struct Ref {
    id: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Artwork {
    url: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct PlayParams {
    catalog_id: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct SongAttrs {
    name: String,
    artist_name: String,
    album_name: String,
    duration_in_millis: u32,
    track_number: u32,
    disc_number: u32,
    genre_names: Vec<String>,
    release_date: String,
    artwork: Artwork,
    play_params: PlayParams,
    content_rating: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct AlbumAttrs {
    name: String,
    artist_name: String,
    artwork: Artwork,
    date_added: String,
    release_date: String,
    track_count: u32,
    genre_names: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Description {
    standard: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct PlaylistAttrs {
    name: String,
    artwork: Artwork,
    description: Description,
    can_edit: bool,
    date_added: String,
    last_modified_date: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ArtistAttrs {
    name: String,
}

fn first(mut names: Vec<String>) -> String {
    if names.is_empty() {
        String::new()
    } else {
        names.swap_remove(0)
    }
}

/// Percent-encodes a query value.
fn percent(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn song(r: Resource<SongAttrs>) -> Option<Song> {
    let a = r.attributes?;
    let album_id = r
        .relationships
        .and_then(|rel| rel.albums)
        .and_then(|al| al.data.into_iter().next());
    Some(Song {
        id: r.id,
        name: a.name,
        artist: a.artist_name,
        album: a.album_name,
        album_id: album_id.map(|al| al.id).unwrap_or_default(),
        duration_ms: a.duration_in_millis,
        track_no: a.track_number,
        disc_no: a.disc_number,
        genre: first(a.genre_names),
        release_date: a.release_date,
        artwork: a.artwork.url,
        catalog_id: a.play_params.catalog_id,
        explicit: a.content_rating == "explicit",
    })
}

fn album(r: Resource<AlbumAttrs>) -> Option<Album> {
    let a = r.attributes?;
    Some(Album {
        id: r.id,
        name: a.name,
        artist: a.artist_name,
        artwork: a.artwork.url,
        date_added: a.date_added,
        release_date: a.release_date,
        track_count: a.track_count,
        genre: first(a.genre_names),
    })
}

fn playlist(r: Resource<PlaylistAttrs>) -> Option<Playlist> {
    let a = r.attributes?;
    Some(Playlist {
        id: r.id,
        name: a.name,
        artwork: a.artwork.url,
        description: a.description.standard,
        can_edit: a.can_edit,
        date_added: a.date_added,
        last_modified: a.last_modified_date,
    })
}

impl Client {
    fn page<A: DeserializeOwned>(
        &self,
        path: &str,
        query: &str,
        offset: usize,
    ) -> Result<Page<A>, Error> {
        let body = self.get(&format!("{path}?limit={PAGE}&offset={offset}{query}"))?;
        serde_json::from_str(&body).map_err(|e| Error::Decode(format!("{path}: {e}")))
    }

    /// Every item of a paged collection, in the API's order. Pages by offset, in parallel: the
    /// API's own `next` links drop the rest of the query string.
    fn all<A, T>(
        &self,
        path: &str,
        query: &str,
        map: fn(Resource<A>) -> Option<T>,
    ) -> Result<Vec<T>, Error>
    where
        A: DeserializeOwned + Send,
        T: Send,
    {
        let head: Page<A> = self.page(path, query, 0)?;
        let total = head
            .meta
            .as_ref()
            .and_then(|m| m.total)
            .unwrap_or(head.data.len());
        let offsets: Vec<usize> = (PAGE..total).step_by(PAGE).collect();
        let mut pages: Vec<Option<Result<Page<A>, Error>>> = offsets.iter().map(|_| None).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let slots = Mutex::new(&mut pages);
        std::thread::scope(|scope| {
            for _ in 0..PARALLEL.min(offsets.len()) {
                scope.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(&offset) = offsets.get(i) else { break };
                        let page = self.page(path, query, offset);
                        slots.lock().unwrap()[i] = Some(page);
                    }
                });
            }
        });
        let mut out: Vec<T> = head.data.into_iter().filter_map(map).collect();
        for page in pages {
            out.extend(
                page.expect("every offset was fetched")?
                    .data
                    .into_iter()
                    .filter_map(map),
            );
        }
        Ok(out)
    }

    /// The account's storefront code. Asked once, then remembered.
    pub fn storefront(&self) -> Result<String, Error> {
        if let Some(code) = self.storefront.lock().unwrap().clone() {
            return Ok(code);
        }
        #[derive(Deserialize)]
        struct Id {
            id: String,
        }
        #[derive(Deserialize)]
        struct Body {
            data: Vec<Id>,
        }
        let body: Body = serde_json::from_str(&self.get("/v1/me/storefront")?)
            .map_err(|e| Error::Decode(e.to_string()))?;
        let code = body
            .data
            .into_iter()
            .next()
            .map(|s| s.id)
            .ok_or_else(|| Error::Decode("no storefront".into()))?;
        *self.storefront.lock().unwrap() = Some(code.clone());
        Ok(code)
    }

    /// Songs in the Apple Music catalogue that match `term`, best first. Their `id` and
    /// `catalog_id` are both the catalogue id.
    pub fn catalog_songs(&self, term: &str) -> Result<Vec<Song>, Error> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Results {
            songs: Option<Page<SongAttrs>>,
        }
        #[derive(Deserialize)]
        struct Body {
            results: Results,
        }
        let path = format!(
            "/v1/catalog/{}/search?types=songs&limit=25&term={}",
            self.storefront()?,
            percent(term)
        );
        let body: Body =
            serde_json::from_str(&self.get(&path)?).map_err(|e| Error::Decode(e.to_string()))?;
        let found = body.results.songs.map(|page| page.data).unwrap_or_default();
        Ok(found
            .into_iter()
            .filter_map(song)
            .map(|mut song| {
                song.catalog_id.clone_from(&song.id);
                song
            })
            .collect())
    }

    /// The account's recommendations as shelves of albums and playlists. Stations are left
    /// out: Musa can't play them yet.
    pub fn recommendations(&self) -> Result<Vec<Shelf>, Error> {
        let body: serde_json::Value =
            serde_json::from_str(&self.get("/v1/me/recommendations?limit=30")?)
                .map_err(|e| Error::Decode(e.to_string()))?;
        let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
        let shelves = body["data"].as_array().map_or(&[][..], Vec::as_slice);
        Ok(shelves
            .iter()
            .filter_map(|shelf| {
                let items: Vec<Item> = shelf["relationships"]["contents"]["data"]
                    .as_array()?
                    .iter()
                    .filter_map(|item| {
                        let attrs = &item["attributes"];
                        let (kind, by) = match item["type"].as_str()? {
                            "albums" => (Kind::Album, &attrs["artistName"]),
                            "playlists" => (Kind::Playlist, &attrs["curatorName"]),
                            _ => return None,
                        };
                        Some(Item {
                            kind,
                            id: text(&item["id"]),
                            name: text(&attrs["name"]),
                            by: text(by),
                            artwork: text(&attrs["artwork"]["url"]),
                        })
                    })
                    .take(crate::home::SHELF_ITEMS)
                    .collect();
                let title = text(&shelf["attributes"]["title"]["stringForDisplay"]);
                (!items.is_empty() && !title.is_empty()).then_some(Shelf { title, items })
            })
            .collect())
    }

    /// The songs of an album or a playlist in the catalogue, in its order. A playlist gives
    /// its first hundred.
    pub fn catalog_tracks(&self, kind: Kind, id: &str) -> Result<Vec<Song>, Error> {
        let (group, limit) = match kind {
            Kind::Album => ("albums", 300),
            Kind::Playlist => ("playlists", 100),
        };
        let path = format!(
            "/v1/catalog/{}/{group}/{id}/tracks?limit={limit}",
            self.storefront()?
        );
        let page: Page<SongAttrs> =
            serde_json::from_str(&self.get(&path)?).map_err(|e| Error::Decode(e.to_string()))?;
        Ok(page
            .data
            .into_iter()
            .filter_map(song)
            .map(|mut song| {
                song.catalog_id.clone_from(&song.id);
                song
            })
            .collect())
    }

    /// A whole album from the catalogue with all its tracks, in one request. `id` is a
    /// library album id ("l.…") or a catalogue id. An album the catalogue lacks comes back
    /// with no tracks.
    pub fn full_album(&self, id: &str) -> Result<crate::albums::Full, Error> {
        #[derive(Deserialize)]
        struct Track {
            id: String,
            #[serde(rename = "type", default)]
            kind: String,
            attributes: Option<SongAttrs>,
        }
        #[derive(Deserialize)]
        struct Tracks {
            #[serde(default)]
            data: Vec<Track>,
        }
        #[derive(Deserialize)]
        struct Rel {
            tracks: Option<Tracks>,
        }
        #[derive(Deserialize)]
        struct Album {
            id: String,
            attributes: Option<AlbumAttrs>,
            relationships: Option<Rel>,
        }
        #[derive(Deserialize)]
        struct Body {
            #[serde(default)]
            data: Vec<Album>,
        }
        let path = if id.starts_with("l.") {
            format!("/v1/me/library/albums/{id}/catalog?include=tracks")
        } else {
            format!(
                "/v1/catalog/{}/albums/{id}?include=tracks",
                self.storefront()?
            )
        };
        let body = match self.get(&path) {
            Ok(body) => body,
            Err(Error::Status(404, _)) => return Ok(crate::albums::Full::default()),
            Err(err) => return Err(err),
        };
        let body: Body = serde_json::from_str(&body).map_err(|e| Error::Decode(e.to_string()))?;
        let Some(found) = body.data.into_iter().next() else {
            return Ok(crate::albums::Full::default());
        };
        let attrs = found.attributes.unwrap_or_default();
        let album_id = found.id;
        let tracks = found
            .relationships
            .and_then(|rel| rel.tracks)
            .map(|tracks| tracks.data)
            .unwrap_or_default()
            .into_iter()
            .filter(|track| track.kind == "songs")
            .filter_map(|track| {
                song(Resource {
                    id: track.id,
                    attributes: track.attributes,
                    relationships: None,
                })
            })
            .map(|mut song| {
                song.catalog_id.clone_from(&song.id);
                song.album_id.clone_from(&album_id);
                song
            })
            .collect();
        Ok(crate::albums::Full {
            item: Item {
                kind: Kind::Album,
                id: album_id,
                name: attrs.name,
                by: attrs.artist_name,
                artwork: attrs.artwork.url,
            },
            genre: first(attrs.genre_names),
            release_date: attrs.release_date,
            tracks,
        })
    }

    /// An artist's page from the catalogue. With `library_id` the artist is the library's
    /// own; without, the best match for `name`. An artist the catalogue lacks comes back
    /// with no id.
    pub fn artist_page(
        &self,
        name: &str,
        library_id: Option<&str>,
    ) -> Result<crate::artists::Page, Error> {
        use crate::artists::{Page as ArtistPage, Release};
        use serde_json::Value;
        let json = |body: String| -> Result<Value, Error> {
            serde_json::from_str(&body).map_err(|e| Error::Decode(e.to_string()))
        };
        let id_of = |value: &Value| value.get("id").and_then(Value::as_str).map(str::to_owned);
        let mut id = None;
        if let Some(library_id) = library_id {
            match self.get(&format!("/v1/me/library/artists/{library_id}/catalog")) {
                Ok(body) => id = json(body)?["data"].get(0).and_then(id_of),
                Err(Error::Status(404, _)) => {}
                Err(err) => return Err(err),
            }
        }
        let storefront = self.storefront()?;
        if id.is_none() {
            let path = format!(
                "/v1/catalog/{storefront}/search?types=artists&limit=1&term={}",
                percent(name)
            );
            id = json(self.get(&path)?)?["results"]["artists"]["data"]
                .get(0)
                .and_then(id_of);
        }
        let Some(id) = id else {
            return Ok(ArtistPage::default());
        };
        let path = format!(
            "/v1/catalog/{storefront}/artists/{id}?views=top-songs,latest-release,full-albums,singles"
        );
        let mut body = json(self.get(&path)?)?;
        let mut artist = body["data"].get_mut(0).map(Value::take).unwrap_or_default();
        let mut view = |name: &str| artist["views"][name]["data"].take();
        let releases = |data: Value| -> Vec<Release> {
            serde_json::from_value::<Vec<Resource<AlbumAttrs>>>(data)
                .unwrap_or_default()
                .into_iter()
                .filter_map(album)
                .map(|album| Release {
                    item: Item {
                        kind: Kind::Album,
                        id: album.id,
                        name: album.name,
                        by: album.artist,
                        artwork: album.artwork,
                    },
                    release_date: album.release_date,
                    tracks: album.track_count,
                })
                .collect()
        };
        let top = serde_json::from_value::<Vec<Resource<SongAttrs>>>(view("top-songs"))
            .unwrap_or_default()
            .into_iter()
            .filter_map(song)
            .map(|mut song| {
                song.catalog_id.clone_from(&song.id);
                song
            })
            .collect();
        let latest = releases(view("latest-release")).into_iter().next();
        let albums = releases(view("full-albums"));
        let singles = releases(view("singles"));
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        Ok(ArtistPage {
            id,
            name: text(&artist["attributes"]["name"]),
            artwork: text(&artist["attributes"]["artwork"]["url"]),
            top,
            latest,
            albums,
            singles,
            fetched: 0,
        })
    }

    /// All the top songs of a catalogue artist, up to a hundred.
    pub fn artist_top(&self, artist_id: &str) -> Result<Vec<Song>, Error> {
        let path = format!(
            "/v1/catalog/{}/artists/{artist_id}/view/top-songs?limit=100",
            self.storefront()?
        );
        let page: Page<SongAttrs> =
            serde_json::from_str(&self.get(&path)?).map_err(|e| Error::Decode(e.to_string()))?;
        Ok(page
            .data
            .into_iter()
            .filter_map(song)
            .map(|mut song| {
                song.catalog_id.clone_from(&song.id);
                song
            })
            .collect())
    }

    /// The catalogue album a catalogue song is on.
    pub fn album_of_song(&self, song_id: &str) -> Result<Option<String>, Error> {
        let path = format!(
            "/v1/catalog/{}/songs/{song_id}/albums?limit=1",
            self.storefront()?
        );
        let page: Page<AlbumAttrs> =
            serde_json::from_str(&self.get(&path)?).map_err(|e| Error::Decode(e.to_string()))?;
        Ok(page.data.into_iter().next().map(|album| album.id))
    }

    pub fn library_songs(&self) -> Result<Vec<Song>, Error> {
        self.all("/v1/me/library/songs", "&include=albums", song)
    }

    pub fn library_albums(&self) -> Result<Vec<Album>, Error> {
        self.all("/v1/me/library/albums", "", album)
    }

    pub fn library_playlists(&self) -> Result<Vec<Playlist>, Error> {
        self.all("/v1/me/library/playlists", "", playlist)
    }

    pub fn library_artists(&self) -> Result<Vec<Artist>, Error> {
        self.all("/v1/me/library/artists", "", |r: Resource<ArtistAttrs>| {
            Some(Artist {
                id: r.id,
                name: r.attributes?.name,
            })
        })
    }

    /// A playlist's tracks in playlist order. Apple answers 404 for an empty playlist.
    pub fn playlist_tracks(&self, playlist_id: &str) -> Result<Vec<Song>, Error> {
        match self.all(
            &format!("/v1/me/library/playlists/{playlist_id}/tracks"),
            "",
            song,
        ) {
            Err(Error::Status(404, _)) => Ok(Vec::new()),
            other => other,
        }
    }
}
