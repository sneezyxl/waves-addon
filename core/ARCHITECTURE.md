# How core works

A map of everything in `core/`: what each part does, how a message travels from Spotify to the screen and back, and which file to open. Every file name links to the file or folder on GitHub. For setup and build commands see [core/README.md](README.md). For what people see and press, see the [player guide](rust/README.md).

## What's in this folder

Click a name to open it.

| Path | What it is |
| --- | --- |
| [core/](./) | Everything Jose owns. Nothing here is edited by ui/ PRs. |
| ├─ [README.md](README.md) | Setup, build commands and desktop checks |
| ├─ [ARCHITECTURE.md](ARCHITECTURE.md) | This guide |
| ├─ [ci.ps1](ci.ps1) | Runs tests, build and smoke test (what CI runs) |
| └─ [rust/](rust/) | The Windows app |
| &nbsp;&nbsp;&nbsp;├─ [README.md](rust/README.md) | Player guide that ships in the zip (shortcuts, features) |
| &nbsp;&nbsp;&nbsp;├─ [Cargo.toml](rust/Cargo.toml) | Dependencies and release size settings |
| &nbsp;&nbsp;&nbsp;├─ [build.rs](rust/build.rs) | Draws the app icon and embeds version info and the manifest at build time |
| &nbsp;&nbsp;&nbsp;├─ [smoke.ps1](rust/smoke.ps1) | Launches the real exe and measures memory |
| &nbsp;&nbsp;&nbsp;└─ [src/](rust/src/) | Source code |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [main.rs](rust/src/main.rs) | Event loop, the hub that everything reports to |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [page.rs](rust/src/page.rs) | Builds the WebView page from ui/ plus host files |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [worker.rs](rust/src/worker.rs) | Playback polling thread |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [media.rs](rust/src/media.rs) | Windows media controls: track, clock, play/pause/seek |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [audio.rs](rust/src/audio.rs) | Spotify's volume slider |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [spotify_lyrics.rs](rust/src/spotify_lyrics.rs) | Reads Spotify's own lyrics page |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [lyrics.rs](rust/src/lyrics.rs) | LRCLIB lyrics fallback |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [search.rs](rust/src/search.rs) | Search and play inside Spotify |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [shelf.rs](rust/src/shelf.rs) | Browse, Liked Songs and Playlists lists, read from Spotify |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [park.rs](rust/src/park.rs) | Keeps a minimized Spotify awake, invisible and off-screen |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [dock.rs](rust/src/dock.rs) | Docking to corners and edges, and the outline that hugs them |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [spots.rs](rust/src/spots.rs) | A learned spot for each app, with a song count as its confidence |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [native.rs](rust/src/native.rs) | Window shape, glass, title bar, shortcuts, spotify: links |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [size.rs](rust/src/size.rs) | Window size and resizing |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [update.rs](rust/src/update.rs) | Waves Dev in-app updates from the newest main build |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [host.js](rust/src/host.js) | Core's script inside the page |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;├─ [host.css](rust/src/host.css) | Core's window-only styles |
| &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;└─ [layout-smoke.js](rust/src/layout-smoke.js) | Layout check run during the smoke test |

## The big picture

Waves is one Rust program. It opens a borderless, always-on-top window, puts a WebView2 page inside it, and runs a few background threads that talk to Windows and to the Spotify Desktop app. The page is built from rdzaugie's files in [ui/](../ui/) plus a small core layer ([host.js](rust/src/host.js) and [host.css](rust/src/host.css)) that connects the buttons to the Rust side.

```mermaid
flowchart LR
    subgraph Windows
        SMTC["Windows media controls (SMTC)"]
        SP["Spotify Desktop app<br/>(UI Automation)"]
        KEYS["Global shortcuts"]
    end
    LRC["lrclib.net (HTTPS)"]

    subgraph core["core/rust/src"]
        W["worker.rs + media.rs<br/>track, clock, play/pause/seek"]
        A["audio.rs<br/>Spotify volume slider"]
        SL["spotify_lyrics.rs<br/>Spotify's lyrics page"]
        L["lyrics.rs<br/>LRCLIB fallback"]
        S["search.rs<br/>search and play"]
        N["native.rs + size.rs<br/>window, glass, resize, hotkeys"]
        M["main.rs<br/>event loop (the hub)"]
        P["page.rs<br/>builds the WebView page"]
    end

    subgraph page["WebView2 page"]
        H["host.js + host.css (core)"]
        UI["ui/index.html, player.js, player.css (ui)"]
    end

    SMTC <--> W
    SP <--> A
    SP --> SL
    SP <--> S
    LRC --> L
    KEYS --> N
    W & A & SL & L & S & N --> M
    M -- "deliver(event) and other calls" --> H
    H -- "ipc.postMessage(text)" --> M
    P --> page
    H <--> UI
```

