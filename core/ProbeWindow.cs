using System.Runtime.InteropServices;

namespace Waves;

// Diagnostic surface only. The player and palette remain in ui/.
internal sealed class ProbeWindow : Form
{
    private const int Hotkey = 1;
    private bool registered;
    private bool enabled = true;
    private string? track;

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool RegisterHotKey(IntPtr hwnd, int id, uint modifiers, uint key);
    [DllImport("user32.dll")]
    private static extern bool UnregisterHotKey(IntPtr hwnd, int id);

    public ProbeWindow()
    {
        FormBorderStyle = FormBorderStyle.None;
        ShowInTaskbar = false;
        TopMost = true;
        StartPosition = FormStartPosition.Manual;
        BackColor = Color.FromArgb(18, 20, 28);
        ForeColor = Color.White;
        Opacity = 0.88;
        DoubleBuffered = true;
        var area = Screen.PrimaryScreen!.WorkingArea;
        Bounds = new Rectangle(area.Right - 384, area.Top + 24, 360, 48);
    }

    protected override bool ShowWithoutActivation => true;
    protected override CreateParams CreateParams
    {
        get
        {
            var value = base.CreateParams;
            // WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE
            value.ExStyle |= 0x80000 | 0x20 | 0x08000000;
            return value;
        }
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        registered = RegisterHotKey(Handle, Hotkey, 0x4003, (uint)Keys.W); // Ctrl+Alt+W, no repeat
        if (!registered) Console.Error.WriteLine("Ctrl+Alt+W unavailable. Type quit to exit.");
    }

    protected override void OnHandleDestroyed(EventArgs e)
    {
        if (registered) UnregisterHotKey(Handle, Hotkey);
        base.OnHandleDestroyed(e);
    }

    public void UpdateTrack(string? value) => BeginInvoke(new Action(() =>
    {
        if (track == value) return;
        track = value;
        Visible = enabled && track != null;
        Invalidate();
    }));

    protected override void WndProc(ref Message m)
    {
        if (m.Msg == 0x0312 && m.WParam == Hotkey)
        {
            enabled = !enabled;
            Visible = enabled && track != null;
            return;
        }
        base.WndProc(ref m);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);
        TextRenderer.DrawText(e.Graphics, track ?? "", Font, new Rectangle(12, 0, Width - 24, Height),
            ForeColor, TextFormatFlags.SingleLine | TextFormatFlags.VerticalCenter |
            TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
    }
}
