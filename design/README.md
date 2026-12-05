Musa is a native Apple Music client for the Mac, built in Rust on Rune. It should be the fastest one there is, and someone coming from Apple's Music app should know where everything is without looking.

This system follows Apple's Human Interface Guidelines for macOS and the layout of Music. Where Music and a new idea disagree, do what Music does.

## Principles

- **Familiar first.** Sidebar on the left with Pins, Library and Playlists. Artwork in grids. Songs in rows. Playback controls in one fixed bar. Don't invent navigation.
- **Nothing waits.** Every screen draws from the local cache in its first frame. There are no spinners, skeleton screens or loading text anywhere in this system. An artwork slot that has no image yet shows `artwork-placeholder`.
- **The interface answers on mouse down.** Selection, view changes and menus happen in the frame of the press. Hover and press states appear with no transition and fade out over `duration-fast`.
- **Artwork is the colour.** The chrome is grey and one red. Covers supply everything else, so never tint a surface, and never put a shadow or a coloured border on a tile.
- **Content over chrome.** No cards, panels or boxes around lists and grids. Separate things with space and a `separator` hairline.

## Colour

- Use `bg-window` for the content area, `bg-sidebar` for the sidebar, `bg-bar` for the transport bar and `bg-raised` for menus and popovers. These are the only surfaces.
- Text is `text-primary` or `text-secondary`. Use secondary for the second line under a title, for durations and for group headers. `text-tertiary` is for disabled labels and inactive icons only.
- There is one accent, the red. Use `accent` for sidebar icons, the artist link under an album title, the now-playing bars, and labels of secondary buttons. Use `accent-fill` with `on-accent` text for primary buttons, the selected song row and the highlighted menu item.
- White on the red is always `on-accent` on `accent-fill`. Don't put white text on `accent`, which is lighter in dark mode.
- Sliders, progress and toggles in the off state are neutral. Red in a slider reads as an error.
- Interaction is a translucent layer over whatever is underneath: `fill-hover`, `fill-press`, `fill-selected`. Don't pick a new solid grey for a state.
- Both themes follow the system appearance. Every token has a light and a dark value, and nothing in the app is light-only or dark-only.
- Musa has no status colours yet. Errors are plain sentences in `text-secondary` under a title.

## Type

- One family, the system font. On the Mac that is SF Pro, with its own optical sizes and tracking. Don't bundle a font.
- `body` at 13px is the default for almost everything: sidebar rows, song titles, tile titles, menu items.
- A screen has one `large-title`. Shelf headings inside it are `headline`.
- The second line under a title is `callout` in `text-secondary`.
- `section` is for sidebar group headers and column headers. Write them in title case. Don't set them in capitals.
- `caption` in capitals is only for the line of facts under an album or playlist title.
- Durations, track numbers and times use tabular figures and are right-aligned.
- One line each for titles and artists, cut with an ellipsis. Text in lists never wraps.

## Writing

- Controls, menu items, sidebar rows and titles use title case, as macOS does: "Recently Added", "Play Next", "Add to Library", "Try Again".
- Messages are full sentences with a full stop: "Nothing in your library matches “low tide”."
- Name things the way Music does. Songs, Albums, Artists, Playlists, Library, Favorite, Play Next, Play Last, Playing Next.
- A button says what it does, starting with a verb. A menu item that needs more input ends with an ellipsis.
- An error says what happened and what to do. No apology and no exclamation mark. "Apple Music access is off for Musa. Turn it on in System Settings, Privacy & Security, Media & Apple Music."
- Write "Apple Music" in full for the service. Musa is not "Apple Music" and never uses Apple's logo or the Music app icon.
- Write counts and durations out: "12 songs, 43 minutes". Remaining time has a minus sign: "-2:28".
- No emoji.

## Space and shape

- Spacing is the 4px scale in `space-*`. Rows use `space-2` inside and `space-3` between columns. The content area has `space-6` above and `space-8` at the sides.
- Corners follow size: `radius-xs` for small artwork and menu items, `radius-sm` for rows, buttons and tile artwork, `radius-md` for the search field, menus and header artwork, `radius-lg` for popovers.
- Heights are fixed and come from `size-*`. Controls are `size-control`. A sidebar row is `size-sidebar-row`. A song row is `size-row` with artwork and `size-row-compact` without. Fixed heights are what let 50,000 songs scroll as a virtual list.
- Shadows mean "floating above the window". Only menus and popovers have `shadow-menu`. The one other shadow is `shadow-artwork` under the large cover in a page header.
- Hairlines are 1px in `separator`.

## Artwork

- Always square, always with the `artwork-border` hairline inside its edge. Artists are round.
- Sizes in use: 18px in a sidebar pin, `size-row-art` in a song row, 44px in the transport bar, `size-tile` and up in a grid, `size-hero-art` in a page header.
- Decode at the size shown and keep the placeholder until it is ready. A cover from the cache appears with no fade. One that arrives later fades in over `duration-base`.
- The covers in this reference are invented shapes with invented albums and artists. Use them only in previews.

## States and motion

- Hover: `fill-hover` on song rows, buttons and icon buttons. Sidebar rows have no hover.
- Press: `fill-press`. Nothing scales, except the round play button over artwork, which shrinks to 92%.
- Selected: `fill-selected` in the sidebar. In a song list, `accent-fill` while the list has keyboard focus and `fill-selected` when it doesn't.
- Focus: a solid 2px `focus-ring`, 2px outside the control. Only for keyboard focus, never after a click.
- Disabled: `text-tertiary`, no hover or press.
- Now playing: three `accent` bars in place of the track number, moving while the song plays and still when paused.
- Changing view has no transition. Opening a menu has none either. A menu fades out over `duration-fast`.
- Nothing takes longer than `duration-base`. Every transition uses `ease-out`.
- With Reduce Motion on, the now-playing bars hold still and artwork appears without a fade.

## Keyboard

- Space plays or pauses, except in a text field.
- Up and down arrows move the selection in the sidebar and in song lists. Return plays the selected song.
- Command-F focuses search. Escape clears it, and closes a menu.
- Tab moves between the sidebar, the content area and the transport bar.

## Icons

- Use `Musa.Icon` in this reference: 19 glyphs on a 16px grid, outlined at 1.4px except the playback glyphs, which are solid.
- In the Mac app use the matching SF Symbol. The Icon guidelines list the name for each.
- Icons take their colour from where they sit: `accent` in the sidebar, the label's colour in buttons and rows, `text-secondary` in menus.

## In Rune

- Colours map onto a Musa theme struct with one field per colour token, chosen by `cx.system_dark()`. Rune's `tok::theme` has near equivalents for some: `bg`, `text`, `text_secondary`, `separator`, `hover`, `press`. Musa's values replace them.
- The token alphas are written for sRGB blending. Turn on `App::srgb_blend(true)`, or the hover and selected fills look heavier in light mode and fainter in dark.
- `space-1`, `space-2`, `space-3` and `space-6` are `tok::space::S1`, `S2`, `S3` and `S6`. `radius-sm`, `radius-md` and `radius-lg` are `tok::radius::SM`, `MD` and `LG`.
- `body` is `type_::BODY`. `body-strong` is `type_::TITLE`. The other styles are new `TextStyle` constants.
- Grids are `virtual_grid` and song lists are `virtual_rows`, with row heights from `size-row` and `size-row-compact`.
- The components in `components/bundle.js` are a browser reference for look and behaviour. The app's views are written in Rust against the same tokens.
