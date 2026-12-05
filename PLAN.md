# Plan

Musa is a native macOS Apple Music client. Rune draws the UI, Rust talks to the Apple Music
API, and a small Swift shim over MusicKit handles sign-in and playback.

## Speed is the product

Musa should be the fastest Apple Music client there is. Every decision gets judged on that
while building, not in a tuning pass at the end.

**Cache everything.** Library, playlists, albums, songs, artwork and API responses all live on
disk. Every screen draws from local data. No view waits on the network to draw. A cold launch
shows the real library from the cache, and the network refresh runs behind it.

**Prefetch.** Load what the user is likely to open next before they open it. Playlist and album
contents for what's on screen, artwork for rows about to scroll into view.

**Benchmark everything.** Each of these gets a benchmark and a budget, and a regression is a
bug.

| What | Budget |
| --- | --- |
| Cold launch to the library on screen, from cache | under 300 ms |
| Switching views in the sidebar | one frame |
| Scrolling 50k songs | no dropped frames at the display's refresh rate |
| Library search, per keystroke | under 10 ms |
| Opening a cached playlist or album | one frame |
| Artwork for a visible tile, from disk cache | under 50 ms |

`cargo bench` measures these against a made-up library of 50,000 songs and fails if any is
over. Measured on 2026-12-05, release build, CPU time per frame without the GPU:

| What | Measured |
| --- | --- |
| Read cache, build library, first frame | 80 ms |
| Open any view, worst case | 5.2 ms |
| Search, filter and draw, worst keystroke | 4.4 ms |
| Scroll songs, median and 99th percentile frame | 0.3 ms, 1.9 ms |
| Scroll albums, median and 99th percentile frame | 0.2 ms, 1.3 ms |

The whole launch, measured on 2026-12-05 from `open` to the first frame on the display, release
bundle, M1 Pro: about 400 ms. The process starts about 90 ms after `open` (Launch Services),
reaches `main` about 35 ms later, and Rune builds its event loop about 90 ms after that. The
Info.plist sets `RUNE_WINDOW_BEFORE_LAUNCH`, so the window is made before AppKit's
`finishLaunching` handshake, which saves 65 to 90 ms. AppKit's zoom-in on a new window stays: it
is how every Mac window opens. `MUSA_LAUNCH_TRACE=<file>` writes Rune's and Musa's launch marks,
in ms from the process start: `open -a Musa --env MUSA_LAUNCH_TRACE=/tmp/launch.txt`. The first
launch after a new build also waits about 700 ms on macOS checking the signature.

The launch number leaves out window and GPU start-up, about 230 ms in a debug build. Artwork
load time has no benchmark yet.

## The UI is familiar

Nothing new in layout. Someone coming from Apple Music should know where everything is.

The Musa design system sets the look. `design/README.md` has the rules, `design/tokens.json`
the values, and `design/components/` one spec per component plus `reference.css`, the
reference stylesheet with every measure. Read the spec of a component before touching it.
`src/theme.rs` reads its colours from the tokens file at start-up, and a test checks the sizes
against it. To update, copy the files from the design system again.

Built to the component specs: the transport bar with its now-playing well, the slider, icon
buttons and buttons, the page header with Play and Shuffle, song rows with the number column
and the More button, tiles with their two round buttons, round artist tiles, the sidebar with
Pins and All Playlists, the search field with its clear button, and native menus.

Not built yet from the design system:

- The volume slider in the transport bar. MusicKit's player has no volume of its own.
- Tab between the sidebar, the list and the transport bar. Rune's own Tab order applies.
- SF Symbols in the window. Rune draws the design system's own glyphs. Menus are native and
  do use SF Symbols.
- The hairline under a hovered row. The row's own hairline goes, the next row's stays.
- Remove from Library. It is in the menu, disabled, as the Menu spec asks for actions that
  can't be done: Apple's public API can't remove anything.
- Favorite on an album or a playlist. Apple's API rates them but doesn't say which are
  favourites, so the item is disabled there. On a song it reads the Favourite Songs playlist.
