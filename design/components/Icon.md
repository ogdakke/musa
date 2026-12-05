# Icon

The glyphs used across Musa, drawn on a 16px grid.

Provide a `name`. `Musa.Icon.names` lists them all. The icon takes the text colour of whatever contains it.

- Icons are `size-icon`. The one exception is play and pause in the transport bar, at 20px.
- Outline glyphs have a 1.4px stroke with round caps and joins. Play, pause, next, previous and More are solid.
- Sidebar icons are `accent`. Icons in buttons and rows take the label's colour. Icons in menus are `text-secondary`.
- An icon never stands alone as a control without a label for VoiceOver.

These glyphs were drawn for this reference so it has no dependency on Apple's symbol files. In the Mac app, use the matching SF Symbol where one exists: `play.fill`, `pause.fill`, `forward.fill`, `backward.fill`, `shuffle`, `repeat`, `magnifyingglass`, `clock`, `music.mic`, `square.stack`, `music.note`, `music.note.list`, `square.grid.2x2`, `star`, `ellipsis`, `speaker.wave.2.fill`, `list.bullet`, `plus`, `pin`.
