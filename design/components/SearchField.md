# SearchField

A single-line filter for the library, at the top of the sidebar.

Provide `placeholder` (default "Search"), an initial `value` if any, and `onInput`, which is called on every keystroke.

- `size-control` tall, `radius-md` corners, `fill-control` background, no border.
- The magnifier and the placeholder are `text-secondary`; typed text is `text-primary`.
- Results update on each keystroke with no debounce. The budget is 10 ms per keystroke, so there is no spinner and no Return to search.
- The clear button appears once there is text. Escape also clears.
- Command-F focuses the field from anywhere.
- Focus shows the `focus-ring` on the field's own edge.
