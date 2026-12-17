#![windows_subsystem = "windows"]
use tao::{dpi::LogicalSize, event_loop::{ControlFlow, EventLoop}, window::WindowBuilder};
use wry::WebViewBuilder;
fn main() {
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new().with_title("Waves bench")
        .with_inner_size(LogicalSize::new(390.,228.)).with_decorations(false)
        .build(&event_loop).unwrap();
    let view = WebViewBuilder::new()
        .with_html(include_str!("../page.html"))
        .with_ipc_handler(|request| {
            if request.body() == "ready" { std::fs::write("ready.txt", "ready").unwrap(); }
        })
        .build(&window).unwrap();
    event_loop.run(move |_, _, flow| {
        let _keep = (&view,&window);
        *flow = ControlFlow::Wait;
    });
}
