use crate::Action;
use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{WebView, WebViewBuilder};

pub fn create(
    window: &Window,
    proxy: EventLoopProxy<Action>,
    generation: u64,
) -> wry::Result<WebView> {
    let html = include_str!("../../../ui/index.html").trim_start_matches('\u{feff}')
        .replace(r#"<link rel="stylesheet" href="player.css">"#, &format!(
            r#"<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
            <style>{}
{}</style>"#,include_str!("../../../ui/player.css").trim_start_matches('\u{feff}'),include_str!("host.css")))
        .replace("<main>", r#"<div id="waiting" role="status"><strong>Ready for Spotify</strong>
            Play a song in Spotify Desktop with a timeline. Keep only one Spotify session open.
            <p>Ctrl+Alt+H hides or restores Waves. Ctrl+Alt+W toggles click-through.</p>
            <button id="quitWaiting" type="button">Quit Waves</button></div>
            <div id="notice" role="status" hidden></div><main hidden>"#)
        .replace(r#"<script src="player.js"></script>"#, &format!("<script>{}</script>",include_str!("../../../ui/player.js")))
        .replace(r#"<script src="preview.js"></script>"#, &format!("<script>{}</script><script>{}</script>",include_str!("timing.js"),include_str!("host.js")));
    WebViewBuilder::new()
        .with_html(html)
        .with_transparent(true)
        .with_background_color((0, 0, 0, 0))
        .with_navigation_handler(|url| url == "about:blank" || url.starts_with("data:text/html"))
        .with_ipc_handler(move |request| {
            let _ = proxy.send_event(Action::Page(generation, request.body().clone()));
        })
        // Wry owns and destroys the native container in child mode.
        .with_bounds(bounds(window))
        .build_as_child(window)
}

pub fn bounds(window: &Window) -> wry::Rect {
    let size=window.inner_size();
    wry::Rect {
        position: wry::dpi::PhysicalPosition::new(0,0).into(),
        size: wry::dpi::PhysicalSize::new(size.width,size.height).into(),
    }
}
