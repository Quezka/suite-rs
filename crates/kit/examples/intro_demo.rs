//! cargo run -p quezka-kit --example intro_demo -- out.png : the start-up screen over an empty window
struct Demo(quezka_kit::intro::Intro);
impl quezka_kit::App for Demo {
    fn ui(&mut self, ui: &mut egui::Ui, _th: &quezka_kit::Tokens) {
        self.0.show(ui.ctx());
    }
}
fn main() -> Result<(), String> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "intro.png".into());
    let intro = quezka_kit::intro::Intro::new("Tidings", "The same story from every side", egui::Color32::from_rgb(0x93, 0x33, 0xEA),
        Some(("demo-intro", include_bytes!("../../../icons/apps/tidings.svg"))), false);
    quezka_kit::screenshot(&mut Demo(intro), [960.0, 640.0], 1.0, 3, &path)
}
