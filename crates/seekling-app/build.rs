#[path = "../../res/resources.rs"]
mod resources;

fn main() {
    resources::embed("Seekling.exe", "Seekling", "res/app.manifest", Some("res/app.ico"));
}
