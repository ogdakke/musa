//! Safe wrapper over the Swift MusicKit shim (`shim/`). The only module that uses `unsafe`.

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::mpsc;

type Callback = extern "C" fn(*mut c_void, i32, *const c_char);

unsafe extern "C" {
    fn musa_auth_status() -> i32;
    fn musa_request_authorization(ctx: *mut c_void, cb: Callback);
    fn musa_developer_token(ignore_cache: bool, ctx: *mut c_void, cb: Callback);
    fn musa_user_token(
        developer_token: *const c_char,
        ignore_cache: bool,
        ctx: *mut c_void,
        cb: Callback,
    );
    fn musa_can_play_catalog(ctx: *mut c_void, cb: Callback);
    fn musa_player_start(ctx: *mut c_void, cb: Callback);
    fn musa_player_play(json: *const c_char);
    fn musa_player_set_next(json: *const c_char);
    fn musa_player_pause();
    fn musa_player_resume();
    fn musa_player_seek(seconds: f64);
    fn musa_player_stop();
    fn musa_player_repeat_one(on: bool);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRunLoopRun();
}

/// Runs the main run loop forever. MusicKit hops to the main thread to show the consent dialog,
/// so a command-line mode has to keep the loop turning while a worker thread makes the calls.
/// The app proper doesn't need this: Rune runs the loop.
pub fn run_main_loop() -> ! {
    // SAFETY: called on the main thread, which owns the main run loop.
    unsafe { CFRunLoopRun() };
    unreachable!("the main run loop has no reason to stop")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthStatus {
    NotDetermined,
    Denied,
    Restricted,
    Authorized,
    Unknown,
}

impl AuthStatus {
    fn from_code(code: i32) -> Self {
        match code {
            0 => Self::NotDetermined,
            1 => Self::Denied,
            2 => Self::Restricted,
            3 => Self::Authorized,
            _ => Self::Unknown,
        }
    }
}

/// The developer token and Music User Token the Apple Music API wants on every request.
#[derive(Clone)]
pub struct Tokens {
    pub developer: String,
    pub user: String,
}

type Done = Box<dyn FnOnce(Result<String, String>) + Send>;

extern "C" fn trampoline(ctx: *mut c_void, status: i32, payload: *const c_char) {
    // SAFETY: `ctx` is the `Box<Done>` leaked by `call`, and the shim calls back exactly once.
    let done = unsafe { Box::from_raw(ctx.cast::<Done>()) };
    let text = if payload.is_null() {
        String::new()
    } else {
        // SAFETY: the shim passes a NUL-terminated string that outlives this call.
        unsafe { CStr::from_ptr(payload) }
            .to_string_lossy()
            .into_owned()
    };
    done(if status == 0 { Ok(text) } else { Err(text) });
}

/// Starts a shim call and blocks until its callback fires. Never call on the UI thread.
fn call(start: impl FnOnce(*mut c_void, Callback)) -> Result<String, String> {
    let (tx, rx) = mpsc::channel();
    let done: Done = Box::new(move |res| drop(tx.send(res)));
    start(Box::into_raw(Box::new(done)).cast(), trampoline);
    rx.recv()
        .map_err(|_| "MusicKit never answered".to_owned())?
}

/// Current authorization. Cheap, never prompts.
pub fn auth_status() -> AuthStatus {
    // SAFETY: no arguments, no preconditions.
    AuthStatus::from_code(unsafe { musa_auth_status() })
}

/// Shows the system consent dialog if needed. Blocks until the user answers.
pub fn request_authorization() -> Result<AuthStatus, String> {
    // SAFETY: `call` supplies a context/callback pair the shim uses once.
    let code = call(|ctx, cb| unsafe { musa_request_authorization(ctx, cb) })?;
    Ok(AuthStatus::from_code(code.parse().unwrap_or(-1)))
}

/// Developer token for this app's bundle ID. Blocks. Needs no user consent.
pub fn developer_token(ignore_cache: bool) -> Result<String, String> {
    // SAFETY: as above.
    call(|ctx, cb| unsafe { musa_developer_token(ignore_cache, ctx, cb) })
}

/// Both tokens. Blocks. Pass `ignore_cache` after the API answers 401 or 403.
pub fn tokens(ignore_cache: bool) -> Result<Tokens, String> {
    let developer = developer_token(ignore_cache).map_err(|e| format!("developer token: {e}"))?;
    let c_developer = CString::new(developer.clone()).map_err(|e| e.to_string())?;
    // SAFETY: `c_developer` outlives the call; the shim copies it before returning.
    let user =
        call(|ctx, cb| unsafe { musa_user_token(c_developer.as_ptr(), ignore_cache, ctx, cb) })
            .map_err(|e| format!("user token: {e}"))?;
    Ok(Tokens { developer, user })
}

/// Whether the account has a subscription that can play the catalog. Blocks.
pub fn can_play_catalog() -> Result<bool, String> {
    // SAFETY: as above.
    Ok(call(|ctx, cb| unsafe { musa_can_play_catalog(ctx, cb) })? == "1")
}

// ---------------------------------------------------------------- playback

/// One song handed to the player. `tag` names its place in Musa's queue and comes back in
/// every [`PlayerEvent`].
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayItem {
    pub tag: u64,
    pub id: String,
    pub catalog_id: String,
    pub name: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerStatus {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// What the player is doing now.
#[derive(Debug, Clone, PartialEq, Default, serde::Deserialize)]
#[serde(default)]
pub struct PlayerEvent {
    /// The fresh start this belongs to. Events from an earlier one are stale.
    pub generation: u64,
    pub status: PlayerStatus,
    /// Seconds into the song.
    pub time: f64,
    /// The id of the song playing, or empty.
    pub song: String,
    pub error: Option<String>,
}

type OnEvent = Box<dyn Fn(PlayerEvent) + Send + Sync>;

extern "C" fn event_trampoline(ctx: *mut c_void, _status: i32, payload: *const c_char) {
    if ctx.is_null() || payload.is_null() {
        return;
    }
    // SAFETY: `ctx` is the `Box<OnEvent>` leaked by `player_start`, which lives for the rest of
    // the process, and the payload is a NUL-terminated string that outlives this call.
    let (on_event, text) = unsafe {
        (
            &*ctx.cast::<OnEvent>(),
            CStr::from_ptr(payload).to_string_lossy(),
        )
    };
    if let Ok(event) = serde_json::from_str(&text) {
        on_event(event);
    }
}

/// Starts reporting player changes to `on_event`, on the main thread. Call once.
pub fn player_start(on_event: impl Fn(PlayerEvent) + Send + Sync + 'static) {
    let ctx = Box::into_raw(Box::new(Box::new(on_event) as OnEvent));
    // SAFETY: the shim keeps `ctx` and the callback for the life of the process; `ctx` is leaked.
    unsafe { musa_player_start(ctx.cast(), event_trampoline) };
}

fn with_json(value: &impl serde::Serialize, send: unsafe extern "C" fn(*const c_char)) {
    let Ok(json) = serde_json::to_string(value)
        .map_err(drop)
        .and_then(|json| CString::new(json).map_err(drop))
    else {
        return;
    };
    // SAFETY: `json` is NUL-terminated and the shim copies it before returning.
    unsafe { send(json.as_ptr()) };
}

/// Starts a fresh player queue with `items`, the first of them `at` seconds in. With `play`
/// false it is loaded and left paused. Returns at once; the outcome arrives as an event.
pub fn player_play(generation: u64, items: &[PlayItem], at: f64, play: bool) {
    #[derive(serde::Serialize)]
    struct Request<'a> {
        generation: u64,
        items: &'a [PlayItem],
        at: f64,
        play: bool,
    }
    with_json(
        &Request {
            generation,
            items,
            at,
            play,
        },
        musa_player_play,
    );
}

/// Replaces what the player has lined up after the current song.
pub fn player_set_next(items: &[PlayItem]) {
    with_json(&items, musa_player_set_next);
}

pub fn player_pause() {
    // SAFETY: no arguments; the shim hops to the main actor itself.
    unsafe { musa_player_pause() };
}

pub fn player_resume() {
    // SAFETY: as `player_pause`.
    unsafe { musa_player_resume() };
}

pub fn player_seek(seconds: f64) {
    // SAFETY: as `player_pause`.
    unsafe { musa_player_seek(seconds) };
}

pub fn player_stop() {
    // SAFETY: as `player_pause`.
    unsafe { musa_player_stop() };
}

pub fn player_repeat_one(on: bool) {
    // SAFETY: as `player_pause`.
    unsafe { musa_player_repeat_one(on) };
}
