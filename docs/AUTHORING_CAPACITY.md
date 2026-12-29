# Authoring capacity checks

These checks exercise editing and rendering through the public CLI. They create fresh projects under the output directory and leave the input files alone. The scripts never grant visual approval.

## Run from a checkout

Use development builds with the same Rust toolchain and settings. Set `BASE` to another development CLI that accepts the **same source version** as the candidate. The current inspector uses entity v5. Record both revisions and use separate Cargo target directories. Each current trace records the case, source and executable SHA-256 digests when given file paths. Identical executables can only measure repeatability. The reference pair below takes v2 input. The coverage and clearance scripts need only the current CLI. The coverage script also uses a local GPU and `ffmpeg` on the path for lossless PNG decoding.

```sh
cargo build -p voxlet-cli
V=target/debug/voxlet
CASE=scripts/authoring/axle.json
OUT=target/capacity

cargo test -p voxlet-compiler --test author_pixels sparse_drawings
cargo test -p voxlet-authoring --test session a_split_reuses
node scripts/authoring/clearance.mjs "$V" "$OUT" --render
node scripts/authoring/coverage.mjs "$V" "$CASE" "$OUT"
node scripts/authoring/profile.mjs "$BASE" "$V" "$CASE" "$OUT" 4
```

- **Drawing ownership.** Both 13 layers × 20 poses and 20 layers × 13 poses use a 256 × 256 canvas. The rest pose counts once. A translucent top layer alternates over occupied cells. Inspect the decoded colors and per-layer addresses even when consecutive uses share one of two images. The old workspace estimate rejected the latter case.
- **Split and reopen.** The [session regression](../crates/voxlet-authoring/tests/session.rs) imports two aligned layers. A foreground particle and the point behind it share a local ID. Splitting and moving the foreground keeps the covered layer reusable. Reopening the exported manifest and blocks restores both materials and reproduces the same bytes. Erasing the extracted point changes only its new owner.
- **Transfer and clearance.** The [transfer example](../examples/authoring/inspector/transfer.mjs) remaps a two-pinch wave. [Clearance](../scripts/authoring/clearance.mjs) checks contact on the drawing at beats 3 and 7 and traces the two sides of the open gap on the posed particle model. Moving the right wheel and axle together keeps all 15 previous checks green. The inner ray hits the rim first. The project must refuse acceptance, retain the active revision and reject a new scene requiring a clear path to the finger. Restoring the three original patches recovers the exact revision and all 19 checks. The good scene reopens with its checks intact. These are sampled constraints. Intersections elsewhere or between samples can still occur.
- **Local rebuilds.** The [included case](../scripts/authoring/axle.json) uses the existing inspector and checks axle clearance on a scratch copy. Moving one pin rebuilds `shaft.r`, reuses 13 other particle parts and the front drawing, then rebuilds all 14 parts independently on acceptance. A failed trial stays inspectable. The final accepted revision and outcomes must agree across binaries, including after restart.
- **Draw plans.** [Coverage](../scripts/authoring/coverage.mjs) saves the captures and images beside each `scene.vxc`. It verifies the requested action and time, the number of submitted points and the sum left when the lower-left actor is omitted. See `results.json` for the pixel comparisons. Use `voxlet render-qa` and inspect the actual scene before shipping any content.

The [profile driver](../scripts/authoring/profile.mjs) takes a case with a source path relative to the case file, an expected representation and particle count, a scratch policy, and three independent changes named `edit`, `fail` and `retry`. It alternates binary order between rounds. Each operation starts a new process. The trace includes wall time, request and response bytes, the accepted artifact, source history size and reported compiler work. Peak resident memory and CPU time are recorded where the platform supplies a compatible `/usr/bin/time`. Peak memory is the largest single CLI process in the measured interval.

The optional `grid` in a case declares column/row pairs, spacing, vertical center, action and observation time. Use a centered, isolated subject, flat background and space for its contact shadow. The reference needs to fit 1,500,000 points. These image thresholds describe this diagnostic setup only.

## Reference run on 2026-12-26

Apple M4, macOS 26.6.2, Metal, Rust 1.100.1 and Node 24.21. Development builds of `881db58` and `fe16390` used identical inputs. The large point workload was a separate editable source at revision `9ab908064bce5e31`. Its art is external to these scripts. The included 91,294-point inspector exercises the same drivers with a different workload.

To repeat the historical inspector comparison, use CLIs from `881db58` and `fe16390`. Extract the driver, case and v2 source together. The external 42,022-point workload is not included.

```sh
OLD=$(mktemp -d)
git archive bc43c00a138ed377fa041b12decc13d433233311 scripts/authoring examples/authoring/inspector > "$OLD/inputs.tar"
tar -xf "$OLD/inputs.tar" -C "$OLD"
node "$OLD/scripts/authoring/profile.mjs" "$BASE_881DB58" "$CLI_FE16390" "$OLD/scripts/authoring/axle.json" "$OLD/traces" 4
```

