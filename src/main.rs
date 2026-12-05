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

/// Plays the newest song for a few seconds, seeks near its end to see the next one take over,
/// then stops. Prints every player event.
fn play_test() {
    use std::time::Duration;
    let lib = store::Store::open(&sync::cache_path())
        .and_then(|store| sync::load_library(&store))
        .unwrap_or_default();
    let item = |tag: u64, song: &musa::model::Song| musickit::PlayItem {
        tag,
        id: song.id.clone(),
        catalog_id: song.catalog_id.clone(),
        name: song.name.clone(),
        artist: song.artist.clone(),
        album: song.album.clone(),
        duration_ms: song.duration_ms,
    };
    let (Some(first), Some(second), Some(third)) =
        (lib.songs.first(), lib.songs.get(1), lib.songs.get(2))
    else {
        println!("FAILED: the cache has fewer than three songs");
        return;
    };
    musickit::player_start(|event| println!("event: {event:?}"));
    println!(
        "play: {} ({} ms), then {}",
        first.name, first.duration_ms, second.name
    );
    musickit::player_play(1, &[item(1, first), item(2, second)], 0.0, true);
    std::thread::sleep(Duration::from_secs(5));
    println!("replace next with: {}", third.name);
    musickit::player_set_next(&[item(3, third)]);
    std::thread::sleep(Duration::from_secs(1));
    println!("seek to 3 seconds before the end");
    musickit::player_seek(f64::from(first.duration_ms) / 1000.0 - 3.0);
    std::thread::sleep(Duration::from_secs(6));
    println!("pause");
    musickit::player_pause();
    std::thread::sleep(Duration::from_secs(1));
    musickit::player_stop();
    std::thread::sleep(Duration::from_millis(500));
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
        ["--play-test"] => cli(play_test),
        ["--sync"] => cli(|| {
            if let Err(err) = sync_cli() {
                println!("FAILED: {err}");
            }
        }),
        _ => {}
    }

    // Read the cache and ask MusicKit while the window and GPU come up, so the first frame draws
    // the library.
    // MusicKit only plays inside the signed bundle. A bare binary, as `cargo run` and `--snap`
    // use, moves the queue without sound and saves nothing.
    let in_bundle = std::env::current_exe()
        .is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"))
        && !args.iter().any(|arg| arg == "--snap");
    let boot = std::thread::spawn(move || musa::Boot {
        lib: store::Store::open(&sync::cache_path())
            .and_then(|store| sync::load_library(&store))
            .unwrap_or_default(),
        auth: musickit::auth_status(),
        prefs: musa::prefs::Prefs::load(musa::prefs::Prefs::default_path()),
        player: if in_bundle {
            let path = musa::player::Saved::default_path();
            musa::player::Player::restored(musa::player::Saved::load(&path), path)
        } else {
            musa::player::Player::silent()
        },
    });
    let fallback = || musa::Boot {
        lib: Library::default(),
        auth: musickit::AuthStatus::NotDetermined,
        prefs: musa::prefs::Prefs::in_memory(),
        player: musa::player::Player::silent(),
    };
    let app = musa::app(
        move || boot.join().unwrap_or_else(|_| fallback()),
        art::Art::default_dir(),
    );
    let handle = app.handle();
    app.on_ready(move |_| {
        if in_bundle {
            musa::start_player(handle.clone());
        }
        musa::start_sync(handle.clone());
    })
    .run();
}
