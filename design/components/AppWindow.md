# AppWindow

The whole Musa window with every component wired together, for judging how the pieces behave side by side. It takes no props and uses the invented sample library.

Try these:

- Click a sidebar row. The view changes on mouse down, with no transition.
- Hover an album tile, then press its play button. Click the tile itself to open the album.
- Double-click a song, or click its track number, to play it. The number becomes the now-playing bars and the transport bar fills in.
- Click a song once, then use the up and down arrows. Return plays the selection. Space plays or pauses from anywhere.
- Right-click a song or tile, or use the More button, for the menu. Escape or a click elsewhere closes it.
- Drag the scrubber and the volume slider.
- Type in the search field. The list filters on every keystroke. Try a word that matches nothing.

## Layout

- Two panes: the sidebar at `size-sidebar`, then the content area, which scrolls on its own.
- The transport bar is pinned under the content area at `size-transport` and never scrolls.
- The content area has `space-6` above and below and `space-8` on each side. A song list runs `space-2` wider than the text on both sides, so its row highlight has room around the text.
- Under 700px wide the sidebar is hidden. The Mac app has a minimum window width instead.
