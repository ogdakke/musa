# Sidebar

The left pane: the search field, then Pins, Library and Playlists, in that order. It is the only navigation in the app.

Provide `sections` (each a `title` and `items` of `id`, `label` and either an `icon` name or an `artwork` seed), the `selected` id, and `onSelect`.

- A row is `size-sidebar-row` tall with `radius-sm` corners. The icon is `accent`; the label is `body` in `text-primary`.
- The selected row gets `fill-selected`. Its text and icon keep their colours.
- Rows have no hover state, the same as Finder and Music.
- Selection happens on mouse down, not on release. The content area changes in the same frame.
- Up and down arrows move the selection and change the view as they go.
- Pins show 18px artwork in place of an icon. A playlist without its own icon uses `playlist`.
- A long label is cut with an ellipsis. It never wraps.
- Group headers are `section` in `text-secondary`, in title case, never in capitals.

Don't add badges, counts or disclosure arrows. Don't put actions in the sidebar; they belong in menus.
