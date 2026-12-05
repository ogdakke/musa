# Musa

A native macOS Apple Music client built on [Rune](https://github.com/anomalyco/rune). See
[PLAN.md](PLAN.md).

Today it browses and plays your library: recently added, artists, albums, songs, playlists
and search, drawn from a local cache, with its own queue. Catalogue browsing and editing the
library come later.

## Run

Needs Xcode, macOS 14 or later, and a paid Apple Developer membership.

1. Register an App ID at developer.apple.com, Certificates, Identifiers & Profiles. Use an
   explicit bundle ID and turn on MusicKit under App Services.
2. Write that bundle ID to `./bundle-id`.
3. Build the signed bundle and check sign-in:

```sh
scripts/bundle
open -W -n target/Musa.app --stdout /dev/stdout --stderr /dev/stderr --args --auth-request
open target/Musa.app
```

Launch through `open` so macOS attributes the consent request to Musa and not to the terminal.

`--auth-check` prints the authorization state and tries the developer token without showing
the consent dialog. `--auth-request` also asks for consent and fetches the user token.

`cargo run` works for UI work, but MusicKit refuses tokens outside the signed bundle.

## Install

```sh
scripts/install    # release build to /Applications/Musa.app, then opens it
```

## Develop

```sh
cargo test
cargo bench                                  # the speed budgets, on 50,000 made-up songs
target/debug/musa --snap out.png --scene songs   # a screenshot without opening a window
scripts/api '/v1/me/library/songs?limit=2'  # one API request with the bundle's tokens
rune dev    # hot reload for src/view.rs
```
