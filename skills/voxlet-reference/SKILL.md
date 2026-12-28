---
name: voxlet-reference
description: Analyze a supplied Voxlet brief, character still, sprite sheet or clip before creating or revising an asset or scene. Use to preserve identity, grip, scale, framing, timing, material response or a specific moment across drawings and views.
---

# Read the reference

Start with the user's intended effect and the decisions they already approved. Keep those decisions visible when comparing drafts. If the source cannot be viewed, say which evidence is missing. Work from accessible inputs without presenting an inferred action as observed.

## Extract the evidence that changes the build

- Watch a full cycle once. Mark changes in attention, preparation, first contact, direction reversal, transformation and release. Sample **both sides** of cuts and occlusions. For a still, separate what the image establishes from motion you are proposing.
- Measure in frame-relative units. Record the subject's screen bounds, orientation, contact point, visible depth order, negative space and relative scale at the moments that matter. Compare a fixed landmark with a moving one to distinguish a moving camera from moving objects.
- Note how the eye finds the subject. Compare silhouettes, contrast, specular response, edge density and changes in lighting. Check if a change is tied to a surface, a light, a backdrop or the camera. A single frame rarely settles this.
- Keep a short table of time, observed event, interpretation and a testable decision. Use actual timestamps from the clip. Flag uncertainty and trim entries that do not affect the work.

## Lock a measurable view

For a reconstruction, label two well-separated fixed landmarks and at least one independent check point. Store the original image dimensions, crop origin, pixel coordinates (x right, y down), view, pose and time. Fit translation and uniform scale once using the fixed pair. Use the ratio of the two distances for scale. Record the residual vector at the independent point. Keep roll fixed unless the reference establishes camera roll. Recentring each crop or scaling x and y separately can hide the error the user cares about.

Record each important dimension with a name, value, unit, evidence and owner. For example, a measured eave span belongs to a roof section, an inferred depth remains adjustable, and the approved door clearance belongs to the entrance. Keep observed, inferred and intentionally stylized values distinct. Use the same named landmarks in the front, oblique and side views. A hidden surface has no measured color.

For a calibrated project, inspect `calibration_deviation` at the same revision, representation, action, time and point budget. Use `fitting_mode:true` to keep holdout views out of tuning. Read anchor deltas, contour overlap, occlusion order, broken lines and unknown items separately. A missing observation supplies no pass. Reserve an unseen angle or beat for review. The guarded `propose_calibration` path needs complete reports with `fitting_mode:false` when supplying deviations. Preserve both report identities and review any regressions before acceptance.

## Carry a design across drawings

When extending an approved design, keep the original at its native size alongside the working copy. Identify the source revision, view, canvas, intended display height and fixed reference points. An explicit target takes precedence over a style preset. Use the approved art for appearance and a separate performance clip for movement when the brief assigns those roles.

- **Read the silhouette twice.** At delivery size, find the gesture and the gaps that make it legible. Enlarge pixel art with nearest sampling and follow each hand to its shoulder and each foot to its hip. Record actor left/right separately from screen side and near/far. Trace a held object end to end, including where it disappears behind the body. Note grip order, attachment points and which limb passes in front.
- **Choose useful comparisons.** Pick a stable feature such as a helmet rim to compare scale in like views. Record a proportion, a distinct color boundary and any asymmetric detail that could switch sides. Use another landmark if the first turns away. Crouching changes visible height. Foreshortening changes apparent handle length. A shadow or trailing coat can sit below the foot.
- **Recover motion from video.** Find the last supported pose, first airborne pose, first renewed contact and release where relevant. Compare successive contacts of the same foot for a full stride. Separate camera movement using a fixed background point. Keep source times and the uncertainties introduced by cuts, blur or hidden limbs. For a still, propose these moments explicitly.

Pass on only the facts that affect the next drawing. For example, “At 0.42 s the red cuff is nearest the handle end. At 0.50 s the grip is hidden. Keep that hand on the end through the lift as a proposed constraint, then inspect its reappearance.” Reuse existing part IDs and anchors when confirmed. Leave unseen surfaces and ambiguous ownership open.

## Convert observations into a plan

Choose the smallest set of independently controllable parts. Separate pose, camera, shading and reveal timing. A moving light across a rigid silhouette usually needs a material or light track. A visible change in parallax may need depth. Preserve user-provided artwork and its provenance. Build original assets for references supplied only as inspiration.

For an image to be edited, identify the masks, pivots and newly exposed regions needed. Use [reviewed planes or a configured provider](../../docs/MODEL_PLANES.md) and inspect inferred regions separately. For animation pass the events and constraints to [motion design](../voxlet-motion/SKILL.md). Compare the result at matched moments with [visual QA](../voxlet-visual-qa/SKILL.md).
