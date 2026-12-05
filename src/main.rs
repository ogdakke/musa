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
    let start = Instant::now();
    let path = musa::home::Home::default_path();
    match musa::home::refresh(&client, musa::home::Home::load(&path)) {
        Ok(home) => {
            home.save(&path);
            println!(
                "home: {} shelves, {} track lists in {:?}",
                home.shelves.len(),
                home.tracks.len(),
                start.elapsed()
            );
        }
        Err(err) => println!("home: FAILED: {err}"),
    }
    Ok(())
}

/// Drives the real player the way the app does: play a list, skip, skip twice fast, pause.
/// Prints where the player and the queue stand after each step, how many reports arrived and
/// the longest the main thread went without running.
fn play_test() {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    let lib = store::Store::open(&sync::cache_path())
        .and_then(|store| sync::load_library(&store))
        .unwrap_or_default();
    if lib.songs.len() < 6 {
        println!("FAILED: the cache has fewer than six songs");
        return;
    }
    let path = std::env::temp_dir().join(format!("musa-play-test-{}.json", std::process::id()));
    let player = Arc::new(Mutex::new(musa::player::Player::restored(
        musa::player::Saved::default(),
        path.clone(),
    )));
    let events = Arc::new(AtomicU64::new(0));
    let (shared, count) = (player.clone(), events.clone());
    musickit::player_start(move |event| {
        count.fetch_add(1, Ordering::Relaxed);
        shared.lock().unwrap().on_event(&event);
    });
    let started = Instant::now();
    let report = |step: &str| {
        let player = player.lock().unwrap();
        println!(
            "{:>5.1}s {step}: {:?} \"{}\" at {:.0}s, {} reports so far",
            started.elapsed().as_secs_f64(),
            player.status,
            player.current().map_or("", |song| song.name.as_str()),
            player.position(),
            events.load(Ordering::Relaxed),
        );
    };
    player
        .lock()
        .unwrap()
        .play_list(lib.songs[..6].to_vec(), 0, "Test");
    std::thread::sleep(Duration::from_secs(4));
    report("played 4 seconds");
    player.lock().unwrap().next();
    std::thread::sleep(Duration::from_secs(4));
    report("skipped once");
    player.lock().unwrap().next();
    std::thread::sleep(Duration::from_millis(150));
    player.lock().unwrap().next();
    std::thread::sleep(Duration::from_secs(4));
    report("skipped twice fast");
    player.lock().unwrap().previous();
    std::thread::sleep(Duration::from_millis(100));
    player.lock().unwrap().previous();
    std::thread::sleep(Duration::from_secs(4));
    report("previous twice");
    player.lock().unwrap().toggle();
    std::thread::sleep(Duration::from_secs(1));
    report("paused");
    musickit::player_stop();
    std::thread::sleep(Duration::from_millis(300));
    let _ = std::fs::remove_file(path);
}

/// Searches the catalogue for `term`, prints what came back and plays the first song for a
/// few seconds.
fn search_test(term: &str) {
    let start = std::time::Instant::now();
    let songs = match api::Client::new().catalog_songs(term) {
        Ok(songs) => songs,
        Err(err) => return println!("FAILED: {err}"),
    };
    println!("{} songs in {:?}", songs.len(), start.elapsed());
    for song in songs.iter().take(5) {
        println!(
            "  {} | {} | {} | {} ms | id {}",
            song.name, song.artist, song.album, song.duration_ms, song.id
        );
    }
    let Some(first) = songs.first() else { return };
    musickit::player_start(|event| {
        println!(
            "event: {:?} {} at {:.0}s {:?}",
            event.status, event.song, event.time, event.error
        )
    });
    let item = musickit::PlayItem {
        tag: 1,
        id: first.id.clone(),
        catalog_id: first.catalog_id.clone(),
        name: first.name.clone(),
        artist: first.artist.clone(),
        album: first.album.clone(),
        duration_ms: first.duration_ms,
    };
    musickit::player_play(1, &[item], 0.0, true);
    std::thread::sleep(std::time::Duration::from_secs(5));
    musickit::player_stop();
    std::thread::sleep(std::time::Duration::from_millis(300));
}

