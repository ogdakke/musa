# AlbumTile

Square artwork with a title and one line under it, for albums, playlists and artists in a grid.

Provide `title`, `artist` (or any second line), and a `seed` for the stand-in artwork. In the app the artwork is the real cover. `onOpen`, `onPlay` and `onMenu(x, y)` report clicks. `round` makes an artist tile. `loading` shows the placeholder.

- Put tiles in a grid with columns at least `size-tile` wide, `space-4` between columns and `space-5` between rows. The grid fills each row with as many columns as fit.
- Artwork has `radius-sm` corners and a hairline in `artwork-border`. No shadow.
- The title is `body` in `text-primary`; the second line is `callout` in `text-secondary`. Each is one line, cut with an ellipsis.
- Hover shows two round buttons on the artwork, play at bottom left and More at bottom right, on `overlay-scrim`. They appear at once and fade out over `duration-fast`. Under the pointer a button turns `accent-fill`.
- A click on the tile opens it. A click on play starts it without leaving the grid.
- Until the cover has decoded the slot is `artwork-placeholder`. The title and second line are already there. The cover fades in over `duration-base`.
- Artist tiles are round, with the name centred and no second line.