- Add to Playlist is a submenu, as in Music, so its title has no ellipsis. New Playlist… in it
  and ⌘N name the playlist in a field in the sidebar first, since Apple can't rename it later.
  A song the playlist already has isn't added again; Music asks.

Where the app differs because the user asked:

- Hover is instant both ways on list rows. The design system fades it out.
- The menu says Add to Queue where the design system says Play Last.
- A + beside the Playlists heading makes a new playlist. The Sidebar spec keeps actions in
  menus.
- Songs and playlists open newest first, and the sort button and the filter sit above every
  list. Song lists can sort by Artist and by Date Added from the headings.
- Search also lists songs from the Apple Music catalogue under the library's results.
- Search shows shelves of the library's artists, albums and playlists whose names match,
  twelve at most each, above the songs, as Apple Music's search does.
- A selected row is red while the list is the last thing used and grey after, which stands
  in for keyboard focus.
- The player is a liquid glass capsule floating over the bottom of the content, drawn by
  `rune-fx`'s lens through the compositor in `src/glass.rs`, with no shadow. It is laid out
  as Apple Music's: controls, artwork, title, artist and album, More, a thin progress line.
  On the scrubber the song steps back, the bar thickens and the times show. The design
  system has a fixed TransportBar with a thumb on its slider.
- Every artist's and album's name is a link, wherever it is printed.
- No rubber banding yet. Rune only stretches scroll views in its synthesized trackpad mode,
  whose curve can't be set from the app. Turning it on also delayed page swipes.
- The artist picture stays behind the page and blurs progressively. An artwork worker makes
  small blurred copies once, with their fade down the picture in the pixels, and keeps them
  on disk (`src/art.rs`). The page lays them over the sharp picture as plain images: no
  shader and no extra pass. Scrolling fades in one that is all blur.
- A top bar over the content drags the window and holds Back, Forward, the sort button and
  the filter. It is clear at rest and frosts over once the page scrolls. Column headings
  scroll with the page.
- No divide between the library and Apple Music. An album page lists the whole album, an
  artist page is the catalogue's (picture, top songs, latest release, albums, singles), and
  Go to Album and Go to Artist work for any song. The library's own copy of a song is used
  wherever there is one. Whole albums and artist pages are cached on disk (`albums.json`,
  `artists.json`) and a sync fetches them ahead for everything in the library.
- Home shows Apple Music's recommendations. Shelves scroll sideways.
- Back and Forward: the arrows, a two-finger sideways swipe, Cmd-[ and Cmd-].
- The menu of the playing song has "Show in", which opens the list it plays from.
- An account button sits at the foot of the sidebar, under a hairline: a default avatar,
  "Apple Music", and the account's country (or Not Connected). It opens a native menu:
  where Musa stands, Sync Library, Settings… (⌘,, also in the app menu), and Disconnect….
- Settings is its own titled, fixed-size window sharing the app's state
  (`src/settings.rs`): an account card with Connect or Disconnect…, the library's size,
  when it last synced with Sync Now, and Appearance (System, Light, Dark, kept in
  `prefs.json`). The design system has no settings screen; it is built from its tokens and
  Button, with a Mac pop-up button that opens a native menu.
- Disconnect asks first, then stops playback and clears the library and every cache of
  Apple Music data from memory and disk (`src/account.rs`). Musa stays disconnected across
  launches until Connect. It is disabled while a sync runs, which would write the library
  back. macOS gives an app no way to give up its Apple Music access, so the dialog says where
  to turn it off. The artwork cache stays.

Where Apple's API changes what the app can do:

- Pins. Apple's API doesn't expose Music's pins (`/v1/me/library/pins` answers "Unknown
  library resource type"). Musa keeps its own: Pin in the menu of an album or a playlist puts
  it at the top of the sidebar.
- Artist pictures. The library API gives artists a name and no picture. A tile shows the
  catalogue's picture once the artist's page is cached, and a cover of theirs until then.
- A catalogue album opened from a search result waits for one request: there is nothing
  local to draw first.
- The first sync has no cache to draw, and the design system rules out loading text. The app
  draws the empty library until the sync lands, about 16 seconds for 2,750 songs.

