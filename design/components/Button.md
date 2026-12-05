# Button

A labelled action. Musa has few: Play, Shuffle, and the buttons on the empty and connect screens.

Provide `label`, optionally an `icon` name, a `variant`, and `onPress`.

- `primary`: `accent-fill` with `on-accent` text. For the main action of a page. Play and Shuffle are both primary, side by side.
- `secondary` (the default): `fill-control` with `accent` text.
- `plain`: no background, `accent` text. For "See All" beside a shelf heading.
- `size-control` tall, `radius-sm` corners, label in `body-strong`, icon `space-1h` before the label.
- Hover adds `fill-hover` over the button; mouse down adds `fill-press`. Both appear at once and fade out over `duration-fast`. Nothing scales or moves.
- Disabled is `text-tertiary` on `fill-control`.
- Labels are title case and start with a verb: "Add to Library", "Connect Apple Music", "Try Again".
