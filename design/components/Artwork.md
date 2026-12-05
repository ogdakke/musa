# Artwork

A square image slot for covers, used at every size from a sidebar pin to a page header.

In this reference `seed` draws an invented cover so that previews need no real album art. In the app the slot holds the cover from the artwork cache. Provide `size` in px, or let the container set the width.

- Always square. Corners by size: `radius-xs` up to 44px, `radius-sm` for tiles, `radius-md` in a page header. Artists are round.
- Every slot has a hairline in `artwork-border` just inside its edge, so a white cover keeps a shape on a white window.
- An empty slot is `artwork-placeholder`. Never show a spinner or a broken-image glyph.
- Decode at the size shown. Fade the cover in over `duration-base` only when it arrives after the first frame; a cached cover appears with no fade.
- Don't crop to other shapes, tint it, or put text over it.