## Lists

- The title, the sort and the filter stay put while the list scrolls under them.
- Song lists sort by a click on a column heading: once for its natural order, again to flip
  it, a third time to go back to the list's own order. Musa saves the sort for each list in
  `prefs.json`. Songs opens by date added, newest first. Albums too.
- Apple gives a date added for albums and not for songs, so a song takes its album's date.
- The filter field narrows the list on screen as you type. It matches every word against
  title, artist and album.
- A new sort starts at the top.

## The queue

Musa keeps the queue and gives MusicKit the current song and the one after it. That is what
lets it do more than the system queue:

- Two lists follow the current song. Up Next is what you queued by hand. The second is the
  rest of the album, playlist or list you started from. Up Next plays first.
- Starting another album replaces the second list and keeps Up Next. Nothing asks whether to
  clear the queue.
- Any song can be removed or moved to the front. History is in the same panel, and a song in
  it can play again or be queued again.
- Shuffle changes only the rest of the list. Turning it off puts that back in order.
- The queue and the position survive quitting.
- A list gives the queue at most 1,000 songs, so starting playback costs the same in a
  library of any size.

- Drag a song in Playing Next to reorder it.
- The menu says Play Next and Add to Queue.
- A playlist opens newest first. Apple gives no date for a playlist track, but a playlist
  grows at its end, so its order is the order songs were added. Click Date Added to flip it.

## How sign-in works

Apple Music needs two tokens on every API request.

- A developer token. It says which app is asking. Normally you sign it yourself with a private
  key from the developer portal.
- A Music User Token. It says which account, and comes from the user consenting.

Native MusicKit gives us both without shipping a key. The system mints the developer token for
the app's bundle ID, shows the consent dialog, and refreshes the user token on its own.
`MusicDataRequest.tokenProvider` hands both out as plain strings, so Rust can call
`api.music.apple.com` over ordinary HTTP.

What it needs from us:

1. An App ID in the developer portal with the MusicKit app service turned on.
2. A real `.app` bundle with that bundle ID, signed by the same team.
3. `NSAppleMusicUsageDescription` in Info.plist.

`scripts/bundle` does 2 and 3. Step 1 is a one-time manual step.

Cider takes a different route. It runs MusicKit JS in a webview and has used a developer token
served from its own backend, after Apple blocked reuse of the music.apple.com web player's token
in 2022. Apple's stated position is that anything except your own token "may be blocked at any
time". I'm not copying that, and rune has no webview anyway.

### What the spike showed

Verified on macOS 27.3, Xcode 27.2, with a cargo-built bundle signed with an Apple Development
identity and no provisioning profile:

- The Swift shim builds as a static library from `build.rs` and links into the cargo binary.
- `--auth-request` shows the consent dialog, then returns both tokens.
- `GET /v1/me/storefront` over plain HTTP from Rust returns 200 with those tokens.

So a cargo-built app gets tokens. No Xcode project needed.

Things that cost time:

- A new App ID takes a few minutes to reach Apple's token service. Until then the developer
  token request fails, and the system log says the bundle ID "was likely not registered as a
  valid client identifier". The first API call with a fresh token also returned 401 once.
- Before consent, the developer token request fails with `.permissionDenied`. Ask for consent
  first.
- MusicKit shows the dialog from the main thread. A command-line mode that blocks the main
  thread hangs, so `--auth-request` runs the main run loop.
- Launch the bundle with `open`. Run from a shell, the inner binary's consent request is
  attributed to the terminal.

## Playback

`ApplicationMusicPlayer` from MusicKit, macOS 14 and later, driven through the same shim. It is
the only sanctioned way to play full catalog tracks natively. Apple's licence says MusicKit
content may play "only as rendered by the MusicKit APIs or MusicKit JS", which rules out
fetching the FairPlay streams ourselves.

Limits to accept, from Apple's docs and developer forum reports:

- AAC stereo. No lossless, no Atmos.
- No crossfade. `MusicPlayer.Transition` is iOS only.
- No in-app AirPlay picker or per-app volume. System output still works.
- Playback runs in a system process that has had regressions between macOS releases.
- Whether it plays gapless on macOS is unknown. Test it in milestone 2.

