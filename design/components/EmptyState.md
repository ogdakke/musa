# EmptyState

A centred message for a view with nothing to show: not connected, no results, an empty playlist.

Provide a `title`, a `message`, and optionally an `action` label with `onAction`.

- The title is 22px, weight 700, in title case with no full stop.
- The message is `body` in `text-secondary`, at most 340px wide, in full sentences. It says what happened and what to do about it.
- At most one button, primary.
- No illustration and no icon.
- Use it only when the view is truly empty. While data is loading, draw the cached view.

Copy for the connect screen:

- Not connected: "Connect Apple Music" / "Musa plays your library and playlists from Apple Music. It needs your permission first." / button "Connect Apple Music".
- Access denied: "Apple Music Access Is Off" / "Turn it on in System Settings, Privacy & Security, Media & Apple Music." / button "Try Again".
- No subscription: "No Apple Music Subscription" / "This account can browse its library, but it can't play songs from the catalog."
- Failed: "Couldn't Connect" / the reason, then "Check your connection and try again." / button "Try Again".
- No search results: "No Results" / "Nothing in your library matches “low tide”."
