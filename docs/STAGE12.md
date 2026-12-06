# Stage 12: Now playing in the menu bar (status 6 December 2026)

The song that is playing shows in the menu bar, as `Title — Artist` with a note beside it.

## Using it

Whatever Windows treats as the current media session shows: Spotify, a browser tab playing
video or music, Media Player, and so on (the same session the media keys control). The segment
sits on the right of the bar, between the tray icons and the battery.

| | |
|---|---|
| a song plays | `Title — Artist` and a note; the title alone if there is no artist; cut to 30 characters with `…` |
| it is paused | the same with a pause sign, for one minute; after that it goes from the bar |
| nothing plays, or the session has no title | no segment |
| the pointer rests on it | the whole title and artist in a tooltip |
| a click | opens a small "Now Playing" panel (a page of the Control Center, `Page::Media`) with the title, the artist and the buttons for previous, play/pause and next; Esc or a click elsewhere closes it |

Only the main bar has it, as with the other status icons. Turn it off in Settings > Menu Bar >
Now playing, or with `now_playing = false` under `[menubar]`; the thread that looks for the
song is stopped then, not just hidden.

## How it works

| Part | Contents |
|---|---|
| `system\media.rs: Watch` | a thread in the multithreaded apartment that asks Windows for the current session every two seconds and posts a notice only when what it shows has changed; `shown` decides what counts (title, paused for under a minute). The latest answer is kept for the bar to read |
| `app\menubar\mod.rs` | the segment (`Id::Media`), its label (`now_playing_label`, tested), the tooltip, the click, and starting and stopping the watch with the setting |

The log says `now playing: shown` and `now playing: hidden` when it comes and goes, never what
the song is.

## Verification

`cargo test` (what counts as shown, the label and its cut), clippy, and by hand on a real
screen: a silent sound file opened in Media Player showed its name with the note within a few
seconds and the log said `shown`; closing the player took it away within six seconds
(`hidden`). Looked at in a screenshot of the bar.

## Not done

- Not tried with Spotify or a browser, only with Media Player (all use the same session). The click and the panel were tried once with a real click, with the song playing.
- No scrolling text for a
  long title; no album picture; no `e2e` script (it would need a player to start).
- Every two seconds it asks Windows, instead of listening for its events. It costs next to
  nothing, but a change shows up to two seconds late.
- With several players open, it follows the one Windows calls current.
