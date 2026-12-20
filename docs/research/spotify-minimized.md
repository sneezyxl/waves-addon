# Waves: searching Spotify while it’s minimized

Updated 2026-12-20. Research only. Both owners still need to review the approach. No changes to the Windows player.

## Summary

On the tested PC, a pending search loaded only after Spotify was restored. Off-screen search worked. We have not established whether an invisible Spotify keeps updating its lyric highlight.

- **The problem.** Waves searches by typing into the signed-in Spotify Desktop app and reading its results through Windows accessibility (UI Automation). When Spotify is minimized, Spotify’s page freezes, so nothing loads. Today Waves just says “Spotify is minimized” and lyrics fall back to LRCLIB.
- **The ideas.** Either wake Spotify invisibly for each search (idea 1), or never let it truly minimize and park it invisibly instead (idea 2).
- **Recommendation.** Test temporary parking first. Keep the feature off by default and keep the current minimized behavior until the tests below pass. An interruption, invisible stranded window or stolen game input blocks adoption.

The only other way is Spotify’s official SDK and Web API. It would mean a login, Premium and a 5-user cap, and it would break the no-login Waves design. That’s why the goal is a workaround inside Windows, not the official route.

## What tests on Jose’s PC showed

These results come from tests on Jose’s Windows 10 PC with Spotify 1.3.8.

| Spotify window state | Search | Reading lyrics | Live picture of Spotify |
| --- | --- | --- | --- |
| Visible | Works | Works | Works |
| Covered by another window (WoW) | Works | Works | Works |
| Moved off-screen | Works | Not tested | Works |
| Minimized | No results until restored | Not used, falls back to LRCLIB | Not tested |
| Closed with X | Spotify quits, nothing works | Same | Same |

- Every search briefly gives Spotify keyboard focus (20 to 75 ms), even when it’s off-screen. Waves hands focus straight back. Neither idea below changes that.
- Reading lyrics never takes focus.
- Search moves Spotify’s own window to its search page, which closes Spotify’s lyrics page. Both features share one Spotify page.

## Idea 1: wake Spotify invisibly for each search

Waves leaves Spotify minimized and only wakes it, out of sight, for the moment a search runs.

1. Make Spotify’s window fully see-through. Windows lets one app set another app’s window transparency.
2. Un-minimize it without giving it focus, then move it off-screen.
3. Run the search exactly as today.
4. Minimize Spotify again and remove the see-through setting.

- **Potential benefit.** Spotify remains minimized between searches.
- **Unknown:** how long Spotify’s page takes to wake up (guess: a few hundred ms per search), and whether the taskbar button flickers.
- **Limits:** it only helps search. Spotify’s lyrics need Spotify awake the whole time, so lyrics would still fall back to LRCLIB when minimized.
- The Wake trial below tests a single search. It has not been run against Spotify.

## Idea 2: park Spotify instead of minimizing (candidate for testing)

Waves notices when Spotify gets minimized and parks it instead: awake, invisible and off-screen. To the user it looks minimized.

1. Windows can tell Waves the instant any window starts to minimize (a standard event hook, no injecting into Spotify).
2. Waves undoes that minimize without giving Spotify focus, makes Spotify see-through, and moves it off-screen.
3. When the user clicks Spotify in the taskbar, Spotify becomes the active window. Waves sees that and brings it back to its old spot, fully visible.
4. When Waves closes, it puts Spotify back on screen so nothing is left stuck invisible.

- **Potential benefit.** Parking could allow background search and continuous access to Spotify lyrics. Searching still navigates away from lyrics.
- **Risks.** Taskbar activation, Win+D and Alt+Tab may behave differently. A crash must trigger recovery independently of restarting Waves. A separate guard can recover from a worker crash, but killing both processes or hanging a window API can still strand the window.
- **Opt-in:** this changes how Spotify’s window behaves, so it should be a setting the user turns on, like “Keep Spotify ready in the background.”

## Routes ruled out