/// Plays a song from the catalogue, then one from the library, a few seconds each, and prints
/// what the player reports. Moving from one kind to the other is where playback has failed.
fn mix_test(term: &str) {
    let lib = store::Store::open(&sync::cache_path())
        .and_then(|store| sync::load_library(&store))
        .unwrap_or_default();
    let found = api::Client::new().catalog_songs(term).unwrap_or_default();
    if found.len() < 2 || lib.songs.is_empty() {
        return println!("FAILED: needs two search results and a library song");
    }
    use std::sync::{Arc, Mutex};
    let path = std::env::temp_dir().join(format!("musa-mix-test-{}.json", std::process::id()));
    let player = Arc::new(Mutex::new(musa::player::Player::restored(
        musa::player::Saved::default(),
        path.clone(),
    )));
    let shared = player.clone();
    musickit::player_start(move |event| {
        if event.error.is_some() {
            println!("event: gen {} error {:?}", event.generation, event.error);
        }
        shared.lock().unwrap().on_event(&event);
    });
    let wait = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
    let report = |step: &str| {
        let player = player.lock().unwrap();
        println!(
            "{step}: {:?} \"{}\" at {:.0}s error {:?}",
            player.status,
            player.current().map_or("", |song| song.name.as_str()),
            player.position(),
            player.error
        );
    };
    let mine = lib.songs[..6.min(lib.songs.len())].to_vec();
    player.lock().unwrap().play_list(found.clone(), 0, "Search");
    wait(4000);
    report("search result");
    player.lock().unwrap().play_list(mine.clone(), 0, "Songs");
    wait(4000);
    report("library list after search");
    player.lock().unwrap().play_list(mine.clone(), 2, "Songs");
    wait(4000);
    report("another library song");
    player.lock().unwrap().play_list(found.clone(), 1, "Search");
    wait(4000);
    report("search again");
    // Two starts on each other's heels, as a quick second click makes.
    for gap in [0, 40, 150, 400] {
        player.lock().unwrap().play_list(found.clone(), 0, "Search");
        wait(gap);
        player.lock().unwrap().play_list(mine.clone(), 1, "Songs");
        wait(3500);
        report(&format!("two starts {gap} ms apart"));
    }
    musickit::player_stop();
    wait(300);
    let _ = std::fs::remove_file(path);
}