### Surface retention

Each grid was rendered at 0°, 90° and 180° with orthographic pitch 0.32 radians. The projected cell widths were 256, 128 and 32 pixels. Each comparison used the same camera, size, pose and a full-particle reference from the current renderer. The ordinary budget was 650,000 points. A second run requested full detail within that same budget.

| Workload | Instances | Full points | Default points at 256 px | Missing blocks on main | Missing blocks after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Explicit points, rest | 15 | 630,330 | 630,330 | 0 / 10,800 | 0 / 10,800 |
| Explicit points, rest | 16 | 672,352 | 650,000 | 96 / 11,520 | 0 / 11,520 |
| Explicit points, rest | 32 | 1,344,704 | 650,000 | 8,928 / 23,040 | 0 / 23,040 |
| Inspector, `wave.r` at 300 ms | 6, 8, 16 | 547,764 to 1,460,704 | 547,764 to 650,000 | unmeasured | 0 / 12,660 |

A pixel is foreground when any RGBA channel differs from the corner by more than 12. Split each cell into squares of side `max(4, cell / 16)`. Include a square if it has at least that many foreground pixels. A square is missing when none of its reference foreground has a match within one pixel in either axis in the same cell. Shadows can contribute to these masks. Coverage cannot certify color, topology or motion continuity.

For 32 objects at 256 pixels facing forward, the exact foreground intersection over union increased from 49.71% to 98.96%. Across all 27 automatic-detail views the minimum was 95.96% for the explicit points and 92.95% for the inspector. At 32 pixels the automatic tier used 288,960 points for 32 objects. Small details change. The maximum view-average absolute error in the largest differing channel on reference foreground reached 27.31 of 255 at that size.

Omitting one object used to change 198,165 pixels outside its tile by more than one channel level over the 27 explicit-point views. The new run had zero above one and 21 differing by one. The inspector had zero differing outside the omitted tile. The full-detail request also lost zero blocks for either workload. A separately sampled handle opening was clear from front and back at 128 and 256 pixels.

### Editing the 42,022-point source

The case painted one handle point, added a point blocking the opening in an independent trial, then retried with a different paint edit. A ray through the opening and two probes into the vessel were held fixed. Both CLIs produced the expected pass, fail, pass decisions in every round and reopened revision `42644c4c37bd0e05`. Each new trial reused the 38,872-point body and regenerated the 3,150-point handle. Acceptance rebuilt both parts. The baseline exposed no per-part counters.

| Operation | Main seconds | Current seconds | Main peak MiB | Current peak MiB |
| --- | ---: | ---: | ---: | ---: |
| Create, separate from trace | 3.042 | 4.602 | 195.6 | 145.0 |
| Open | 1.300 | 0.899 | 75.8 | 63.4 |
| Edit | 4.992 | 2.584 | 182.6 | 107.5 |
| Failed edit | 4.820 | 2.535 | 181.7 | 106.8 |
| Retry | 5.283 | 2.341 | 182.3 | 107.7 |
| Accept | 4.495 | 2.860 | 140.1 | 81.6 |
| Reopen | 1.246 | 0.804 | 76.3 | 63.9 |
| **Open through reopen** | **22.070** | **12.574** | **183.5** | **108.0** |

Medians come from four interleaved pairs. Total elapsed times in seconds were [81.455, 22.359, 20.457, 21.780] and [13.705, 14.278, 11.443, 10.449]. All samples are included. Total median CPU seconds were 20.260 and 11.005. Eight additional alternating create-only pairs measured 3.58 and 3.23 seconds. Creation was sensitive to machine load and showed no consistent speedup. The traces exclude model calls and rendering.

The editable `sources/` histories occupied 85,402,227 and 5,705,855 bytes. This excludes playback artifacts, maps and journals. The six CLI requests and replies grew from 10,966 to 13,535 bytes with the new evidence.

### Host boundaries

The WebAssembly compiler ran in Node. A local bridge shim connected the React Native wrapper to the native compiler through the C interface. The same compact document was sent for both. Counts are UTF-8 JSON bytes. Binary exports travel separately.

| Platform | Three stateless trial requests / responses | Initial chunk upload | Three session trial requests / responses |
| --- | ---: | ---: | ---: |
| Web | 16,527,803 / 26,373,256 | 6,041,159 | 704 / 13,385 |
| Native | 16,527,881 / 26,373,439 | 6,048,764 | 839 / 13,568 |

The initial upload used 169 messages. Sending the indented source instead took 652 messages and about 22.6 MB. Keep sessions open for repeated edits. Check the first upload cost for short operations.

Both hosts rejected the bad trial and stale revisions, accepted the same retry, exported it, and reopened with the same checks. Compressed bytes differed between targets. Decoded scene and pack fields matched, and the three ordered review PNGs were byte-identical on the same Metal renderer. Ordinary playback screenshots showed small differences even across repeated renders of the same native export. This exercise does not measure browser or phone rendering, transport latency on a device, or sustained frame rate.
