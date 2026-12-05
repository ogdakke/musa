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

The numbers are my first proposal. Tighten or loosen them once milestone 1 gives real
measurements. Rune's `rune-perf` records frame timings, and its headless `Runtime` lets tests
time view builds without a window.

## The UI is familiar

Nothing new in layout. Someone coming from Apple Music should know where everything is.

- A sidebar with pins, the library sections (recently added, artists, albums, songs and the
  rest) and playlists.
- A playlist view.
- Artwork throughout.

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
- Removing from the library, and renaming, reordering or deleting playlists. Private only.
- MusicKit's library write methods don't exist on macOS, so adding to the library, creating
  playlists, ratings and favorites go through the REST API.
- Rate limits are unpublished and apply per developer token, so every user shares them. A local
  cache is required, not optional.

## Architecture

```
src/
  main.rs        app entry, state
  view.rs, ui/   rune views
  musickit.rs    safe wrapper over the shim, the only unsafe code
  api/           Apple Music REST client, types, paging        (milestone 1)
  store/         SQLite library cache and search index          (milestone 1)
  player.rs      queue and transport state, fed by shim events  (milestone 2)
shim/            Swift package, C ABI over MusicKit
scripts/bundle   builds and signs target/Musa.app
```

- HTTP: `ureq` on rune's task threads. Rune has no client or async runtime, and blocking calls on
  its worker pool fit its `Latest` and `AppHandle::update` model. No tokio.
- Tokens stay in memory. MusicKit caches them itself. On 401 or 403, refetch with `ignoreCache`
  and retry once.
- Library cache in SQLite, with FTS5 for search. The app opens from the cache and syncs after.
  This is where the speed comes from. Library IDs change when an item is removed and re-added,
  so sync replaces rather than patches.
- Artwork: fetch bytes ourselves, decode with rune's `ImageCache` at tile size, keep a disk
  cache, and bound the in-memory cache by entry count and bytes. The licence forbids caching
  audio. It doesn't forbid caching artwork.
- Lists use `virtual_rows` and `virtual_grid` with `memo`.
- Rune lacks Now Playing and background media keys. The shim adds `MPNowPlayingInfoCenter` and
  `MPRemoteCommandCenter`, if `ApplicationMusicPlayer` doesn't already publish them.

## Milestones

0. **Prove sign-in.** Done. If the system-issued tokens ever stop working, the fallback is
   signing our own developer token with a MusicKit key and getting the user token from
   `SKCloudServiceController`.
1. **Library, read only.** API client, SQLite sync, sidebar, songs table, albums grid with
   artwork, album and playlist pages, local search. The benchmark suite starts here, with the
   first screen.
2. **Playback.** Player shim, queue, transport bar, Now Playing, media keys, play from any list.
3. **Catalog.** Catalog search, artist and album pages, recommendations, recently played.
4. **Writes.** Add to library, favorites, ratings, create playlists and add tracks.
5. **Release.** Icon, hardened runtime, Developer ID signing, notarization, updates.

## Licence constraints

Apple's developer agreement, section 3.3.6(D), applies to anything using MusicKit:

- The app can't charge for or monetize access to Apple Music.
- No downloading or caching audio.
- Follow the Apple Music identity guidelines for the name and logo.

A free, open client fits. A paid one doesn't.
