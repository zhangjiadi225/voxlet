fn main() {
    println!("cargo:rerun-if-changed=icons/app.vxpack");
    voxlet_pet_icons::generate(voxlet_pet_icons::Target::Desktop)
        .expect("generate native application icons");
    println!("cargo:rerun-if-changed=gen/icons");
    tauri_build::build();
}
