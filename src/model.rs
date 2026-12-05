//! The library as Musa keeps it: plain rows, the same shape in memory and in the cache.

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Song {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub album: String,
    /// Library album ID. Empty for playlist tracks, which don't report one.
    pub album_id: String,
    pub duration_ms: u32,
    pub track_no: u32,
    pub disc_no: u32,
    pub genre: String,
    pub release_date: String,
    pub artwork: String,
    pub catalog_id: String,
    pub explicit: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub artwork: String,
    pub date_added: String,
    pub release_date: String,
    pub track_count: u32,
    pub genre: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub artwork: String,
    pub description: String,
    pub can_edit: bool,
    pub date_added: String,
    pub last_modified: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Artist {
    pub id: String,
    pub name: String,
}

/// Fills in an artwork URL template for a square of `px` pixels. Apple's URLs carry `{w}` and
/// `{h}`; playlist covers the user uploaded are plain URLs and pass through unchanged.
pub fn artwork_url(template: &str, px: u32) -> String {
    template
        .replace("{w}", &px.to_string())
        .replace("{h}", &px.to_string())
}
