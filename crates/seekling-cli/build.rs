#[path = "../../res/resources.rs"]
mod resources;

fn main() {
    resources::embed("sf.exe", "Seekling command line", "res/sf.manifest", None);
}
