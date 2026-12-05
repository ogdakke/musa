# TransportBar

Playback controls, the current song and volume, pinned to the bottom of the window.

Provide `track` (`title`, `artist`, `album`, `duration`), `playing`, `position` in seconds, `shuffle`, `repeat` and `volume`. The callbacks are `onToggle`, `onNext`, `onPrev`, `onSeek(seconds)`, `onShuffle`, `onRepeat`, `onVolume` and `onQueue`. `setState` updates any of these in place.

Three zones:

- Left: Shuffle, Previous, Play or Pause, Next, Repeat. Play is a 36px button with a 20px icon; the others are `size-control`.
- Centre: the now-playing well, at most 520px wide, on `fill-control` with `radius-md` corners. Artwork is flush left. The title is `body-strong`, centred, with elapsed time to its left and remaining time to its right in `caption`. "Artist — Album" sits under it in `callout`. The scrubber runs along the bottom.
- Right: the volume slider, then Playing Next.

Behaviour:

- Shuffle and Repeat are toggles. On is `accent` on `fill-selected`.
- Previous restarts the song when more than three seconds have played. Otherwise it goes back one.
- The scrubber follows the pointer while dragging and seeks once, on release.
- Remaining time is written with a minus sign and counts down.
- With nothing playing the well shows a single note glyph and Previous, Play and Next are disabled.
- Space plays or pauses from anywhere except a text field.
- The bar is `size-transport` tall on `bg-bar` with a `separator` hairline on top. It never hides or scrolls.
