# IconButton

A square button with only an icon, for transport controls, More and Playing Next.

Provide an `icon` name, a `label` (shown as the tooltip and read by VoiceOver), and `onPress`. Pass `active` for a toggle. `size: "lg"` is the 36px play button.

- `size-control` square, `radius-sm` corners, icon in `text-primary`.
- Hover is `fill-hover`, mouse down is `fill-press`. No scale.
- A toggle that is on is `accent` on `fill-selected`.
- Disabled is `text-tertiary`.
- Leave `space-1` between neighbouring icon buttons.
- Every icon button has a label, even though it is never shown as text.
