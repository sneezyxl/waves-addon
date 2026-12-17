using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace Waves;

internal sealed class Desktop : Form
{
    private const string Origin = "https://waves.invalid/index.html";
    private readonly WebView2 view = new() { Dock = DockStyle.Fill, DefaultBackgroundColor = Color.FromArgb(16,18,21) };
    private readonly System.Windows.Forms.Timer timer = new() { Interval = 1000 };
    private readonly bool smoke;
    private readonly Spotify spotify;
    private bool busy, connected, registered, locked, received;
    private int failures;
    private const int Style = -20;
    public int Result { get; private set; }

    [DllImport("user32.dll")] private static extern bool RegisterHotKey(IntPtr hwnd, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] private static extern bool UnregisterHotKey(IntPtr hwnd, int id);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongW")] private static extern int GetStyle(IntPtr hwnd, int index);
    [DllImport("user32.dll", EntryPoint = "SetWindowLongW")] private static extern int SetStyle(IntPtr hwnd, int index, int value);

    public static int Run(bool smoke)
    {
        using var instance = new Mutex(true, smoke ? null : @"Local\Waves.SpotifyOverlay", out bool first);
        if (!first)
        {
            MessageBox.Show("Waves is already running. Use Ctrl+Alt+W to unlock the player.", "Waves");
            return 0;
        }
        Application.SetHighDpiMode(HighDpiMode.PerMonitorV2);
        Application.EnableVisualStyles();
        using var form = new Desktop(smoke);
        Application.Run(form);
        return form.Result;
    }

    private Desktop(bool smoke)
    {
        this.smoke = smoke;
        Result = smoke ? 1 : 0;
        Text = "Waves";
        BackColor = Color.FromArgb(16,18,21);
        FormBorderStyle = FormBorderStyle.None;
        MaximizeBox = false;
        TopMost = !smoke;
        StartPosition = FormStartPosition.Manual;
        Controls.Add(view);
        ClientSize = new Size(390, 228);
        ClipToCard();
        spotify = new Spotify(text => {
            if (IsDisposed) return;
            if (text == null && connected) ShowWaiting();
            connected = text != null;
        }, Send);
        timer.Tick += async (_, _) => await Poll();
    }

    private void ClipToCard()
    {
        if (ClientSize.Width <= 0 || ClientSize.Height <= 0) return;
        using var path = new System.Drawing.Drawing2D.GraphicsPath();
        int diameter = Math.Min(LogicalToDeviceUnits(40), Math.Min(ClientSize.Width, ClientSize.Height));
        int right = ClientSize.Width - diameter;
        int bottom = ClientSize.Height - diameter;
        path.AddArc(0, 0, diameter, diameter, 180, 90);
        path.AddArc(right, 0, diameter, diameter, 270, 90);
        path.AddArc(right, bottom, diameter, diameter, 0, 90);
        path.AddArc(0, bottom, diameter, diameter, 90, 90);
        path.CloseFigure();
        Region = new Region(path);
    }

    protected override void OnSizeChanged(EventArgs e)
    {
        base.OnSizeChanged(e);
        ClipToCard();
    }

    protected override void OnDpiChanged(DpiChangedEventArgs e)
    {
        base.OnDpiChanged(e);
        ClientSize = LogicalToDeviceUnits(new Size(390, 228));
        ClipToCard();
    }

    protected override bool ShowWithoutActivation => true;

