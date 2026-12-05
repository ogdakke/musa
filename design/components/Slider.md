# Slider

A thin horizontal track for position and volume.

Provide `value` from 0 to 1, a `label` for assistive technology, and `onChange(value, done)`. `done` is true on release and for key presses. `setValue` moves it from outside and is ignored during a drag.

- The track is 4px tall in `fill-press`, with fully round ends. The filled part is `text-secondary`.
- At rest there is no thumb. On hover, focus or drag a 12px thumb in `text-primary` appears and the filled part darkens to `text-primary`.
- The hit area is 16px tall, taller than the track.
- A click anywhere on the track jumps there and starts a drag in the same gesture.
- Left and right arrows move 5%.
- The slider is neutral. Don't fill it with `accent`.
