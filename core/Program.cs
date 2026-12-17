using System.Text;
using System.Threading.Channels;

namespace Waves;

internal static class Program
{
    [STAThread]
    private static int Main(string[] args)
    {
        if (args.Length == 0 || args is ["--smoke"])
            return Desktop.Run(args.Length != 0);

        Console.OutputEncoding = new UTF8Encoding(false);
        if (args is ["--test", var path]) return Tests.Run(path);
        if (args is ["--demo"])
        {
            var clock = new Playback();
            var sample = new Sample(new Track("Tides", "North Pier", "Shore"), 210000, 12500, true, 1, 1, 0);
            foreach (var line in clock.Update(sample, 0)) Console.WriteLine(line);
            return 0;
        }
        if (args.Length > 0 && args is not (["--overlay"] or ["--console"]))
        {
            Console.Error.WriteLine("Usage: Waves [--console | --overlay | --demo]");
            return 2;
        }

        using var stop = new CancellationTokenSource();
        Console.CancelKeyPress += (_, e) => { e.Cancel = true; stop.Cancel(); };
        ProbeWindow? window = null;
        if (args is ["--overlay"])
        {
            Application.SetHighDpiMode(HighDpiMode.PerMonitorV2);
            window = new ProbeWindow();
            _ = window.Handle;
        }
        var commands = Channel.CreateBounded<Command>(8);
        _ = Task.Run(async () =>
        {
            while (await Console.In.ReadLineAsync() is string line)
            {
                if (line == "quit") { stop.Cancel(); return; }
                if (Command.Parse(line) is not Command command || !commands.Writer.TryWrite(command))
                    Console.Error.WriteLine("Invalid, unsupported or excess command.");
            }
        });
        var worker = Task.Run(() => MonitorAsync(commands.Reader, text => window?.UpdateTrack(text), stop.Token));
        if (window is not null)
        {
            using var timer = new System.Windows.Forms.Timer { Interval = 200 };
            timer.Tick += (_, _) => { if (worker.IsCompleted) Application.ExitThread(); };
            timer.Start();
            Application.Run();
            stop.Cancel();
        }
        try { worker.GetAwaiter().GetResult(); }
        catch (OperationCanceledException) when (stop.IsCancellationRequested) { }
        finally { window?.Dispose(); }
        return 0;
    }

    private static async Task MonitorAsync(ChannelReader<Command> reader, Action<string?> display,
        CancellationToken stop)
    {
        var spotify = new Spotify(display, Console.WriteLine);
        using var timer = new PeriodicTimer(TimeSpan.FromSeconds(1));
        var tick = timer.WaitForNextTickAsync(stop).AsTask();
        var input = reader.WaitToReadAsync(stop).AsTask();
        bool refresh = true;
        while (!stop.IsCancellationRequested)
        {
            try
            {
                if (refresh) await spotify.Refresh().WaitAsync(stop);
                refresh = false;
                await Task.WhenAny(tick, input);
                if (tick.IsCompleted)
                {
                    await tick;
                    tick = timer.WaitForNextTickAsync(stop).AsTask();
                    refresh = true;
                }
                if (input.IsCompleted)
                {
                    await input;
                    var command = await reader.ReadAsync(stop);
                    input = reader.WaitToReadAsync(stop).AsTask();
                    if (!await spotify.Execute(command).WaitAsync(stop))
                        Console.Error.WriteLine("Spotify command unavailable or rejected.");
                    refresh = true;
                }
            }
            catch (Exception e) when (!stop.IsCancellationRequested &&
                e is System.Runtime.InteropServices.COMException or UnauthorizedAccessException
                    or InvalidOperationException or ArgumentException or OperationCanceledException)
            {
                spotify.Recover(e);
                await Task.Delay(2000, stop);
                refresh = true;
            }
        }
    }
}