The rule that holds it together: **only [main.rs](rust/src/main.rs) touches the window and the page.** Every background thread sends an `Action` to the main event loop through a tao `EventLoopProxy`, and the event loop decides what to run in the page. The page talks back with plain text messages through `window.ipc.postMessage`.

## Message flow in one paragraph

A thread finishes some work (new song, new volume level, search results) and sends an `Action` to [main.rs](rust/src/main.rs). The event loop checks that the message belongs to the current page (the `epoch` number goes up every time the page is rebuilt, so late results from an old page are dropped), then calls a JavaScript function in the page, such as `deliver({...})`, `setSpotifyVolume(42)` or `searchResults({...})`. When someone presses a button, [host.js](rust/src/host.js) or [player.js](../ui/player.js) sends a text message like `volume:42`, `find:daft punk` or `{"type":"player_seek",...}`. [page.rs](rust/src/page.rs) turns that into `Action::Page`, and the big `match` in `main.rs` routes it to the right thread.

## The parts

### Event loop and window: the hub
- **[main.rs](rust/src/main.rs)** creates the window, starts every thread, and holds the `Host` state: the WebView, the current track, the playback clock, lyrics state and layout. All page messages are routed in one `match` near the middle of `main()`. Hiding with Ctrl+Alt+H destroys the WebView to free memory, and showing it again builds a fresh page (`Host::show` / `Host::sleep`).
- **[page.rs](rust/src/page.rs)** builds the page at compile time. It takes [ui/index.html](../ui/index.html), inlines [ui/player.css](../ui/player.css) + [host.css](rust/src/host.css) and [ui/player.js](../ui/player.js) + [host.js](rust/src/host.js) (in place of `preview.js`), adds a strict Content Security Policy and the waiting screen, and wires the IPC handler.

### Media: track, clock and transport (SMTC)
- **[worker.rs](rust/src/worker.rs)** is the playback thread. It polls once a second while the player is visible (faster right after a command, slower while waiting for Spotify) and stops when hidden.
- **[media.rs](rust/src/media.rs)** reads Windows' media sessions, picks the one Spotify session, and turns it into contract events: `track_updated` (with album art as a data URL) and `timeline_tick`. It also runs play/pause, next, previous, seek, shuffle and repeat, and reports which controls Spotify allows (`setControls`).

### Volume
- **[audio.rs](rust/src/audio.rs)** finds Spotify's own volume slider through UI Automation and reads or sets it, so Waves and Spotify always show the same level. A drag sends many levels; the thread skips to the newest one so Spotify follows the thumb (PR 30). The page side (gliding, mute) is in [host.js](rust/src/host.js) (`setSpotifyVolume`, `glideVolume`).

### Lyrics: two sources
1. **Spotify mirror, first choice. [spotify_lyrics.rs](rust/src/spotify_lyrics.rs).** When lyrics open, a thread opens Spotify's lyrics page once and reads the lines plus the line Spotify highlights. Spotify gives no timestamps, so `Timing` in the same file records the playback position each time the highlight moves and turns that into normal `lyrics_updated` events. Closing lyrics in Spotify closes them in Waves. Needs Spotify open and not minimized.
2. **LRCLIB, fallback. [lyrics.rs](rust/src/lyrics.rs).** When Spotify can't provide lyrics, **Load synced lyrics** sends title, artist, album and duration to `lrclib.net` over HTTPS, parses the LRC timestamps and sends `lyrics_updated`. While the Spotify mirror is active, LRCLIB results are ignored.

The page side (asking permission, switching sources, showing the reason) is `wantSpotify` and `window.spotifyLyrics` in [host.js](rust/src/host.js).

