use std::fs;
use std::path::Path;

// Tauri's context macro and the Linux bundler require PNGs. The existing
// macOS icon already contains these exact representations in its chunks.
fn prepare_icons() {
    println!("cargo:rerun-if-changed=icons/icon.icns");
    let icons = Path::new("gen/icons");
    fs::create_dir_all(icons).expect("create generated icon directory");
    let mut chunks = &include_bytes!("icons/icon.icns")[8..];
    let mut extracted = 0;
    while !chunks.is_empty() {
        let len = u32::from_be_bytes(chunks[4..8].try_into().unwrap()) as usize;
        assert!((8..=chunks.len()).contains(&len), "invalid ICNS chunk");
        let (chunk, rest) = chunks.split_at(len);
        chunks = rest;
        let name = match &chunk[..4] {
            b"ic11" => "32x32.png",
            b"ic07" => "128x128.png",
            b"ic13" => "128x128@2x.png",
            _ => continue,
        };
        let file = icons.join(name);
        let png = &chunk[8..];
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "invalid {name}");
        println!("cargo:rerun-if-changed={}", file.display());
        if fs::read(&file).as_deref().ok() != Some(png) {
            fs::write(file, png).expect("extract PNG from icon.icns");
        }
        extracted += 1;
    }
    assert_eq!(extracted, 3, "missing expected icons in icon.icns");
}

fn main() {
    prepare_icons();
    tauri_build::build();
}
