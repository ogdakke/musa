use musa::{api, art, library::Library, musickit, store, sync};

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

/// Runs `work` on a thread while the main run loop turns, then exits. MusicKit needs the loop.
fn cli(work: impl FnOnce() + Send + 'static) -> ! {
    std::thread::spawn(move || {
        work();
        std::process::exit(0);
    });
    musickit::run_main_loop()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        // Development tools. Launch through `open` so macOS attributes them to Musa.
        ["--auth-check"] => cli(|| auth_cli(false)),
        ["--auth-request"] => cli(|| auth_cli(true)),
        ["--api", path] => {
            let path = path.to_owned();
            cli(move || match api::Client::new().get(&path) {
                Ok(body) => println!("{body}"),
                Err(err) => println!("FAILED: {err}"),
            })
        }
        ["--sync"] => cli(|| {
            if let Err(err) = sync_cli() {
                println!("FAILED: {err}");
            }
        }),
        _ => {}
    }

    // Read the cache and ask MusicKit while the window and GPU come up, so the first frame draws
    // the library.
    let boot = std::thread::spawn(|| musa::Boot {
        lib: store::Store::open(&sync::cache_path())
            .and_then(|store| sync::load_library(&store))
            .unwrap_or_default(),
        auth: musickit::auth_status(),
        prefs: musa::prefs::Prefs::load(musa::prefs::Prefs::default_path()),
    });
    let fallback = || musa::Boot {
        lib: Library::default(),
        auth: musickit::AuthStatus::NotDetermined,
        prefs: musa::prefs::Prefs::in_memory(),
    };
    let app = musa::app(
        move || boot.join().unwrap_or_else(|_| fallback()),
        art::Art::default_dir(),
    );
    let handle = app.handle();
    app.on_ready(move |_| musa::start_sync(handle.clone()))
        .run();
}
