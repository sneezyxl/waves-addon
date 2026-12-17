using System.Reflection;

namespace Waves;

internal static class PlayerPage
{
    private static string Asset(string name)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("Waves." + name)
            ?? throw new InvalidDataException("Missing embedded player asset: " + name);
        using var reader = new StreamReader(stream);
        return reader.ReadToEnd();
    }

    public static string Build()
    {
        var html = Asset("index.html");
        string ReplaceOnce(string marker, string replacement)
        {
            int at = html.IndexOf(marker, StringComparison.Ordinal);
            if (at < 0 || at != html.LastIndexOf(marker, StringComparison.Ordinal))
                throw new InvalidDataException("Player host marker changed: " + marker);
            return html.Remove(at, marker.Length).Insert(at, replacement);
        }
        html = ReplaceOnce("<link rel=\"stylesheet\" href=\"player.css\">", """
            <meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
            <script>window.onerror = message => { window.pageError = message }</script>
            <style>
            """ + Asset("player.css") + """
            body { background:#101215; overflow:hidden; user-select:none }
            main, #waiting { width:100%; height:100vh; border-radius:0 }
            header, #waiting { -webkit-app-region:drag; app-region:drag; cursor:move }
            header { min-height:88px; padding-right:16px }
            img { -webkit-user-drag:none }
            button, input { -webkit-app-region:no-drag; app-region:no-drag }
            #closeWaves {
              position:fixed; top:6px; right:7px; width:26px; height:26px; z-index:2;
              font:18px/1 "Segoe UI",sans-serif; background:#101215bf; color:white;
              opacity:0; transition:opacity .12s;
            }
            body:hover #closeWaves, #closeWaves:focus-visible { opacity:1 }
            #closeWaves:hover { background:#a52b35 }
            #notice {
              position:fixed; left:50%; bottom:12px; transform:translateX(-50%);
              background:#101215ef; color:white; padding:6px 12px; border-radius:14px;
              pointer-events:none; font-size:12px; white-space:nowrap;
            }
            #categories, #catalog, #save, .actions, #repeat, #shuffle, #library, #sound { display:none !important }
            nav { max-width:212px }
            main[hidden], #waiting[hidden] { display:none }
            #waiting { color:#eff3ff; padding:24px; line-height:1.5 }
            #waiting strong { display:block; font-size:19px; margin-bottom:8px }
            </style>
            """);
        html = ReplaceOnce("<main>", """
            <div id="waiting" role="status"><strong>Ready for Spotify</strong>
            Play a song in Spotify Desktop. Waves will connect automatically.
            If this stays here, check that only one Spotify player is open and the track has a timeline.</div>
            <button id="closeWaves" type="button" title="Close Waves" aria-label="Close Waves">×</button>
            <div id="notice" role="status" hidden></div>
            <main hidden>
            """);
        html = ReplaceOnce("<script src=\"player.js\"></script>", "<script>" + Asset("player.js") + "</script>");
        return ReplaceOnce("<script src=\"preview.js\"></script>", "<script>" + Asset("Bridge.js") + "</script>");
    }
}
