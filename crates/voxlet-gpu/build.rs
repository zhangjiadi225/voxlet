use std::{env, fs, path::PathBuf};

// Keep the source intact for diagnostics. Web delivery already compresses the
// module in transit. Native libraries ship the shader text inside the executable.
fn main() {
    println!("cargo:rerun-if-changed=src/shaders");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let web = env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "wasm32";
    let modules = [
        (
            "unified",
            concat!(
                include_str!("src/shaders/common.wgsl"),
                "\n",
                include_str!("src/shaders/chunk.wgsl"),
                "\n",
                include_str!("src/shaders/brick_dda.wgsl"),
                "\n",
                include_str!("src/shaders/grid.wgsl"),
                "\n",
                include_str!("src/shaders/card.wgsl"),
                "\n",
                include_str!("src/shaders/composite.wgsl"),
            ),
        ),
        (
            "surfel",
            concat!(
                include_str!("src/shaders/common.wgsl"),
                "\n",
                include_str!("src/shaders/surfel_projection.wgsl"),
                "\n",
                include_str!("src/shaders/surfel.wgsl"),
            ),
        ),
        (
            "surfel_morph",
            concat!(
                include_str!("src/shaders/common.wgsl"),
                "\n",
                include_str!("src/shaders/surfel_morph.wgsl"),
            ),
        ),
    ];
    for (name, source) in modules {
        let bytes = source.as_bytes();
        let path = out.join(name);
        if web {
            fs::write(path, bytes).unwrap();
        } else {
            fs::write(path, lz4_flex::compress_prepend_size(bytes)).unwrap();
        }
    }
}