    protected override async void OnShown(EventArgs e)
    {
        base.OnShown(e);
        var work = Screen.FromControl(this).WorkingArea;
        ClientSize = LogicalToDeviceUnits(new Size(390, 228));
        Location = new Point(Math.Max(work.Left, work.Right - Width - 24), work.Top + 32);
        try
        {
            if (!smoke) registered = RegisterHotKey(Handle, 1, 0x4003, (uint)Keys.W);
            string data = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "Waves", smoke ? "Smoke" : "Player");
            var environment = await CoreWebView2Environment.CreateAsync(userDataFolder: data);
            if (IsDisposed) return;
            await view.EnsureCoreWebView2Async(environment);
            if (IsDisposed) return;
            var web = view.CoreWebView2;
            web.Settings.IsNonClientRegionSupportEnabled = true;
            web.WindowCloseRequested += (_, _) => BeginInvoke(new Action(Close));
            web.Settings.AreDevToolsEnabled = false;
            web.Settings.AreDefaultContextMenusEnabled = false;
            web.Settings.IsZoomControlEnabled = false;
            web.Settings.AreBrowserAcceleratorKeysEnabled = false;
            web.Settings.AreHostObjectsAllowed = false;
            web.NewWindowRequested += (_, args) => args.Handled = true;
            web.PermissionRequested += (_, args) => args.State = CoreWebView2PermissionState.Deny;
            var bench = Environment.GetEnvironmentVariable("WAVES_BENCH") == "1";
            string markup = PlayerPage.Build();
            if (bench)
            {
                markup = markup.Replace("</html>", "<script>" + File.ReadAllText("workload.js") + "</script></html>");
                File.WriteAllText("page.html", markup);
                web.WebMessageReceived += (_, args) => {
                    if (args.WebMessageAsJson == "\"ready\"") File.WriteAllText("ready.txt", "ready");
                };
            }
            byte[] page = System.Text.Encoding.UTF8.GetBytes(markup);
            web.AddWebResourceRequestedFilter(Origin, CoreWebView2WebResourceContext.Document);
            web.WebResourceRequested += (_, args) =>
            {
                if (args.Request.Uri == Origin)
                    args.Response = environment.CreateWebResourceResponse(new MemoryStream(page), 200, "OK",
                        "Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store");
            };
            web.NavigationStarting += (_, args) => args.Cancel = args.Uri != Origin;
            web.WebMessageReceived += OnCommand;
            var loaded = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            web.NavigationCompleted += (_, args) => loaded.TrySetResult(args.IsSuccess);
            web.Navigate(Origin);
            if (!await loaded.Task.WaitAsync(TimeSpan.FromSeconds(15)))
                throw new InvalidDataException("The local player page failed to load.");
            if (await web.ExecuteScriptAsync("typeof window.showWaiting === 'function'") != "true")
            {
                if (smoke) Console.Error.WriteLine(await web.ExecuteScriptAsync(
                    "[location.href,typeof makePlayer,document.scripts.length,document.body.innerText.slice(0,100),window.pageError]"));
                throw new InvalidDataException("Player bridge initialization failed.");
            }
            if (bench) return;
            if (smoke)
            {
                await Smoke();
                Result = 0;
                Close();
                return;
            }
            if (!registered) Notice("Ctrl+Alt+W unavailable");
            timer.Start();
            await Poll();
        }
        catch (Exception error)
        {
            if (IsDisposed) return;
            Result = 1;
            Console.Error.WriteLine(error);
            if (!smoke)
            {
                if (error is WebView2RuntimeNotFoundException)
                {
                    if (MessageBox.Show("Waves needs Microsoft Edge WebView2. Open the Microsoft download page?",
                        "Waves", MessageBoxButtons.YesNo) == DialogResult.Yes)
                        Process.Start(new ProcessStartInfo("https://developer.microsoft.com/microsoft-edge/webview2/") { UseShellExecute = true });
                }
                else MessageBox.Show("Could not start Waves. " + error.Message, "Waves");
            }
            Close();
        }
    }

    private void Notice(string text)
    {
        if (!IsDisposed && view.CoreWebView2 is { } web)
            _ = web.ExecuteScriptAsync($"window.showNotice?.({System.Text.Json.JsonSerializer.Serialize(text)})");
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg == 0x0312 && m.WParam == 1 && registered)
        {
            locked = !locked;
            int flags = GetStyle(Handle, Style);
            if (locked)
            {
                Opacity = .92;
                SetStyle(Handle, Style, GetStyle(Handle, Style) | 0x08000020);
            }
            else
            {
                SetStyle(Handle, Style, flags & ~0x08000020);
                Opacity = 1;
            }
            Notice(locked ? "Click-through on · Ctrl+Alt+W to unlock" : "Controls unlocked");
            return;
        }
        base.WndProc(ref m);
    }

    private void Send(string json)
    {
        if (!IsDisposed) view.CoreWebView2.PostWebMessageAsJson(json);
    }

    private void ShowWaiting()
    {
        if (!IsDisposed) _ = view.CoreWebView2.ExecuteScriptAsync("window.showWaiting()");
    }

    private async void OnCommand(object? sender, CoreWebView2WebMessageReceivedEventArgs args)
    {
        if (smoke) Console.Error.WriteLine("Smoke source: " + args.Source + " payload: " + args.WebMessageAsJson);
        if (args.Source != Origin || locked || busy) return;
        if (Command.Parse(args.WebMessageAsJson) is not Command command) return;
        if (smoke) { received = command.Type == "player_toggle_play"; return; }
        if (connected) await Poll(command);
    }

    private async Task Poll(Command? command = null)
    {
        if (busy || IsDisposed) return;
        busy = true;
        try
        {
            bool accepted = command == null || await spotify.Execute(command.Value);
            await spotify.Refresh();
            if (IsDisposed) return;
            if (failures > 0 && connected) Notice("Connected");
            if (!accepted) Notice("Spotify can't use this control right now");
            failures = 0;
            timer.Interval = 1000;
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            if (IsDisposed) return;
            spotify.Recover(ex);
            if (failures == 0) Notice("Reconnecting to Windows media controls…");
            timer.Interval = 1000 << Math.Min(++failures, 3);
        }
        finally { busy = false; }
    }

    private async Task Smoke()
    {
        var clock = new Playback();
        var sample = new Sample(new Track("Tides", "North Pier", "Shore"), 210000, 12500, true, 1, 1, 0);
        async Task Expect(string expression)
        {
            for (int i = 0; i < 50; i++)
            {
                if (await view.CoreWebView2.ExecuteScriptAsync(expression) == "true") return;
                await Task.Delay(100);
            }
            Console.Error.WriteLine(await view.CoreWebView2.ExecuteScriptAsync("document.body.innerText.slice(0,300)"));
            throw new InvalidDataException(expression);
        }
        if (FormBorderStyle != FormBorderStyle.None || ClientSize != Size ||
            Region == null || Region.IsVisible(0, 0) || !Region.IsVisible(Width / 2, Height / 2) ||
            view.Bounds != ClientRectangle)
            throw new InvalidDataException("Window chrome or incorrect clipping.");
        await Expect("document.querySelector('main').hidden");
        await Expect("getComputedStyle(document.querySelector('#closeWaves')).webkitAppRegion === 'no-drag'");
        for (int pass = 0; pass < 2; pass++)
        {
            foreach (var line in clock.Update(sample, 0)) Send(line);
            await Expect("!document.querySelector('main').hidden && document.querySelector('h1').textContent === 'Tides' && document.querySelector('input').value === '12500'");
            await Expect("document.querySelector('main').getBoundingClientRect().height === innerHeight && document.querySelector('main').offsetWidth === innerWidth && document.querySelector('nav').getBoundingClientRect().bottom <= innerHeight");
            await Expect("getComputedStyle(document.querySelector('header')).webkitAppRegion === 'drag'");
            await view.CoreWebView2.ExecuteScriptAsync("document.querySelector('#play').click()");
            for (int i = 0; i < 50 && !received; i++) await Task.Delay(100);
            if (!received) throw new InvalidDataException("Missing playback command.");
            received = false;
            ShowWaiting();
            await Expect("document.querySelector('main').hidden");
            clock.Reset();
        }
        Console.WriteLine("WebView2 startup, playback, disconnect and reconnect passed.");
    }

    protected override void OnFormClosed(FormClosedEventArgs e)
    {
        timer.Dispose();
        if (registered) UnregisterHotKey(Handle, 1);
        base.OnFormClosed(e);
    }
}
