# Musa

A native macOS Apple Music client on Rune. Read [PLAN.md](PLAN.md) first. It has the
architecture, the milestones and what Apple's API can't do.

## Speed is the product

Musa should be the fastest Apple Music client there is. Judge every change on that.

- Cache everything on disk. Every screen draws from local data. No view waits on the network.
- Prefetch what the user is likely to open next.
- Benchmark everything. PLAN.md has the budgets. A regression is a bug. New screens and new
  data paths come with a benchmark.
- Nothing blocks the UI thread. No file, database or network work there.

## The UI is familiar

Lay things out the way Apple Music does. Follow the design system in `design/README.md`.
Every component has a spec in `design/components/`, and `reference.css` there has every
measure. Read the spec before building or changing that component. Deviate only where the
user said to. PLAN.md lists those places.
Use the tokens in `src/theme.rs` for every colour, size, radius and type style. Don't write a
literal colour in a view. No spinners or loading text.

Check a view by rendering it: `target/debug/musa --snap out.png --scene songs --theme light`.
Scenes are listed in `src/lib.rs`.

## Commands

```sh
cargo test
cargo clippy            # keep it at zero warnings
cargo fmt
cargo bench             # the budgets in PLAN.md
scripts/bundle          # builds and signs target/Musa.app, needs ./bundle-id
open target/Musa.app
```

MusicKit only issues tokens inside the signed bundle, launched with `open`. `cargo run` works
for UI work against the local cache but can't sign in. To check sign-in:

```sh
open -W -n target/Musa.app --stdout /dev/stdout --stderr /dev/stderr --args --auth-request
```

## Code rules

- `src/musickit.rs` is the only file with `unsafe`. It wraps the Swift shim in `shim/`.
- Use only Apple's public API at `api.music.apple.com` with MusicKit's own tokens. No private
  `amp-api` endpoints, no web player token, no fetching audio streams ourselves.
- Never log or print tokens.
- Rune is pinned to one `dev` commit in Cargo.toml. The `[patch.crates-io]` block must use the
  same commit.

## Rune conventions

- State is a plain struct. Handlers mutate it, then the view re-runs.
- Long lists use `virtual_rows` or `virtual_grid` with `memo`. Build only mounted rows.
- Find items by key in row handlers, never by index.
- Background work runs on `rune::task::spawn` and lands through `AppHandle::update`.
- Bound every cache by entry count and by bytes.
- A scroll area inside a flex column needs `.min_h(0.0)` on the columns between.
