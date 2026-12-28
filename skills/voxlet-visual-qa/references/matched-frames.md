# Matched frame review

Choose a full-frame view where the requested change reads, one nearby beat and an independent view. Use the [reference measurements](../../voxlet-reference/SKILL.md#lock-a-measurable-view) to align the target once. Keep the crop, light, scale and camera fixed during a comparison. For differently timed performances, first identify corresponding events. Renders of the two revisions compared by this helper must use the same actor clock.

Run [compare-frames.mjs](../scripts/compare-frames.mjs) from the skill directory with Node.js and a local FFmpeg. It accepts three equal-size PNG files and writes a new diagnostic PNG. No input is uploaded. A mask is optional. Each nonzero alpha in the mask allows a change there. Opaque black is still allowed. Use transparent pixels for areas to protect.

```sh
node scripts/compare-frames.mjs target.png approved.png candidate.png changes.png allowed.png
```

For two saved native scene directories, the following form first runs `entity query` with the same `scene_render` request on both directories. Use it when GPU rendering and saving proofs there are authorized. Set actor, camera, size and time from the actual cast and the desired event. The output includes paths and captures for both full images. The omission image returned by the engine serves a different purpose, isolating the actor's contribution.

```json
{"op":"scene_render","actor":"subject","camera":"study","time_ms":3500,"size":[960,540],"detail":"full"}
```

```sh
node scripts/compare-frames.mjs --render voxlet approved-scene candidate-scene request.json target.png changes.png allowed.png
```

The helper rejects mismatched capture fields including resolved clip, camera transform, time, size and particle budget. Verify the target's provenance separately. A matched camera cannot compensate for a changed backdrop or different display color conversion.

- Each pixel's error is the largest absolute channel difference in premultiplied RGBA, rounded to an 8-bit level. The means compare each version with the target. RGB under zero alpha is ignored.
- The map shows only changes between the two versions. Green means closer to the target, red farther away and yellow equal error. Blue takes priority for changes outside the allowed mask. Brightness is amplified fourfold for inspection. The numeric peak is unamplified.
- Check `changedBoundsInclusive` in top-left pixel coordinates and `outsideMask`. A null outside count means no mask was supplied. Repeat an unchanged capture to estimate noise. Inspect lighting, shadows and occlusions before treating every changed pixel as a source edit.
- Without a visual target use the approved frame as the target and read only the change and protection measures. Overlaying revisions cannot certify identity, composition, contact, smooth playback or approval. Inspect both full images and the motion.
