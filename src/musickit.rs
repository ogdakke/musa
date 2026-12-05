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
    #[allow(dead_code, reason = "read by the API client, milestone 1")]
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
