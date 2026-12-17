using System.Text.Json;

namespace Waves;

internal sealed record Track(string Title, string Artist, string Album, string? Artwork = null);
internal sealed record Sample(Track Track, long Duration, long Position, bool Playing,
    long Stamp, double Rate, double AgeMs);

internal sealed class Playback
{
    private Sample? last;
    private string? id;
    private double anchor;
    private long observed;
    public long Duration => last?.Duration ?? 0;

    public void Reset()
    {
        id = null;
        last = null;
    }

    public IEnumerable<string> Update(Sample sample, long now)
    {
        bool changed = last is null || last.Track.Title != sample.Track.Title ||
            last.Track.Artist != sample.Track.Artist || last.Track.Album != sample.Track.Album;
        if (changed) id = Guid.NewGuid().ToString("N");
        if (changed || last?.Duration != sample.Duration || last?.Track.Artwork != sample.Track.Artwork)
        {
            yield return JsonSerializer.Serialize(new {
                type = "track_updated",
                payload = new { trackId = id, title = sample.Track.Title,
                    artist = sample.Track.Artist, album = sample.Track.Album,
                    durationMs = sample.Duration, artworkUrl = sample.Track.Artwork }
            });
        }

        // Identical Windows samples must not restart the interpolation clock.
        if (changed || last is null || last.Stamp != sample.Stamp ||
            last.Position != sample.Position || last.Playing != sample.Playing ||
            last.Rate != sample.Rate)
        {
            anchor = sample.Position;
            if (sample.Playing && sample.AgeMs is >= 0 and <= 5000)
                anchor += sample.AgeMs * sample.Rate;
            observed = now;
        }
        last = sample;
        double elapsed = sample.Playing ? Math.Max(0, now - observed) * sample.Rate : 0;
        long positionMs = (long)Math.Clamp(anchor + elapsed, 0d, (double)sample.Duration);
        yield return JsonSerializer.Serialize(new {
            type = "timeline_tick", payload = new { trackId = id, positionMs, playing = sample.Playing }
        });
    }
}

internal readonly record struct Command(string Type, long Position = 0)
{
    public static Command? Parse(string line)
    {
        if (line.Length > 4096) return null;
        try
        {
            using var doc = JsonDocument.Parse(line, new JsonDocumentOptions { MaxDepth = 4 });
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object || root.EnumerateObject().Count() != 2 ||
                !root.TryGetProperty("type", out var type) || type.ValueKind != JsonValueKind.String ||
                !root.TryGetProperty("payload", out var data) || data.ValueKind != JsonValueKind.Object)
                return null;
            string name = type.GetString()!;
            if (name is "player_toggle_play" or "player_prev" or "player_next")
                return !data.EnumerateObject().Any() ? new Command(name) : null;
            if (name == "player_seek" && data.EnumerateObject().Count() == 1 &&
                data.TryGetProperty("positionMs", out var position) &&
                position.ValueKind == JsonValueKind.Number && position.TryGetInt64(out long ms) &&
                ms >= 0 && ms <= TimeSpan.MaxValue.Ticks / TimeSpan.TicksPerMillisecond)
                return new Command(name, ms);
        }
        catch (JsonException) { }
        return null;
    }
}

internal static class SpotifyIdentity
{
    public static bool Matches(string? appId) =>
        string.Equals(appId, "Spotify.exe", StringComparison.OrdinalIgnoreCase) ||
        string.Equals(appId, "Spotify", StringComparison.OrdinalIgnoreCase) ||
        string.Equals(appId, "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", StringComparison.OrdinalIgnoreCase) ||
        (appId is not null && Path.IsPathFullyQualified(appId) &&
         string.Equals(Path.GetFileName(appId), "Spotify.exe", StringComparison.OrdinalIgnoreCase));
}
