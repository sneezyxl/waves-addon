using System.Text.Json;

namespace Waves;

internal static class Tests
{
    public static int Run(string path)
    {
        int count = 0;
        void Check(bool pass, string label)
        {
            if (!pass) throw new InvalidOperationException(label);
            count++;
        }

        var examples = File.ReadLines(path).Where(line => line.StartsWith('{'))
            .Select(line => JsonSerializer.Deserialize<JsonElement>(line))
            .ToDictionary(item => item.GetProperty("type").GetString()!);
        foreach (string name in new[] { "player_next", "player_prev", "player_toggle_play", "player_seek" })
            Check(Command.Parse(examples[name].GetRawText())?.Type == name, name);
        Check(Command.Parse(examples["player_seek"].GetRawText())?.Position == 30000, "seek units");
        foreach (string bad in new[] { "", "[]", "{", "null", examples["dj_skip"].GetRawText(),
            """{"type":"player_seek","payload":{"positionMs":-1}}""",
            """{"type":"player_seek","payload":{"positionMs":1.5}}""",
            """{"type":"player_seek","payload":{"positionMs":9223372036854775807}}""",
            """{"type":"player_next","payload":{"extra":true}}""",
            """{"type":"player_next","type":"player_prev","payload":{}}""" })
            Check(Command.Parse(bad) == null, "bad command " + bad);

        Check(SpotifyIdentity.Matches("Spotify.exe"), "desktop");
        Check(SpotifyIdentity.Matches("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Store");
        Check(!SpotifyIdentity.Matches("chrome.exe") && !SpotifyIdentity.Matches("NotSpotify.exe"), "other apps");

        var clock = new Playback();
        var sample = new Sample(new Track("Tides", "North Pier", "Shore"), 210000, 12500, true, 1, 1, 0);
        JsonElement[] Read(Sample value, long now) => clock.Update(value, now)
            .Select(line => JsonSerializer.Deserialize<JsonElement>(line)).ToArray();
        var start = Read(sample, 0);
        string Id(JsonElement item) => item.GetProperty("payload").GetProperty("trackId").GetString()!;
        long Position(JsonElement item) => item.GetProperty("payload").GetProperty("positionMs").GetInt64();
        Check(start.Length == 2 && Id(start[0]) == Id(start[1]), "track before timeline");
        foreach (var message in start)
        {
            string name = message.GetProperty("type").GetString()!;
            var normalized = JsonSerializer.Deserialize<JsonElement>(
                message.GetRawText().Replace(Id(message), "t1"));
            Check(JsonElement.DeepEquals(examples[name], normalized), "contract " + name);
        }
        Check(Position(Read(sample, 500).Single()) == 13000, "monotonic progress");
        Check(Position(Read(sample, 300000).Single()) == 210000, "duration clamp");
        var pause = sample with { Playing = false, Position = 26000 };
        Check(Position(Read(pause, 301000).Single()) == 26000, "pause");
        Check(Position(Read(pause, 302000).Single()) == 26000, "paused clock");
        Check(Position(Read(sample with { Position = 10, Stamp = 2 }, 303000).Single()) == 10, "backward seek");
        var corrected = Read(sample with { Duration = 211000 }, 304000);
        Check(corrected.Length == 2 && Id(corrected[0]) == Id(start[0]), "duration correction");
        Check(Id(Read(sample with { Track = new Track("New", "", "") }, 305000)[0]) != Id(start[0]), "new track");
        clock.Reset();
        Check(Id(Read(sample, 306000)[0]) != Id(start[0]), "reconnect");
        var art = Spotify.ArtworkUrl([255, 216, 255, 0]);
        Check(art == "data:image/jpeg;base64,/9j/AA==", "jpeg");
        Check(Spotify.ArtworkUrl([137,80,78,71,13,10,26,10])!.StartsWith("data:image/png;"), "png");
        Check(Spotify.ArtworkUrl([60,115,118,103]) == null, "reject executable formats");
        Check(Spotify.ArtworkUrl(new byte[2097153]) == null, "large cover");
        var withArt = sample with { Track = sample.Track with { Artwork = art } };
        var late = Read(withArt, 306500);
        Check(late.Length == 2 && Position(late[1]) == 13000, "late cover preserves clock");
        Check(late[0].GetProperty("payload").GetProperty("artworkUrl").GetString() == art, "art delivery");
        Check(Read(withArt, 307000).Length == 1, "no duplicate art");
        var page = PlayerPage.Build();
        Check(page.Contains("window.chrome.webview.postMessage") && !page.Contains("preview.js"), "live bridge");
        Check(page.Contains("default-src 'none'") && page.Contains("<main hidden>"), "safe startup");
        Console.WriteLine($"{count} backend checks passed");
        return 0;
    }
}
