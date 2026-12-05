# PageHeader

The top of an album or playlist page: large artwork, the title, who it is by, a line of facts, and Play and Shuffle.

Provide `title`, `artist` (leave it out for a playlist), `meta`, a `seed` for the stand-in artwork, and `onPlay` and `onShuffle`.

- Artwork is `size-hero-art` with `radius-md` corners and `shadow-artwork`. This is the only artwork with a shadow.
- The text block sits to the right of the artwork, `space-6` away, aligned to its bottom edge.
- The title is `large-title`. The artist is `title` in `accent` and will link to the artist page.
- `meta` is `caption`: capitals, `text-secondary`, facts separated by a middle dot. Write "Alternative · 2024" or "Playlist · 12 songs, 43 minutes". Leave out audio quality; Musa plays AAC only.
- Play and Shuffle are both primary buttons, 120px wide, `space-3` apart.
- The title can be selected and copied.
