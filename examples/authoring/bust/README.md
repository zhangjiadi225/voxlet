# Multi-view calibration study

The public fixture contains a 32-point control rig, its motion checks, and the measurement settings. Run the following from the repository root with a development CLI.

```sh
cargo build -p voxlet-cli
node examples/authoring/bust/verify-p1.mjs --template-only
```

The template check builds the rig, verifies the declared checks and clip times, and inspects the compiled scene. It requires no source images. Set `VOXLET_BIN` to use a different development executable.

## Local study

The remaining scripts target one local study. They require its private `calibration.json`, `courier.json`, `courier.png`, and `courier-near.png` beside this file. Keep these files and all review outputs local. The original artwork, reconstruction, and approval records are excluded from the repository and Studio builds.

In Studio, choose **Calibrate → Open local calibration** and select the manifest, source, and both atlases together. The [project loader](../../../apps/studio/src/features/viewport/calibration/project.ts) reads file names from the selected set. The manifest specifies the source file, entity, initial framing, fixed camera and render settings, and the role, crop, content ID, timestamp and landmarks of each view. Studio stores saved revisions in the current browser. Playback uses the compiled surface and motion data. The reference layer remains separate.

With the original local inputs, FFmpeg, and a working GPU, run the following from the repository root.

```sh
node examples/authoring/bust/verify-p1.mjs --render
node examples/authoring/bust/verify-detail.mjs
node examples/authoring/bust/verify-repair.mjs --exercise-recovery
```

The first command compares nine angles across six settings. The second checks repeatability and reports possible fine-line loss. The third tests a bounded local edit and runs confirmation and restore only on a disposable copy. The review project remains pending. Each run uses a fresh directory under `target/p1-qa/`.

The study-specific reconstruction script reads the seven fitting views. Both 45° views are reserved for evaluation. To inspect a reconstruction without replacing the frozen source, pass an explicit output file such as `node examples/authoring/bust/reconstruct.mjs target/rebuilt-study.json`.
