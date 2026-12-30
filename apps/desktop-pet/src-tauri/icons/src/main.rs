// Browser previews need the same multi-resolution icon before Tauri is built.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    voxlet_pet_icons::generate(voxlet_pet_icons::Target::Browser)
}
