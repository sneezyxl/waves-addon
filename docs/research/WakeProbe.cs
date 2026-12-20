// Windows research harness. Never linked into Waves.
using System;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Automation;
using System.Windows.Forms;
using ControlType = System.Windows.Automation.ControlType;

static class WakeProbe {
    const int ExStyle = -20, Layered = 0x80000;
    [StructLayout(LayoutKind.Sequential)]
    struct Placement {
        public int length, flags, show;
        public Point min, max;
        public int left, top, right, bottom;
        public bool SameBounds(Placement other) {
            return left == other.left && top == other.top && right == other.right && bottom == other.bottom;
        }
    }
    [DllImport("user32.dll")] static extern bool GetWindowPlacement(IntPtr h, ref Placement p);
    [DllImport("user32.dll")] static extern bool SetWindowPlacement(IntPtr h, ref Placement p);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int height, uint flags);
    [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int index);
    [DllImport("user32.dll")] static extern int SetWindowLong(IntPtr h, int index, int value);
    [DllImport("user32.dll")] static extern bool SetLayeredWindowAttributes(IntPtr h, uint key, byte alpha, uint flags);
    [DllImport("user32.dll")] static extern bool GetLayeredWindowAttributes(IntPtr h, out uint key, out byte alpha, out uint flags);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr h, uint flags);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);

    static void Require(bool ok, string why) {
        if (!ok) throw new InvalidOperationException(why);
    }
    static int Owner(IntPtr h) {
        int pid;
        GetWindowThreadProcessId(h, out pid);
        return pid;
    }
    static Placement Read(IntPtr h) {
        Placement p = new Placement { length = Marshal.SizeOf(typeof(Placement)) };
        Require(GetWindowPlacement(h, ref p), "Cannot read placement");
        return p;
    }
    static IntPtr Spotify() {
        var windows = Process.GetProcessesByName("Spotify").Select(p => p.MainWindowHandle)
            .Where(h => h != IntPtr.Zero).Distinct().ToArray();
        Require(windows.Length == 1, "Expected exactly one Spotify desktop window");
        return windows[0];
    }
    static Process Child(string args) {
        return Process.Start(new ProcessStartInfo(Application.ExecutablePath, args) {
            UseShellExecute = false, CreateNoWindow = true
        });
    }

    // The guard owns every window change. It survives a crash or stall of the search worker.
    // Only enter from a normal minimized window. Never rewrite an existing layered style.
    static bool Guard(IntPtr h, Process worker, IntPtr foreground, EventWaitHandle ready,
                      EventWaitHandle done, EventWaitHandle cancel, int limit) {
        int pid = Owner(h);
        Require(pid != 0 && IsIconic(h) && foreground != IntPtr.Zero &&
            GetForegroundWindow() == foreground && Owner(foreground) != pid, "Window or focus changed");
        var original = Read(h);
        int style = GetWindowLong(h, ExStyle);
        Require(original.show == 2 && (original.flags & 2) == 0 && (style & Layered) == 0,
            "Only a minimized, non-layered, non-maximized window is supported");
        bool changedStyle = false;
        var timer = Stopwatch.StartNew();
        try {
            Require(!worker.HasExited && !done.WaitOne(0) && !cancel.WaitOne(0), "Trial already ended");
            int previous = SetWindowLong(h, ExStyle, style | Layered);
            changedStyle = (GetWindowLong(h, ExStyle) & Layered) != 0;
            Require(previous == style && changedStyle, "Layered style unavailable");
            Require(SetLayeredWindowAttributes(h, 0, 0, 2), "Could not set transparency");
            Require(IsIconic(h) && GetForegroundWindow() == foreground, "Interrupted before wake");
            var wake = original;
            wake.show = 4; // SW_SHOWNOACTIVATE
            Require(SetWindowPlacement(h, ref wake) && !IsIconic(h), "Wake failed");
            var desktop = SystemInformation.VirtualScreen;
            Require(SetWindowPos(h, IntPtr.Zero, desktop.Right + 32, desktop.Top, 0, 0, 0x15),
                "Move failed");
            uint key, flags;
            byte alpha;
            Require(MonitorFromWindow(h, 0) == IntPtr.Zero &&
                GetLayeredWindowAttributes(h, out key, out alpha, out flags) && (flags & 2) != 0 && alpha == 0,
                "Off-screen position or transparency unverified");
            ready.Set();
            while (true) {
                if (cancel.WaitOne(0) || Owner(h) != pid || IsIconic(h) || MonitorFromWindow(h, 0) != IntPtr.Zero ||
                    GetForegroundWindow() != foreground ||
                    worker.HasExited || timer.ElapsedMilliseconds >= limit) {
                    cancel.Set();
                    return false;
                }
                if (done.WaitOne(5)) return true;
            }
        } finally {
            if (changedStyle && Owner(h) == pid) {
                bool userOpened = Owner(GetForegroundWindow()) == pid;
                var restore = original;
                // If Spotify became active, yield to it rather than minimizing it again.
                restore.show = userOpened ? 4 : 7;
                bool placed = SetWindowPlacement(h, ref restore);
                bool opaque = SetLayeredWindowAttributes(h, 0, 255, 2);
                SetWindowLong(h, ExStyle, GetWindowLong(h, ExStyle) & ~Layered);
                Require(placed && opaque && (GetWindowLong(h, ExStyle) & Layered) == 0 &&
                    Read(h).SameBounds(original) && IsIconic(h) != userOpened, "Restoration could not be verified");
            } else if (changedStyle) throw new InvalidOperationException("Target closed or changed ownership");
        }
    }

    static string Outcome(bool title, int count, bool interrupted) {
        if (interrupted) return "interrupted";
        if (!title) return "timeout";
        return count > 0 ? "results" : "empty";
    }
    static AutomationElement Page(AutomationElement root, string term) {
        return root.FindFirst(TreeScope.Descendants, new AndCondition(
            new PropertyCondition(AutomationElement.NameProperty, "Search for " + term + " | Spotify"),
            new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Group)));
    }
    static int CountLinks(AutomationElement page) {
        int count = 0;
        foreach (AutomationElement link in page.FindAll(TreeScope.Descendants,
            new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Hyperlink))) {
            object pattern;
            if (!link.TryGetCurrentPattern(ValuePattern.Pattern, out pattern)) continue;
            Uri url;
            if (Uri.TryCreate(((ValuePattern)pattern).Current.Value, UriKind.Absolute, out url) &&
                url.Host.EndsWith(".spotify.com", StringComparison.OrdinalIgnoreCase) &&
                url.Segments.Length == 3 && new[]{"track/","album/","artist/","playlist/"}.Contains(url.Segments[1])) count++;
        }
        return count;
    }

    // Sample separately so slow UI Automation calls cannot hide foreground changes.
    sealed class Focus : IDisposable {
        readonly Thread thread;
        readonly int pid;
        readonly IntPtr before;
        volatile bool stop;
        public volatile bool Changed;
        public int Entries;
        public long Milliseconds;
        public Focus(int target, IntPtr original) {
            pid = target;
            before = original;
            thread = new Thread(Sample) { IsBackground = true };
            thread.Start();
        }
        void Sample() {
            var sw = Stopwatch.StartNew();
            long last = 0;
            bool inside = false;
            while (!stop) {
                var current = GetForegroundWindow();
                long now = sw.ElapsedMilliseconds;
                if (inside) Milliseconds += now - last;
                if (current != before) Changed = true;
                bool next = Owner(current) == pid;
                if (next && !inside) Entries++;
                inside = next;
                last = now;
                Thread.Sleep(5);
            }
        }
        public void Dispose() { stop = true; thread.Join(); }
    }

    static int Trial(bool wake, bool park, string term) {
        Require(!String.IsNullOrWhiteSpace(term) && term.Length <= 100, "Supply a short search term");
        IntPtr h = Spotify(), before = GetForegroundWindow();
        int pid = Owner(h);
        Require(pid != 0 && IsIconic(h) && before != IntPtr.Zero && Owner(before) != pid,
            "Minimize Spotify yourself before a trial");
        string key = Guid.NewGuid().ToString("N");
        using (var ready = new EventWaitHandle(false, EventResetMode.ManualReset, key+"ready"))
        using (var done = new EventWaitHandle(false, EventResetMode.ManualReset, key+"done"))
        using (var cancel = new EventWaitHandle(false, EventResetMode.ManualReset, key+"cancel")) {
            Process guardian = null;
            var focus = new Focus(pid, before);
            var timer = Stopwatch.StartNew();
            bool pageSeen = false, restored = !wake;
            int count = 0;
            try {
                if (wake) {
                    guardian = Child("guard " + Process.GetCurrentProcess().Id + " " + key + " " +
                        h.ToInt64() + " " + before.ToInt64());
                    Require(ready.WaitOne(3000), "Guard did not confirm wake");
                }
                Func<bool> safe = () => !focus.Changed && GetForegroundWindow() == before &&
                    !cancel.WaitOne(0) && Owner(h) == pid && IsIconic(h) != wake &&
                    (guardian == null || !guardian.HasExited) && timer.ElapsedMilliseconds < 7000;
                Require(safe(), "Interrupted before search");
                if (park) {
                    // No UIA input. Observe the existing Waves lyrics pane during this hold.
                    using (var process = Process.GetProcessById(pid)) {
                        var cpu = process.TotalProcessorTime;
                        long memory = process.PrivateMemorySize64;
                        var hold = Stopwatch.StartNew();
                        while (hold.ElapsedMilliseconds < 6000 && safe()) Thread.Sleep(10);
                        process.Refresh();
                        Console.WriteLine("holdMs={0} windowProcessCpuMs={1:F0} privateByteDelta={2}",
                            hold.ElapsedMilliseconds, (process.TotalProcessorTime-cpu).TotalMilliseconds,
                            process.PrivateMemorySize64-memory);
                        Require(safe(), "Park interrupted");
                    }
                } else {
                    var root = AutomationElement.FromHandle(h);
                    Require(Page(root, term) == null, "Existing page matches. Use a different term");
                    var box = root.FindAll(TreeScope.Descendants, new PropertyCondition(
                        AutomationElement.ControlTypeProperty, ControlType.ComboBox)).Cast<AutomationElement>()
                        .Single(b => b.Current.Name.StartsWith("What do you want", StringComparison.OrdinalIgnoreCase));
                    var field = (ValuePattern)box.GetCurrentPattern(ValuePattern.Pattern);
                    Require(!field.Current.IsReadOnly && String.IsNullOrEmpty(field.Current.Value) &&
                        !box.Current.HasKeyboardFocus && safe(), "Search box busy or user took control");
                    field.SetValue(term);
                    while (safe()) {
                        var page = Page(root, term);
                        if (page != null) {
                            pageSeen = true;
                            count = CountLinks(page);
                            if (count > 0) {
                                if (!safe()) count = 0;
                                else Console.WriteLine("resultsMs={0}", timer.ElapsedMilliseconds);
                                break;
                            }
                        }
                        Thread.Sleep(40);
                    }
                }
            } finally {
                if (focus.Changed) cancel.Set();
                done.Set();
                if (guardian != null) {
                    restored = guardian.WaitForExit(3000) && guardian.ExitCode == 0;
                    guardian.Dispose();
                }
                Thread.Sleep(100);
                focus.Dispose();
                Console.WriteLine("elapsedMs={0} foregroundEntries={1} sampledSpotifyMs={2} guardCompleted={3}",
                    timer.ElapsedMilliseconds, focus.Entries, focus.Milliseconds, restored);
            }
            bool interrupted = focus.Changed || cancel.WaitOne(0) || !restored;
            if (park) {
                Console.WriteLine(interrupted ? "outcome=interrupted" : "outcome=hold-complete (verify lyrics separately)");
                return interrupted ? 1 : 0;
            }
            string outcome = Outcome(pageSeen, count, interrupted);
            Console.WriteLine("outcome={0} matchingLinks={1}", outcome, count);
            return outcome == "results" ? 0 : 1;
        }
    }

    // Exercise actual window placement on a disposable form, never on Spotify.
    [STAThread]
    static void SelfTest() {
        Require(Outcome(false,0,false)=="timeout" && Outcome(true,0,false)=="empty" &&
            Outcome(true,2,true)=="interrupted" && Outcome(true,2,false)=="results", "Result classification failed");
        using (var form = new Form { ShowInTaskbar=false, StartPosition=FormStartPosition.Manual,
                Location=new Point(90, 80), Size=new Size(360, 250), WindowState=FormWindowState.Minimized }) {
            var handle = form.Handle;
            var p = Read(handle);
            p.show = 7;
            Require(SetWindowPlacement(handle, ref p), "Cannot create minimized fixture");
            var initial = Read(handle);
            var foreground = GetForegroundWindow();
            Exception failure = null;
            var test = new Thread(() => {
                try {
                    foreach (string trial in new[]{"normal","crash","timeout","cancel"}) {
                        using (var worker = Child("idle"))
                        using (var ready = new EventWaitHandle(false, EventResetMode.ManualReset))
                        using (var done = new EventWaitHandle(false, EventResetMode.ManualReset))
                        using (var cancel = new EventWaitHandle(false, EventResetMode.ManualReset)) {
                            try {
                                var signal = new Thread(() => {
                                    if (!ready.WaitOne(2000)) return;
                                    if (trial=="normal") done.Set();
                                    if (trial=="cancel") cancel.Set();
                                    if (trial=="crash" && !worker.HasExited) worker.Kill();
                                });
                                signal.Start();
                                bool ok;
                                try { ok = Guard(handle,worker,foreground,ready,done,cancel,trial=="timeout" ? 300 : 2500); }
                                finally { signal.Join(); }
                                Require(ready.WaitOne(0) && ok == (trial=="normal") && cancel.WaitOne(0) == !ok &&
                                    IsIconic(handle) && Read(handle).SameBounds(initial) &&
                                    (GetWindowLong(handle,ExStyle) & Layered)==0, "Fixture failed: "+trial);
                                Console.WriteLine("PASS " + trial);
                            } finally {
                                if (!worker.HasExited) worker.Kill();
                                worker.WaitForExit();
                            }
                        }
                    }
                } catch (Exception ex) { failure = ex; }
                finally { form.BeginInvoke(new Action(Application.ExitThread)); }
            });
            test.Start();
            Application.Run();
            test.Join();
            if (failure != null) throw failure;
        }
    }

    [STAThread]
    static int Main(string[] args) {
        try {
            if (args.Length == 0 || args[0]=="SelfTest") { SelfTest(); return 0; }
            if (args[0]=="idle") { Thread.Sleep(10000); return 0; }
            if (args[0]=="guard") {
                using (var worker = Process.GetProcessById(int.Parse(args[1])))
                using (var ready = EventWaitHandle.OpenExisting(args[2]+"ready"))
                using (var done = EventWaitHandle.OpenExisting(args[2]+"done"))
                using (var cancel = EventWaitHandle.OpenExisting(args[2]+"cancel")) {
                    var h = Spotify();
                    Require(h.ToInt64()==long.Parse(args[3]) && worker.MainModule.FileName==Application.ExecutablePath,
                        "Unexpected worker or window");
                    return Guard(h, worker, new IntPtr(long.Parse(args[4])), ready, done, cancel, 8500) ? 0 : 1;
                }
            }
            string mode = args[0].ToLowerInvariant();
            Require(mode=="baseline" || mode=="wake" || mode=="park", "Unknown mode");
            bool created;
            using (var session = new Mutex(false, @"Local\WavesSpotifyResearch", out created)) {
                Require(created, "Another Spotify trial is active");
                return Trial(mode!="baseline", mode=="park", args[1]);
            }
        } catch (Exception e) {
            Console.Error.WriteLine("Probe failed: "+e.Message);
            return 2;
        }
    }
}