/// Plays the first songs of a playlist, by name, one at a time, and prints each song's ids
/// and what the player says. Songs in a playlist are not always in the library.
fn playlist_test(name: &str) {
    let Ok(store) = store::Store::open(&sync::cache_path()) else {
        return println!("FAILED: no cache");
    };
    let lib = sync::load_library(&store).unwrap_or_default();
    let Some(list) = lib.playlists.iter().find(|p| p.name == name) else {
        return println!("FAILED: no playlist named {name}");
    };
    let tracks = store.playlist_tracks(&list.id).unwrap_or_default();
    println!("{} ({}): {} tracks", list.name, list.id, tracks.len());
    musickit::player_start(|event| {
        if event.error.is_some() || event.status == musickit::PlayerStatus::Playing {
            println!(
                "  event: gen {} {:?} song {} error {:?}",
                event.generation, event.status, event.song, event.error
            );
        }
    });
    for (n, song) in tracks.iter().take(3).enumerate() {
        println!(
            "play {}: id {} catalog {:?}",
            song.name, song.id, song.catalog_id
        );
        let item = musickit::PlayItem {
            tag: n as u64 + 1,
            id: song.id.clone(),
            catalog_id: song.catalog_id.clone(),
            name: song.name.clone(),
            artist: song.artist.clone(),
            album: song.album.clone(),
            duration_ms: song.duration_ms,
        };
        musickit::player_play(n as u64 + 1, &[item], 0.0, true);
        std::thread::sleep(std::time::Duration::from_secs(4));
    }
    musickit::player_stop();
    std::thread::sleep(std::time::Duration::from_millis(300));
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

/// Runs a list of API requests in order, one at a time. `plan` is JSON Lines, each line
/// `{"id": "...", "method": "POST", "path": "/v1/...", "body": {...}?, "wait_ms": 1500?}`.
/// The id of every request that succeeds is appended to `done`, and ids already there are
/// skipped, so an interrupted run picks up where it stopped. Stops at the first failure.
fn batch_cli(plan: &str, done: &str) {
    use std::io::Write;
    #[derive(serde::Deserialize)]
    struct Step {
        id: String,
        method: String,
        path: String,
        body: Option<serde_json::Value>,
        wait_ms: Option<u64>,
    }
    let finished: std::collections::HashSet<String> = std::fs::read_to_string(done)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let steps: Vec<Step> = match std::fs::read_to_string(plan) {
        Ok(text) => match text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(serde_json::from_str)
            .collect()
        {
            Ok(steps) => steps,
            Err(err) => return println!("FAILED: bad plan: {err}"),
        },
        Err(err) => return println!("FAILED: {plan}: {err}"),
    };
    let mut log = match std::fs::OpenOptions::new().create(true).append(true).open(done) {
        Ok(file) => file,
        Err(err) => return println!("FAILED: {done}: {err}"),
    };
    let client = api::Client::new();
    let total = steps.len();
    for (n, step) in steps.iter().enumerate() {
        if finished.contains(&step.id) {
            continue;
        }
        match client.request(&step.method, &step.path, step.body.as_ref()) {
            Ok(_) => {
                let _ = writeln!(log, "{}", step.id);
                println!("ok {}/{total} {}", n + 1, step.id);
            }
            Err(err) => return println!("FAILED at {}: {err}", step.id),
        }
        std::thread::sleep(std::time::Duration::from_millis(step.wait_ms.unwrap_or(0)));
    }
    println!("DONE {total}");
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
        ["--artist", name] => {
            // Fetches one artist's page into the cache and says what it holds.
            let name = name.to_owned();
            cli(move || match api::Client::new().artist_page(&name, None) {
                Ok(page) => {
                    println!(
                        "{}: {} top songs, {} albums, {} singles, latest {:?}, picture {}",
                        page.name,
                        page.top.len(),
                        page.albums.len(),
                        page.singles.len(),
                        page.latest.as_ref().map(|r| &r.item.name),
                        !page.artwork.is_empty()
                    );
                    let path = musa::artists::Artists::default_path();
                    musa::artists::store(&path, &[(name, page)]);
                }
                Err(err) => println!("FAILED: {err}"),
            })
        }
        ["--play-test"] => cli(play_test),
        ["--playlist-test", name] => {
            let name = name.to_owned();
            cli(move || playlist_test(&name))
        }
        ["--mix-test", term] => {
            let term = term.to_owned();
            cli(move || mix_test(&term))
        }
        ["--search", term] => {
            let term = term.to_owned();
            cli(move || search_test(&term))
        }
        ["--batch", plan, done] => {
            let (plan, done) = (plan.to_owned(), done.to_owned());
            cli(move || batch_cli(&plan, &done))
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
        home: musa::home::Home::load(&musa::home::Home::default_path()),
        albums: musa::albums::Albums::load(&musa::albums::Albums::default_path()),
        artists: musa::artists::Artists::load(&musa::artists::Artists::default_path()),
    });
    let fallback = || musa::Boot {
        lib: Library::default(),
        auth: musickit::AuthStatus::NotDetermined,
        prefs: musa::prefs::Prefs::in_memory(),
        player: musa::player::Player::silent(),
        home: musa::home::Home::default(),
        albums: musa::albums::Albums::default(),
        artists: musa::artists::Artists::default(),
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
