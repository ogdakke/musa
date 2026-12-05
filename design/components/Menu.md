# Menu

A context menu for a song, album or playlist. In the app this is a native menu; this preview documents its contents and order.

Provide `items`: each a `label` with optional `icon`, `shortcut` and `disabled`, or `"-"` for a separator. `onSelect(item)` reports the choice.

- `bg-raised` with `shadow-menu` and `radius-md` corners. Items are 24px tall with `radius-xs` corners.
- The item under the pointer is `accent-fill` with `on-accent` text and icon.
- It opens at the pointer with no animation and fades out over `duration-fast` when it closes.
- Up and down arrows move, Return chooses, Escape closes.
- Order for a song: playback first (Play Next, Play Last), then library (Add to Library, Add to Playlist…, Favorite), then navigation (Go to Album, Go to Artist), then anything that removes.
- Labels are title case. End a label with an ellipsis when it opens something that needs more input.
- Show an action Musa can't perform yet as disabled. Don't hide it, or the menu changes shape between items.
