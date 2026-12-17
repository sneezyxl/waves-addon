using Windows.Media.Control;
using Session = Windows.Media.Control.GlobalSystemMediaTransportControlsSession;
using Manager = Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager;
using Status = Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackStatus;

namespace Waves;

internal sealed class Spotify
{
    private Manager? manager;
    private Session? active;
    private readonly Playback clock = new();
    private readonly Action<string?> display;
    private readonly Action<string> write;
    private bool waiting;

    public Spotify(Action<string?> display, Action<string> write)
    {
        this.display = display;
        this.write = write;
    }

    // Do not fall back to the Windows default session, which may be a browser.
    private Session? Select()
    {
        var matches = manager!.GetSessions().Where(s =>
            SpotifyIdentity.Matches(s.SourceAppUserModelId)).Take(2).ToArray();
        return matches.Length == 1 ? matches[0] : null;
    }

    private void Disconnect()
    {
        if (!waiting) Console.Error.WriteLine("Waiting for one Spotify session with a usable timeline.");
        waiting = true;
        active = null;
        clock.Reset();
        display(null);
    }

    public async Task Refresh()
    {
        manager ??= await Manager.RequestAsync();
        var session = Select();
        if (session is null) { Disconnect(); return; }

        var media = await session.TryGetMediaPropertiesAsync();
        var info = session.GetPlaybackInfo();
        var time = session.GetTimelineProperties();
        if (media is null || string.IsNullOrWhiteSpace(media.Title) || info is null ||
            time is null || time.EndTime <= TimeSpan.Zero ||
            info.PlaybackStatus is not (Status.Playing or Status.Paused))
        {
            Disconnect();
            return;
        }
        if (active?.SourceAppUserModelId != session.SourceAppUserModelId) clock.Reset();
        active = session;
        waiting = false;
        double rate = info.PlaybackRate ?? 1;
        var sample = new Sample(new Track(media.Title, media.Artist ?? "", media.AlbumTitle ?? ""),
            time.EndTime.Ticks / TimeSpan.TicksPerMillisecond,
            Math.Max(0, time.Position.Ticks / TimeSpan.TicksPerMillisecond),
            info.PlaybackStatus == Status.Playing, time.LastUpdatedTime.UtcTicks,
            double.IsFinite(rate) && rate > 0 ? rate : 1,
            (DateTimeOffset.UtcNow - time.LastUpdatedTime).TotalMilliseconds);
        foreach (string message in clock.Update(sample, Environment.TickCount64)) write(message);
        display($"{(sample.Playing ? "Playing" : "Paused")} · {media.Title} — {media.Artist}");
    }

    public async Task<bool> Execute(Command command)
    {
        var session = active;
        if (session is null || Select()?.SourceAppUserModelId != session.SourceAppUserModelId)
            return false;
        var controls = session.GetPlaybackInfo().Controls;
        switch (command.Type)
        {
            case "player_toggle_play" when controls.IsPlayPauseToggleEnabled:
                return await session.TryTogglePlayPauseAsync();
            case "player_next" when controls.IsNextEnabled:
                return await session.TrySkipNextAsync();
            case "player_prev" when controls.IsPreviousEnabled:
                return await session.TrySkipPreviousAsync();
            case "player_seek" when controls.IsPlaybackPositionEnabled && command.Position <= clock.Duration:
                return await session.TryChangePlaybackPositionAsync(
                    checked(command.Position * TimeSpan.TicksPerMillisecond));
            default:
                return false;
        }
    }

    public void Recover(Exception error)
    {
        Console.Error.WriteLine($"SMTC unavailable ({error.GetType().Name}, 0x{error.HResult:X8}).");
        manager = null;
        Disconnect();
    }
}
