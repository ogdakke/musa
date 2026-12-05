# SongList

Rows of songs, for album pages, playlists, the Songs view and search results.

Provide `songs` (each `id`, `title`, `artist`, `album`, `duration` in seconds), plus `currentId` and `playing` for the song in the transport bar. Set `artwork` and `album` for the tall layout. `onPlay(id)` and `onMenu(id, x, y)` report what the person did. `setState` updates the playing and selected rows without rebuilding the list.

Two layouts:

- Numbered, `size-row-compact`: on an album page, where the artwork and artist are already in the header.
- With artwork, `size-row`: everywhere songs from different albums mix. Artwork is `size-row-art` with `radius-xs`; the artist sits under the title in `callout`.

States:

- Hover: `fill-hover` behind the row, the track number becomes a play glyph, and the More button appears at the right.
- Selected, list focused: `accent-fill` behind the row and all of its text in `on-accent`.
- Selected, list not focused: `fill-selected`, with the text back in its normal colours.
- Now playing: the track number is replaced by three `accent` bars that move. When paused they hold still.

Interaction:

- Mouse down selects. A double-click, or a click on the track number, plays.
- Up and down arrows move the selection and keep it in view. Return plays it.
- Right-click selects the row, then opens the menu at the pointer. The More button opens the same menu under itself.
- Durations use tabular figures and are right-aligned.

Hairlines in `separator` sit between rows and disappear next to a hovered or selected row. Don't stripe the rows as well.