### Search through the Spotify app
- **[search.rs](rust/src/search.rs)** has no Spotify login. It types the term into Spotify Desktop's own search box through UI Automation, reads the results page back, and presses Spotify's own Play button when you pick a result. If the button can't be reached it opens the item in Spotify instead. Every step hands keyboard focus back to the window that had it (the `Focus` guard). Only the newest search runs; plays are never dropped. Results keep Spotify's own sections in its order (Top result, Songs, "Featuring X", Albums...): each result takes the name of the nearest named group around it, and cards are read from ids like `card-title-spotify:playlist:<id>-0`. Spotify's filter chips (All, Songs, Playlists...) come along as `filters`; `filter:<id>` presses one and reads the new page.
- **[native.rs](rust/src/native.rs)** `open_spotify` handles the Open, Liked Songs and Playlists buttons with `spotify:` links.
- The search panel in the page is in [host.js](rust/src/host.js) (`find:`, `play:`, `window.searchResults`).
- **[park.rs](rust/src/park.rs)** (experimental): a minimized Spotify freezes its page, so search, the lists and Spotify's lyrics call `park::awake` first. It restores Spotify without focus, see-through (layered alpha 0) and off-screen, and keeps it that way while Waves runs, also after later minimizes. Spotify comes back where it was when the person brings it to the front for 250 ms while Waves isn't driving it (`park::touch`, called by `Focus`). On exit Spotify goes back to minimized. The saved placement is in `%APPDATA%\Waves\park.json`; a `Waves.exe --park-guard <pid>` copy and the next start undo a park left by a crash. Research: [docs/research/spotify-minimized.md](../docs/research/spotify-minimized.md).