| Route | Why not |
| --- | --- |
| Spotify Web API (login) | Needs a Spotify login and Premium, and an app is capped at 5 users. Jose rejected it. |
| Windows “cloaking” (the way Windows hides windows on other virtual desktops) | Windows only lets an app cloak its own windows. Another app gets “access denied” ([report](https://kiwix.lema.org/stackoverflow.com_en_all_2023-11/questions/55273112/dwmsetwindowattribute-does-not-work-with-dwmwa-cloak)). |
| `spotify:search:` link | Opens the search in Spotify, but restores Spotify and brings it to the front. Results still have to be read the same way. |
| Spotify’s old local helper | Spotify removed its local web helper years ago. The local Spotify Connect endpoint only handles device info and sign-in hand-off, not search. |
| Windows media controls (SMTC) | Only give now-playing info and play, pause and skip. No search or lyrics. |
| Spotify debug mode (`--remote-debugging-port`, [Spicetify’s flag list](https://spicetify.app/docs/development/spotify-cli-flags)) | Would let Waves call Spotify’s own search directly, even when minimized and without taking focus. But Spotify has to be restarted with the flag, and it opens a local door any program on the PC could use to take over the Spotify account. Spotify can also remove it. |
| Injecting code into Spotify (Spicetify-style mods) | Changes Spotify itself, which is against Spotify’s terms, breaks on updates, and looks like malware to antivirus. Defender already flagged Waves once. |

## What Windows exposes for minimized apps

Nothing on the Windows side keeps a minimized Spotify searchable. A minimized app has stopped drawing, and Windows only holds on to what it last showed. Nothing here is forbidden to Waves, but none of it helps with search.

| Windows feature | What Waves can get from it while Spotify is minimized |
| --- | --- |
| Taskbar thumbnail and hover preview | A frozen snapshot of Spotify from the moment it was minimized. Only Spotify can supply a fresh one. |
| Thumbnail buttons under the hover preview (back, play, next) | They keep working while minimized because they message Spotify’s player directly. Waves can press them too. Back, play and next add nothing new, but the like/unlike button would give Waves a working like button. No search button exists. |
| Window title | The current song (“Artist - Song”). Waves already gets this from Windows media controls. |
| Accessibility tree (UI Automation) | Still readable, but it’s a frozen page. Typed searches wait until Spotify is restored, and the lyrics highlight stops moving. |
| Screen capture (Windows Graphics Capture, live thumbnails) | Windows can’t capture a minimized window, so there’s nothing live to read. |
| Per-app volume mixer | Works while minimized. Waves already uses it. |

What is off-limits is reaching inside Spotify: injecting code into its process, or changing its files. That’s technically possible, but Windows security tools treat it as malware behavior, and it goes against Spotify’s terms. Everything in ideas 1 and 2 uses normal, documented Windows calls from outside Spotify.

## Requirements both ideas must meet

Waves must never get in the way of someone using Spotify. Hiding and showing Spotify has to look exactly like a normal minimize and restore.

- **Never takes over.** If the user is in Spotify, or opens it while Waves is working, Waves stops at once and leaves Spotify alone. It doesn’t type into a search box the user is using, and it doesn’t change the page they’re on.
- **No visible hiccups.** No flash of Spotify on screen, no flicker, no tearing, no half-drawn window, and no taskbar button blinking or changing state.
- **Feels natural.** Clicking Spotify in the taskbar brings it back where and how it was, with the normal restore animation, at the same size, maximized or not, and on the same monitor.
- **Always recoverable.** Restore the saved position and window state on exit, timeout and process death. Test the guard being killed separately. Restarting Waves cannot be the only recovery path.
- **Spotify’s own behavior stays the same.** Playback, hover buttons, likes, and closing with X all keep working.

## Running the isolated trials

Run [spotify-wake-probe.ps1](spotify-wake-probe.ps1) from this folder in Windows PowerShell 5.1 on x64 Windows with the .NET Framework compiler. It builds [WakeProbe.cs](WakeProbe.cs) under the ignored local build directory. No installation or Waves code change is needed.

**Default self-test.** Run `./spotify-wake-probe.ps1` without arguments. It uses a disposable minimized form and a dummy worker. It never looks for Spotify. The fixture verifies zero alpha and off-screen placement before checking the restored normal bounds, minimized state and removal of the temporary layered style. Saved placement goes back through [SetWindowPlacement](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-windowplacement) so workspace coordinates stay in their original coordinate system.

| Local test on 2026-12-20 | Result |
| --- | --- |
| Normal completion | Passed |
| Dummy worker forcibly terminated after parking | Passed |
| Worker timeout | Passed |
| Cancellation signal | Passed |
| Result classification for timeout, empty, interrupted and matching results | Passed with synthetic inputs |
| Spotify, game focus, multi-monitor restore, guardian death | Untested |

**Live trials are opt-in.** Use a test desktop without a game or other active work. Start with one Spotify window in normal size and minimize it yourself. Avoid maximized and already transparent windows. Keep the foreground application unchanged. Do not run two trials together. The guard changes the Spotify window and can fail. If the guard itself dies or hangs, Spotify may remain invisible. Close and reopen Spotify from its tray menu if needed. The old blind repair switch was removed because it could not recover the original coordinates or transparency.

1. Run `./spotify-wake-probe.ps1 -Mode Park` with Spotify lyrics already open. This holds the window off-screen for six seconds without typing. Check whether the active line advances across a known transition and confirm the source is Spotify rather than LRCLIB. A completed hold proves only that the trial ran. CPU time and private-byte delta cover the window owner process only. Compare repeated runs with a minimized baseline and measure the entire process tree before making performance claims.
2. For search, start with an empty, unfocused English search box. Run `./spotify-wake-probe.ps1 -Mode Baseline -Term "daft punk"` while minimized. Reset Spotify manually between trials. Try `-Mode Wake` with a fresh term. These commands change the search page and may submit the term to Spotify, including after manual restore. They do not restore page history. Do not use private search terms.
3. Record exit status and output. Exit 0 means a completed hold, passed self-test or matching results. Exit 1 indicates an interrupted or unsuccessful trial. Exit 2 indicates a probe error. The wrapper raises on nonzero exits. A search requires a new matching results group and at least one recognized Spotify media link. An empty group and a timeout are distinct outcomes. The probe does not verify relevance or play a result.

The independent guard stores placement in memory before changing the window. It monitors the worker, foreground, window owner and a deadline. A foreground change aborts the trial. If Spotify has focus at cleanup it stays visible. The probe never forces focus back. Focus is sampled at a requested 5 ms interval, so short switches can be missed and a UI Automation call already in flight cannot be recalled. Treat any observed input interference as a failure. Verify restoration with the original taskbar and monitor tests before considering a persistent parking mode.

## Test plan for both ideas

Test each idea on Jose’s PC with a throwaway test build before any Waves code. Record a screen video of each run so tearing or flashing can be checked frame by frame.

| Test | Idea 1: wake for search | Idea 2: park |
| --- | --- | --- |
| Search while Spotify is minimized | Results load? Extra wait in ms? | Results load? Same speed as visible? |
| Watch the screen and taskbar during a search | Any flash, flicker or taskbar change? | Any flash, flicker or taskbar change? |
| Minimize Spotify with its own button, Win+D and the taskbar | Not affected | Looks like a normal minimize? |
| Click Spotify in the taskbar to restore | Normal restore? | Comes back in the right place with the normal animation, first click? |
| Alt+Tab and the taskbar hover preview | Normal? | Preview looks right, Alt+Tab brings it back? |
| Maximized Spotify, two monitors, 125% scaling | Returns to the same state? | Returns to the same state? |
| User opens Spotify in the middle of a search | Waves backs off, no stray text in Spotify’s box? | Waves backs off, no stray text? |
| Hover buttons (play, next, like) while hidden | Still work? | Still work? |
| Spotify lyrics while hidden | Not covered (falls back to LRCLIB) | Lyrics highlight keeps moving? |
| Kill Waves while Spotify is hidden | Spotify comes back? | Spotify comes back? |
| Playing WoW fullscreen with Waves on top | Game keeps focus? | Game keeps focus? |
| Focus taken per search | Count and ms | Count and ms |

Pass means no visible difference from a normal minimize, and Waves never touches Spotify while the user is using it.

## Proposed behavior for owner review

- [ ] Keep parking experimental until it passes every acceptance test, including taskbar restoration and crash recovery.
- [ ] Default to off. Offer "Keep Spotify ready in the background" only after both owners agree.
- [ ] Compare the additional delay and CPU cost with wake-on-search before choosing a default strategy.
- [ ] Show a short explanation in settings and a visible recovery action if restoration fails. Avoid a permanent overlay badge.
- [ ] Prefer explicit searches. Resume the previous lyrics page only if Waves initiated navigation, the track still matches and the user has not intervened. Otherwise leave Spotify alone.

Ideas 1 and 2 are `core/` work. Only a new message or setting in the player would touch `ui/`.