If lossless matters later, a "control Music.app" mode over AppleScript can sit beside this. It
gets Music.app's output quality but can't queue arbitrary catalog tracks.

## What Apple's API doesn't offer

- Lyrics. Not in the public API at all, only on private endpoints. Out of scope.
- The account's name and picture. MusicKit has no identity, and `/v1/me/social-profile`
  answers 404 on the public API (checked 2026-12-06). Music gets them through private
  frameworks; no entitlement opens them. Sign in with Apple would give a name only, once,
  editable by the user, and needs a provisioning profile. The Mac's own user is not the
  Apple Music account, so Musa doesn't show it. `/v1/me/storefront` gives the country.
- Removing from the library, and renaming, reordering or deleting playlists. Private only.
- MusicKit's library write methods don't exist on macOS, so adding to the library, creating
  playlists, ratings and favorites go through the REST API.
- Rate limits are unpublished and apply per developer token, so every user shares them. A local
  cache is required, not optional.

## Architecture

```
src/
  main.rs        entry point and development tools
  lib.rs         app state and navigation
  view.rs        rune views
  musickit.rs    safe wrapper over the shim, the only unsafe code
  api.rs         Apple Music REST client
  store.rs       SQLite library cache
  sync.rs        fills the cache from the API
  library.rs     the library in memory, with search
  art.rs         artwork cache
  theme.rs       the design system's tokens
  player.rs      queue and transport state, fed by shim events  (milestone 2)
shim/            Swift package, C ABI over MusicKit
scripts/bundle   builds and signs target/Musa.app
```

- HTTP: `ureq` on rune's task threads. Rune has no client or async runtime, and blocking calls on
  its worker pool fit its `Latest` and `AppHandle::update` model. No tokio.
- Tokens stay in memory. MusicKit caches them itself. On 401 or 403, refetch with `ignoreCache`
  and retry once.
- Library cache in SQLite. The app opens from the cache and syncs after. This is where the
  speed comes from. Library IDs change when an item is removed and re-added, so sync replaces
  rather than patches.
- Search runs in memory over one lowercased string per song. 1.6 ms for 50,000 songs, so there
  is no index and no thread hop.
- Artwork: six workers download to a disk cache, rune's `ImageCache` decodes at the size
  drawn, and memory holds up to 192 MB, dropping what was drawn longest ago. The newest
  screenful loads first, top down. The licence forbids caching
  audio. It doesn't forbid caching artwork.
- Lists use `virtual_rows` and `virtual_grid` with `memo`.
- Rune lacks Now Playing and background media keys. The shim adds `MPNowPlayingInfoCenter` and
  `MPRemoteCommandCenter`, if `ApplicationMusicPlayer` doesn't already publish them.

## Milestones

0. **Prove sign-in.** Done. If the system-issued tokens ever stop working, the fallback is
   signing our own developer token with a MusicKit key and getting the user token from
   `SKCloudServiceController`.
1. **Library, read only.** Done: API client, SQLite sync, sidebar, songs, albums grid with
   artwork, artists, album and playlist pages, search, sorting, filtering, benchmarks.
2. **Playback.** Done: player shim, queue, transport bar, queue panel, play from any list,
   right-click menus, Space, arrows and Return. Songs follow each other without a gap. Not
   checked yet: media keys and the system Now Playing panel, which MusicKit should handle.
3. **Catalog.** Catalog search, artist and album pages, recommendations, recently played.
4. **Writes.** Done: add to library, favourites for songs, create playlists and add tracks.
   Each shows at once and is sent to Apple on a task thread; a refusal takes it back and says
   so in an alert. Not done: favourites for albums and playlists.
5. **Release.** Icon, hardened runtime, Developer ID signing, notarization, updates.

## Licence constraints

Apple's developer agreement, section 3.3.6(D), applies to anything using MusicKit:

- The app can't charge for or monetize access to Apple Music.
- No downloading or caching audio.
- Follow the Apple Music identity guidelines for the name and logo.

A free, open client fits. A paid one doesn't.