- **[shelf.rs](rust/src/shelf.rs)** fills the Browse, Liked Songs and Playlists buttons under the search box with lists inside Waves (four rows at a time, scroll for more). Playlists come from Spotify's Your Library sidebar (row ids like `listrow-title-spotify:playlist:<id>`), so listing them doesn't change Spotify's page. Liked Songs opens that page in Spotify and reads its track grid; Browse presses Spotify's Browse button and lists the category cards, then a category's playlists. Spotify only renders rows near its scroll spot, so "more" pages Spotify's own list down and reads the new rows. Picking a song plays it inside Liked Songs (the rest keeps playing from there). Runs on the search worker with the same `Focus` guard. Playlists and albums (from Playlists, a Browse category or search) open into their own song list (view `tracks`); artists start playing and open their page (view `artist`: Popular, Discography, Fans also like..., read with search.rs's section reader; Popular rows have no track link, so the title comes from their "Play <song> by <artist>" button), whose albums and artists open further in turn. Both have Back, which presses Spotify's Go back, and a Play-all row that presses Spotify's big Play button. Page messages: `shelf:liked|lists|browse|more|back|genre:<id>|open:<i>:<id>|found:<i>:<id>`, `pick:<i>:<id>` (`pick:0:*` plays the open list); reply `window.shelfItems({view,title,kind,parent,from,done,items,error})`.

### Window, glass and resizing
- **[native.rs](rust/src/native.rs)** holds the Windows-only pieces: single instance, the window region (`shape`, per-corner radii matched in [host.css](rust/src/host.css)), snapping while dragging (`watch_placement`), hiding the classic title bar, the glass blur behind the window (`backdrop`), global shortcuts (`hotkeys`) and `spotify:` links.
- **[size.rs](rust/src/size.rs)** decides the window size. Height follows the page content (`height:` messages from host.js); width and extra lyrics height are the person's choice by dragging an edge, saved to `%APPDATA%\Waves\window.json`. The saved size is a preference in CSS px: `Layout::frame` turns it into physical pixels at the target monitor's own DPI (`native::scale_at`) and `dock::fit` cuts it to that monitor's work area, so Waves never runs off screen or under the taskbar, while the preference itself is kept for a bigger screen.
- **[motion.rs](rust/src/motion.rs)** is the container's motion: closed-form damped springs (no physics engine) for gliding into a dock or an app's spot (`DOCK`) and for the elastic stretch when a panel opens or closes (`RESIZE`). A throw's release speed (`velocity`, from the positions `native.rs` records during a drag) picks the slot it would coast to (`projected`) and carries into the glide. Waves can overshoot its slot a little but never past a screen edge. Reduced motion jumps straight to the end.
- **[dock.rs](rust/src/dock.rs)** keeps where Waves is docked as an anchor (corner, edge, edge middle or a spot along the free room) in `%APPDATA%\Waves\dock.json`, so it stays put when its height, the DPI, the resolution or the taskbar changes. It also picks the corner radii: square against the screen, 28px open corner in a corner, 16px on an edge, 8px floating or with glass. host.js `setDock` animates the page outline to match. A floating Waves keeps the gap to its nearer screen edges (`Axis::Gap`), so opening lyrics or widening it grows toward the open space and closing them returns it to the same spot. `setDock`'s fourth argument (`html[data-grow]`, e.g. `nw` for up and left) tells the player UI which way it has room to open panels.

### host.js and host.css: core's layer inside the page
- **[host.js](rust/src/host.js)** replaces `ui/preview.js` in the real app. It measures the page and asks for a window size, starts drags and edge resizes, runs the search panel, volume slider, lyrics source switching, title scrolling, glass toggle and the Quit button, and defines the functions Rust calls (`deliver`, `notify`, `setControls`, `setSpotifyVolume`, `searchResults`, `spotifyLyrics`, `lyricError`, `resumeLyrics`, `refocusSearch`).
- **[host.css](rust/src/host.css)** holds layout fixes that only matter inside the native window (box sizing, rounded corners, drag cursor). Visual design stays in [ui/player.css](../ui/player.css).

### Tests and builds
- **[ci.ps1](ci.ps1)** runs `cargo test`, a debug build, then **[smoke.ps1](rust/smoke.ps1)**, which launches `waves.exe --smoke`, runs **[layout-smoke.js](rust/src/layout-smoke.js)** inside the real page, and checks memory over four hide/restore cycles.
- **[build.rs](rust/build.rs)** draws the app icon and embeds the version info and Windows manifest at build time. Dependencies are in **[Cargo.toml](rust/Cargo.toml)**.
- The Windows release zip is built by [.github/workflows/windows.yml](../.github/workflows/windows.yml).

## The bridge to ui/

[docs/CONTRACT.md](../docs/CONTRACT.md) is the shared agreement between core and ui. Core sends its JSON events (`track_updated`, `timeline_tick`, `lyrics_updated`) into the page through `deliver(event)`, and [ui/player.js](../ui/player.js) sends player commands (`player_toggle_play`, `player_next`, `player_prev`, `player_seek`) back as JSON. Those shapes are checked by tests in `main.rs` and `media.rs`, and changing them needs both owners' approval in a separate PR.

Everything else (volume, search, lyrics source, resizing, glass) is a plain text message between [host.js](rust/src/host.js) and `main.rs`, so it stays inside core and doesn't touch the contract.

| Page sends | What core does |
| --- | --- |
| `ready` | Shows the window and starts media polling |
| JSON `player_*` command | Play/pause, next, previous, seek through SMTC |
| `shuffle`, `repeat` | Toggles them in Spotify |
| `volume?`, `volume:<0-100>` | Reads or sets Spotify's volume slider |
| `lyrics`, `lyrics:on`, `lyrics:off` | LRCLIB lookup, remembers whether lyrics are open |
| `spotify-lyrics:on` / `off` | Starts or stops reading Spotify's lyrics page |
| `find:<term>`, `play:<i>:<id>` | Searches Spotify, plays a result |
| `spotify:<target>` | Opens Spotify at search, home, Liked Songs or library |
| `backdrop:blur` / `none` | Turns the glass blur on or off |
| `drag`, `resize:<edge>`, `height:<px>:<0/1>` | Moves, resizes and fits the window |
| `close` | Saves the size and quits |

## Performance, size and memory

Numbers from the [Windows build on main](https://github.com/sneezyxl/waves-addon/actions/runs/50102440735) (after the resize PR) and the release downloads. The GitHub Windows machine has no Spotify, so these are the player with test data, not a live song.

| What | Now | How it's kept small |
| --- | --- | --- |
| Download | About 400 KB zipped ([v0.1.0-alpha.2](https://github.com/sneezyxl/waves-addon/releases/tag/v0.1.0-alpha.2)) | Release builds optimize for size and strip symbols ([Cargo.toml](rust/Cargo.toml)); the page is compiled into the exe; Windows supplies WebView2 |
| Memory, player showing | About 96 to 103 MB private memory for Waves plus its WebView2 processes (7 processes), of which Waves itself is about 4 MB | One small page, cover art capped at 2 MiB, unchanged covers skipped |
| Memory, hidden (Ctrl+Alt+H) | About 4 MB, 1 process | Hiding destroys the WebView entirely (`Host::sleep` in [main.rs](rust/src/main.rs)) |
| Leaks | Over four hide/show cycles the hidden baseline rose 3.9 to 4.5 MB and handles stayed flat (282 to 284) | Checked every build by [smoke.ps1](rust/smoke.ps1) |
| CPU | Not measured yet | Media polls once a second only while visible; volume, lyrics and search threads sleep until asked; Spotify lyrics poll every 250 ms only while that pane is open |

The project's targets in [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md#measurement) are under 120 MB total memory and under 1% CPU while active, so memory is inside the target. CPU and the effect on a game's frame time still need a measurement on a real PC with Spotify playing. To check memory yourself, follow "Check memory during playback" in [README.md](README.md#check-memory-during-playback).

## What's new (Dec 17)

- **Search inside Spotify, no login:** [PR 26](https://github.com/sneezyxl/waves-addon/pull/26), fixes in [PR 27](https://github.com/sneezyxl/waves-addon/pull/27). See [search.rs](rust/src/search.rs).
- **Spotify's own lyrics in the Waves design, with line timing from the highlight:** [PR 29](https://github.com/sneezyxl/waves-addon/pull/29). See [spotify_lyrics.rs](rust/src/spotify_lyrics.rs).
- **Smooth volume that drives Spotify's real slider, smooth mute:** [PR 30](https://github.com/sneezyxl/waves-addon/pull/30), [PR 32](https://github.com/sneezyxl/waves-addon/pull/32). See [audio.rs](rust/src/audio.rs).
- **Glass blur and rounded corners:** [PR 31](https://github.com/sneezyxl/waves-addon/pull/31), [PR 35](https://github.com/sneezyxl/waves-addon/pull/35), [PR 37](https://github.com/sneezyxl/waves-addon/pull/37). See `backdrop` and `round` in [native.rs](rust/src/native.rs).
- **Dock and hug:** near a corner, edge or edge middle, Waves previews the docked outline, then glides into the slot when let go (Alt skips it). See [dock.rs](rust/src/dock.rs).
- **A spot for each app:** [spots.rs](rust/src/spots.rs) remembers where Waves sits while each app is in front, how wide it is and whether lyrics are open, and counts songs that play there without a move. Apps are filed under a fingerprint of the exe name (`spots::key`) in `%APPDATA%\Waves\spots.json`. After 12 listened songs (about an album; see "Smarter app spots" below) the spot is trusted, and Waves restores that width and lyrics state and glides there whenever that app comes to the front. `watch_front` in [native.rs](rust/src/native.rs) reads the front app every 1.5 s with limited process access.
- **Morph polish:** a short press-and-release pulse when Waves lands in a dock (`dockLanded` in host.js) and the banner's title and artist run as a looping news ticker.
- **Fluid layouts:** host.js sets `html[data-layout]` from the window width (compact under 360px, card, wide from 520px, banner from 720px) and [host.css](rust/src/host.css) reshapes the player. The banner is a one-line ticker strip the window shrinks to; width can now stretch up to the screen.
- **Resize by dragging the edges:** [PR 34](https://github.com/sneezyxl/waves-addon/pull/34). See [size.rs](rust/src/size.rs).
- **Long titles scroll instead of being cut off:** [PR 39](https://github.com/sneezyxl/waves-addon/pull/39). See `fitTitles` in [host.js](rust/src/host.js).
- **Version info and a Windows manifest in Waves.exe**, to look less suspicious to antivirus: [PR 42](https://github.com/sneezyxl/waves-addon/pull/42). See [build.rs](rust/build.rs).
- **Screen-aware sizing (Dec 20):** every size Waves takes, including a glide to an app's spot on another monitor and a drag onto a smaller screen, is fitted to the destination work area at that monitor's DPI before it moves, and glides change size on the way instead of jumping at the end. See `dock::fit`, `dock::glide_rect` and `Layout::frame` in [size.rs](rust/src/size.rs).
- **Grow toward open space (Dec 20):** docked or floating, Waves keeps the edges nearest the screen in place and grows the other way, and the page gets `html[data-grow]` for rdzaugie's layouts. Older proportional anchors still load. See `Axis::Gap` and `Dock::grows` in [dock.rs](rust/src/dock.rs).
- **Spring motion (Dec 20):** glides and panel resizing use springs with gentle settling instead of a fixed 150 ms curve, and a quick flick toward a corner or edge docks there, carrying the throw into the glide (Alt still skips docking). See [motion.rs](rust/src/motion.rs).
- **Idle and hover (Dec 20):** after 10 s with no pointer, keyboard focus, open panel or lyrics, host.js sets `html[data-state=idle]` and Waves springs down to the artwork tile with a thin progress line (`--waves-progress`). Resting the pointer on it for 150 ms, a key press or a new song (5 s peek) brings the player back, anchored to its dock. Banner and the person's own artwork tile are left alone. `window.setIdleMode(false)` turns it off for a future settings toggle. See host.js "Idle and hover" and `Layout::spring_from` in [size.rs](rust/src/size.rs).
- **Smarter app spots (Dec 20):** a small nudge keeps the same place and its count (`spots::same_place`), each app remembers up to 3 places so moving back resumes the old count, moving away drops a trusted place just below trust instead of to zero, songs skipped in under 30 s don't count, and trust comes after 12 songs instead of 24. Older spots.json files still load; extra places are stored under `alts`. See [spots.rs](rust/src/spots.rs).
- **Smooth edge resizing (Dec 20):** the player gets taller as it gets wider (the artwork scales with width), but the window height used to stay put until the drag ended, so the controls spilled past the bottom edge and then jumped. `native::set_height_rule` + `WM_SIZING` now keep the height following the content during the drag (side drags pin it to the content; top/bottom drags keep their range), and the title size is fluid instead of stepping at 360/520 px. See `Layout::height_rule` in [size.rs](rust/src/size.rs).
- **Micro mode gestures (Dec 20):** on the artwork tile, hold 0.35 s then swipe: up play/pause, right next, left previous (down is reserved for like). A quick drag still moves Waves. The wheel sets Spotify's volume, Space/Left/Right work with the keyboard, and `html[data-gesture]` shows the choice (the in-tile compass was replaced by the dial below). With click-through on, the tile takes the mouse only while the pointer is over it (checked every 60 ms while both are on), so clicks elsewhere keep reaching the game. See host.js "Micro mode gestures" and `cursor_over` in [native.rs](rust/src/native.rs).
- **Like from Waves (Dec 20):** swipe down on the artwork tile (or L) likes the playing song through Spotify Desktop's own "Add to Liked Songs" button, found only inside Spotify's now-playing widget that names the same song; a saved song is left alone and Waves never un-likes. Runs on the search worker. See [like.rs](rust/src/like.rs).
- **Micro mode dial (Dec 20):** holding the tile now opens a ring of actions outside it, in a separate see-through, click-through window that never takes focus ([dial.rs](rust/src/dial.rs)). The actions come from one list in host.js (`dialActions`: icon, label, what it runs), so adding or removing one is a one-line change; the ring spaces any number (up to 12). Near a screen edge or corner the ring keeps to the side with room and moves further out if it needs to. The swipe picks the nearest action by angle. The dial window (one extra WebView page) is made when the tile is pressed and freed after 60 s unused, so it costs no memory otherwise. Like notices are now short ("Liked") so they fit the tile.
- **Album art only (Dec 20):** some Spotify builds give Windows the cover with a logo strip under the art (seen on Windows 10, not 11). Covers are shown square and aligned to the top, so the strip is left out and the tile shows the same album art on both.
- **Dial aim (Dec 20):** while the tile is held, the actions nearest the swipe's direction grow slightly, and once one is lit it grows and the rest dim (Jose asked to drop the guide line). Every dial icon is one solid SVG path on a 24 px grid drawn at the same size; play, next and previous reuse the player's own icons, so play/pause shows what pressing it does now. The lit action holds until the swipe is 10° nearer another or pulled back toward the tile, and letting go runs exactly what is lit. Pointer moves go to the dial at most once a frame (`dial:aim`).
- **Nothing hangs out of the window (Dec 20):** the page's height measurement now includes parts placed outside the player's box, like the banner's timeline, so opening the volume row in the banner no longer pushes the timeline past the bottom. A width sweep (320-1100 px, volume row open and closed) shows nothing outside the window.
- **Waves Dev updates (Dec 20):** [update.rs](rust/src/update.rs) checks the public `dev` prerelease at launch and every 3 h, downloads a newer main build next to the player, verifies its SHA-256 from `build.json` (Windows BCrypt), and offers **Restart / Later** in a bar from host.js. Restart swaps the files, hands over the single-instance mutex, and exits only after the new player signals ready (`WAVES_DEV_READY`); otherwise the files go back and that build is skipped. Settings has the build, an automatic-updates checkbox, Check now and Go back a build (press twice to confirm). [build.rs](rust/build.rs) bakes in the Actions commit and its time; local builds never update. On by default only for `Waves-Dev*.exe`. Replaces the PowerShell launcher from PR 81.
- **Still open:** the draft proposal for word and syllable lyric timing in the contract, [PR 36](https://github.com/sneezyxl/waves-addon/pull/36), which needs both owners.
