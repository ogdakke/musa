mod api;
mod model;
mod musickit;
mod store;
mod sync;
mod view;

use musickit::AuthStatus;
use rune::{App, AppHandle, AppSpec};

/// Where the app stands with the user's Apple Music account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Account {
    /// Not connected yet; holds what the system says about this app.
    Disconnected(AuthStatus),
    Connecting,
    Connected {
        can_play_catalog: bool,
    },
    Failed(String),
}

pub struct State {
    pub account: Account,
    handle: AppHandle<State>,
}

impl State {
    /// Asks for consent if needed, then fetches tokens. The dialog and the token service both
    /// block, so this runs on a task thread and lands its result through the handle.
    pub fn connect(&mut self) {
        if self.account == Account::Connecting {
            return;
        }
        self.account = Account::Connecting;
        let handle = self.handle.clone();
        let spawned = rune::task::spawn("connect", move || {
            let account = connect();
            handle.update(move |s, _| s.account = account);
        });
        if let Err(err) = spawned {
            self.account = Account::Failed(err.to_string());
        }
    }
}

fn connect() -> Account {
    match musickit::request_authorization() {
        Ok(AuthStatus::Authorized) => {}
        Ok(status) => return Account::Disconnected(status),
        Err(err) => return Account::Failed(err),
    }
    match musickit::tokens(false) {
        Ok(_) => Account::Connected {
            can_play_catalog: musickit::can_play_catalog().unwrap_or(false),
        },
        Err(err) => Account::Failed(err),
    }
}

/// `--auth-check` reports what MusicKit gives this build without prompting; `--auth-request`
/// also asks for consent and fetches a user token. Both print to stdout and exit. Launch them
/// with `open` so macOS attributes the request to Musa and not to the terminal.
fn auth_cli(request: bool) {
    println!("authorization: {:?}", musickit::auth_status());
    match musickit::developer_token(false) {
        Ok(token) => println!("developer token: ok ({} chars)", token.len()),
        Err(err) => println!("developer token: FAILED: {err}"),
    }
    if request {
        println!("after request: {:?}", musickit::request_authorization());
        match musickit::tokens(false) {
            Ok(tokens) => {
                println!("user token: ok ({} chars)", tokens.user.len());
                match storefront(&tokens) {
                    Ok((status, body)) => println!("GET /v1/me/storefront: {status} {body}"),
                    Err(err) => println!("GET /v1/me/storefront: FAILED: {err}"),
                }
            }
            Err(err) => println!("tokens: FAILED: {err}"),
        }
        println!("can play catalog: {:?}", musickit::can_play_catalog());
    }
}

fn sync_cli() -> Result<(), sync::SyncError> {
    use std::time::Instant;
    let client = api::Client::new();
    let mut store = store::Store::open(&sync::cache_path())?;
    let start = Instant::now();
    let library = sync::sync_library(&client, &mut store)?;
    println!(
        "library: {} songs, {} albums, {} playlists, {} artists in {:?}",
        library.songs.len(),
        library.albums.len(),
        library.playlists.len(),
        library.artists.len(),
        start.elapsed()
    );
    let start = Instant::now();
    let mut count = 0;
    sync::sync_playlist_tracks(&client, &mut store, |_| count += 1)?;
    println!(
        "playlist tracks: {count} playlists in {:?}",
        start.elapsed()
    );
    let start = Instant::now();
    let read = store.snapshot()?;
    println!(
        "cache read: {} songs in {:?}",
        read.songs.len(),
        start.elapsed()
    );
    Ok(())
}

/// The account's storefront: HTTP status and raw body. The smallest request that needs both
/// tokens.
fn storefront(tokens: &musickit::Tokens) -> Result<(u16, String), ureq::Error> {
    let mut response = ureq::get("https://api.music.apple.com/v1/me/storefront")
        .config()
        .http_status_as_error(false)
        .build()
        .header("Authorization", format!("Bearer {}", tokens.developer))
        .header("Music-User-Token", &tokens.user)
        .call()?;
    Ok((
        response.status().as_u16(),
        response.body_mut().read_to_string()?,
    ))
}

fn main() {
    // `--api /v1/...` prints the response to one API request. A development tool.
    if let (Some("--api"), Some(path)) =
        (std::env::args().nth(1).as_deref(), std::env::args().nth(2))
    {
        std::thread::spawn(move || {
            match api::Client::new().get(&path) {
                Ok(body) => println!("{body}"),
                Err(err) => println!("FAILED: {err}"),
            }
            std::process::exit(0);
        });
        musickit::run_main_loop();
    }
    // `--sync` fills the cache from Apple Music and prints what it took. A development tool.
    if std::env::args().nth(1).as_deref() == Some("--sync") {
        std::thread::spawn(|| {
            if let Err(err) = sync_cli() {
                println!("FAILED: {err}");
            }
            std::process::exit(0);
        });
        musickit::run_main_loop();
    }
    if let Some(mode @ ("--auth-check" | "--auth-request")) = std::env::args().nth(1).as_deref() {
        let request = mode == "--auth-request";
        std::thread::spawn(move || {
            auth_cli(request);
            std::process::exit(0);
        });
        musickit::run_main_loop();
    }
    let app = App::new(AppSpec::new(
        "Musa",
        (420.0, 260.0),
        || unreachable!(),
        view::view,
    ));
    let handle = app.handle();
    app.init(move || State {
        account: Account::Disconnected(musickit::auth_status()),
        handle,
    })
    .run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn runtime(account: Account) -> Runtime<State> {
        let handle = App::new(AppSpec::new(
            "Musa",
            (420.0, 260.0),
            || unreachable!(),
            view::view,
        ))
        .handle();
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(State { account, handle }, view::view, (420.0, 260.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn connect_is_offered_only_while_disconnected() {
        assert!(
            runtime(Account::Disconnected(AuthStatus::NotDetermined))
                .find("connect")
                .is_some()
        );
        assert!(
            runtime(Account::Failed("no".into()))
                .find("connect")
                .is_some()
        );
        assert!(runtime(Account::Connecting).find("connect").is_none());
        assert!(
            runtime(Account::Connected {
                can_play_catalog: true
            })
            .find("connect")
            .is_none()
        );
    }
}
