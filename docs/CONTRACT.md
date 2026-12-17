# JSON IPC contract

Each message is a single JSON object with a string `type` and an object `payload`. Each line below is a separate mock message. Field names and types are required. Transport and framework choices remain open.

## Backend → Frontend events

```jsonl
{"type":"track_updated","payload":{"trackId":"t1","title":"Tides","artist":"North Pier","album":"Shore","durationMs":210000,"artworkUrl":null}}
{"type":"timeline_tick","payload":{"trackId":"t1","positionMs":12500,"playing":true}}
{"type":"lyrics_updated","payload":{"trackId":"t1","lines":[{"startMs":12000,"text":"The tide rolls in"}]}}
{"type":"dj_state_changed","payload":{"state":"speaking"}}
{"type":"window_state_changed","payload":{"clickthrough":true,"x":80,"y":60,"width":360,"height":160}}
```

- Core assigns a string `trackId` for each track change. UI clears previous lyrics and timing on change and ignores stale IDs. Artwork is a URL string or null.
- Times are nonnegative integer milliseconds. Lyric lines are ordered by start time. An empty array means no synced lyrics.
- A lyric line may also carry optional karaoke timing. `endMs` is when the line's last sound ends (at least `startMs`). `parts` is an ordered array of `{"startMs":n,"text":"..."}` objects, one per word or syllable, whose `text` values joined together equal the line's `text` (spaces stay with the preceding part). Part times never decrease and lie between the line's `startMs` and `endMs`. `partsEstimated` is `true` when core spread the parts evenly across the line instead of reading real word or syllable timing. Example line: `{"startMs":12000,"endMs":13600,"text":"The tide rolls in","parts":[{"startMs":12000,"text":"The "},{"startMs":12400,"text":"tide "},{"startMs":12800,"text":"rolls "},{"startMs":13200,"text":"in"}],"partsEstimated":true}`. UI must keep working when these fields are missing and may ignore them.
- DJ state is one of `idle`, `preparing`, `speaking` or `error`.

## Frontend → Backend commands

```jsonl
{"type":"player_toggle_play","payload":{}}
{"type":"player_next","payload":{}}
{"type":"player_prev","payload":{}}
{"type":"player_seek","payload":{"positionMs":30000}}
{"type":"window_set_clickthrough","payload":{"clickthrough":false}}
{"type":"window_set_bounds","payload":{"x":80,"y":60,"width":360,"height":160}}
{"type":"dj_trigger","payload":{}}
{"type":"dj_skip","payload":{}}
```

Seek positions are absolute within the current track. Window coordinates are signed integer desktop pixels relative to the primary display's top left. Width and height are positive integer pixels. Click-through sends pointer input to the window underneath. Use the returned window state as the actual applied bounds and mode.
