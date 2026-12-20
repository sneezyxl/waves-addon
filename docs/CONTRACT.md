# JSON IPC contract

Each message is a single JSON object with a string `type` and an object `payload`. Each line in a JSONL block is a separate mock message. Fields are required unless marked optional. Transport and framework choices remain open.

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
- DJ state is one of `idle`, `preparing`, `speaking` or `error`.

### Optional word and syllable timing

Each line in `lyrics_updated.payload.lines` still requires only `startMs` and `text`. All times are absolute positions in the track, in milliseconds. Core may add these fields independently for each line.

- `endMs` marks the exclusive end of the last sung sound and must be later than `startMs`. Omit it when unknown. The next line's start may follow a long pause and does not establish when singing stopped.
- `parts` is a nonempty array of words or syllables. Each part has a `startMs` and nonempty `text`. Starts are nondecreasing, at or after the line start and strictly before `endMs` when present. Concatenating the texts without a separator must reproduce the line exactly. Keep spaces after a word with that word.
- `partsEstimated` applies only to `parts`. Set it to `true` if core inferred any part start. With supplied timestamps it is `false` or omitted. If only a line start is available, omit all three fields.

The UI may ignore these fields. If part timing is absent or invalid, keep the line and use line highlighting. A karaoke UI can follow supplied starts and use a subtle fill or line highlighting for estimates. Without a known end, the last part can stay highlighted until the active line changes or playback ends.

Each `lyrics_updated` replaces the previous lines for that track, including timing. Apply corrections even when the text is unchanged and clear optional fields omitted from the replacement.

This mock event mixes supplied word starts, estimated word starts, syllables with no known end and a plain line. At the example timeline position of 12,500 ms, the active word is “tide”.

```json
{
  "type": "lyrics_updated",
  "payload": {
    "trackId": "t1",
    "lines": [
      {
        "startMs": 12000, "endMs": 13600, "text": "The tide rolls in",
        "parts": [
          {"startMs": 12000, "text": "The "},
          {"startMs": 12180, "text": "tide "},
          {"startMs": 12850, "text": "rolls "},
          {"startMs": 13200, "text": "in"}
        ],
        "partsEstimated": false
      },
      {
        "startMs": 16000, "endMs": 18000, "text": "Over the water",
        "parts": [
          {"startMs": 16000, "text": "Over "},
          {"startMs": 16667, "text": "the "},
          {"startMs": 17333, "text": "water"}
        ],
        "partsEstimated": true
      },
      {
        "startMs": 19000, "text": "Drifting",
        "parts": [
          {"startMs": 19000, "text": "Drift"},
          {"startMs": 19350, "text": "ing"}
        ]
      },
      {"startMs": 22000, "text": "Back to the shore"}
    ]
  }
}
```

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
