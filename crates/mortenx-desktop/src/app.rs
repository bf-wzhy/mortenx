//! GPUI application shell (placeholder; replaced in the UI commit).
use gpui_kit::*;

struct Placeholder;
impl Render for Placeholder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child("mortenx desktop")
    }
}

pub fn run() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Placeholder))
                .detach_and_log_err(cx);
        });
}
