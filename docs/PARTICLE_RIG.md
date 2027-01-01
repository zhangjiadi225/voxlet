# Particle Rig Authoring (`.vxrig`)

Use the `voxlet` CLI with Python 3.9+, `Pillow`, and `numpy`. The recipe compiler also needs `scipy`.

| Starting material | Command option | Result |
| --- | --- | --- |
| One `source.png` and a [recipe](./PARTICLE_RIG_RECIPES.md) with part contours | `--recipe recipe.json` | A particle rig with the annotated parts and motion controls |
| Existing layers and a recipe omitting `parts` | `--recipe recipe.json` | The same layer ownership with newly compiled motion |
| Existing layers and exported motion | `--motion motion.json` | A rig with the supplied motion |
| Existing layers only | Neither option | An editable static rig |

## 1. Input Asset Layout

`source.png` must be a straight RGBA8 PNG. For a recipe with inline `parts`, place just `source.png` in `assets/`. The recipe can live alongside the PNG or in a separate directory.

For a layered build, use the following layout.

```text
assets/
├── source.png
├── manifest.json
└── parts/
    ├── body.png
    └── crest.png
```

`manifest.json` schema (extra metadata fields are permitted; `sha256` is optional and, when present, must match the 64-character hex SHA-256 digest of `source.png`):

```json
{
  "width": 64,
  "height": 64,
  "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "parts": [
    {
      "index": 1,
      "id": "body",
      "file": "parts/body.png",
      "origin": [16, 20],
      "size": [32, 32],
      "count": 1024
    }
  ]
}
```

Validation rules enforced during build:

- `parts[].index` must be contiguous integers starting at `1` (`0` is reserved for empty background `""`).
- `parts[].id` must be unique and non-empty.
- `parts[].file` must be a safe relative path inside `assets/` (no path traversal).
- Part PNGs must be straight RGBA8, match `size`, stay within `[width, height]`, contain at least one non-zero alpha pixel (matching `count` when provided), never overlap on non-zero alpha pixels, and reconstruct the exact alpha channel (transparency and silhouette edges) of `source.png`. Recoloring RGB values on non-transparent pixels in part PNGs is permitted; transparent pixels (`alpha == 0`) are written as `(0, 0, 0, 0)`.

## 2. Build a `.vxrig` Asset

```bash
python3 scripts/authoring/rig assets \
  --out sample.vxrig \
  --voxlet voxlet
```

To attach pre-authored motion data, pass `--motion motion/motion.json`:

```bash
python3 scripts/authoring/rig assets \
  --out sample.vxrig \
  --voxlet voxlet \
  --motion motion/motion.json
```

To generate deformation and expression controls from the artwork and annotations, pass `--recipe`. The compiler requires SciPy for this mode.

```bash
python3 scripts/authoring/rig assets \
  --recipe recipe.json \
  --out actor.vxrig \
  --voxlet voxlet
```

- `--voxlet` defaults to `voxlet` on `PATH` (pass an explicit binary path if it is not on `PATH`).
- Static rigs start with a full-canvas local region, step 3 and no motion. Use `voxlet rig-edit` for periodic deformations or add a [recipe](./PARTICLE_RIG_RECIPES.md) to create reusable controls.
- Write changed builds to a new `.vxrig` path to avoid overwriting an asset referenced by `.vxedit` files, and see [Migrate Edits After Rebuilding](#migrate-edits-after-rebuilding).
- With `--motion`, `motion.json` must contain `{"spec": { ... }, "payload": "motion.bin"}`, where `spec` is the native `.vxrig` JSON header object and `motion.bin` stores only the motion payload (excluding base RGBA and `u16le` owners); internal offsets in `spec` remain relative to the full payload. `asset`, `size`, and `parts` must match the layers.
- The builder runs `voxlet check` on a staged file before atomically replacing `--out`.

For a color map and part counts, [inspect the assigned parts](./PARTICLE_RIG_RECIPES.md#check-the-assigned-parts) directly from the compiled file. For annotation, expression, and deformation checks, see [particle rig quality](./PARTICLE_RIG_QUALITY.md).

### Export Motion for Reuse

Extract `motion.json` and `motion.bin` from an existing `.vxrig`:

```bash
python3 scripts/authoring/rig/export_motion.py sample.vxrig exported_motion --voxlet voxlet
```

Rebuilding with the same `assets/` and `exported_motion/motion.json` is guaranteed to produce a byte-identical `.vxrig` only when all of the following hold:

- The source assets have identical bytes (same `source.png` and part PNGs).
- The original `.vxrig` used a compact canonical JSON header (UTF-8 without extra whitespace, matching `separators=(",", ":")`).
- Transparent pixels (`alpha == 0`) in the original `.vxrig` have zeroed RGB (`(0, 0, 0, 0)`).

### Migrate Edits After Rebuilding

The authoring tools record the SHA-256 of `source.png` in `asset`. This identifier and the pixel coordinates identify each particle. Layers or recipe contours determine which part owns it. Normal `load` checks both `asset` and the digest of the exact `.vxrig` file.

When you rebuild from the same image, keep the original rig and project together. Run the following offline command to transfer the edits to a new project.

```bash
voxlet rig-edit actor-v2.vxrig --out edit-dir --migrate actor-v1.vxrig look.vxedit look-v2.vxedit
```

Both project names are filenames inside `--out`. The destination must be new. The filesystem must support hard links so the tool can publish the completed file without overwriting an existing entry. The two projects remain independent.

Migration validates the source project against the old rig. The rigs must have the same recorded `asset`, canvas size, channel names and ranges, and ordered spring definitions. The selection and every edit anchor in the baseline, undo and redo history must retain their owning part names. Part numbers can change. A whole-part color edit also requires identical membership of that part. A brush checks membership inside its radius.

For example, changing a hair animation can preserve an iris color edit. If the edited pixel moved from the iris to the eyelash, migration reports the conflict and writes no project. Review the affected annotation or recreate the edit on the new rig. Never hand-edit the project digest.

Success prints one JSON line (`ok` true, `name`). Verify with `load` and inspect `edit-dir/loaded.png`.

```bash
printf '%s\n' '{"op":"load","name":"look-v2.vxedit","base":0,"frame":"loaded.png"}' \
  | voxlet rig-edit actor-v2.vxrig --out edit-dir
```

## 3. Minimal Runnable Example

Create a temporary `assets/` directory with Pillow, build `sample.vxrig`, and run validation and GPU QA:

```bash
TMP="$(mktemp -d)"
VOXLET="${VOXLET:-voxlet}"

python3 - "$TMP" <<'PY'
import hashlib, json, sys
from pathlib import Path
from PIL import Image

root = Path(sys.argv[1]) / "assets"
parts_dir = root / "parts"
parts_dir.mkdir(parents=True, exist_ok=True)

w, h = 64, 64
source = Image.new("RGBA", (w, h), (0, 0, 0, 0))

body = Image.new("RGBA", (32, 32), (80, 140, 210, 255))
body.save(parts_dir / "body.png")
source.paste(body, (16, 20))

crest = Image.new("RGBA", (16, 12), (235, 190, 90, 255))
crest.save(parts_dir / "crest.png")
source.paste(crest, (24, 8))

src_path = root / "source.png"
source.save(src_path)

manifest = {
    "width": w,
    "height": h,
    "sha256": hashlib.sha256(src_path.read_bytes()).hexdigest(),
    "parts": [
        {"index": 1, "id": "body", "file": "parts/body.png", "origin": [16, 20], "size": [32, 32], "count": 1024},
        {"index": 2, "id": "crest", "file": "parts/crest.png", "origin": [24, 8], "size": [16, 12], "count": 192},
    ],
}
(root / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
PY

python3 scripts/authoring/rig "$TMP/assets" --out "$TMP/sample.vxrig" --voxlet "$VOXLET"
"$VOXLET" check --json "$TMP/sample.vxrig"
"$VOXLET" render-qa "$TMP/sample.vxrig" --out "$TMP/qa"
```

`render-qa` writes the rest-pose GPU render to `"$TMP/qa/neutral.png"`.

## 4. Drive with `voxlet rig-live` (NDJSON)

`voxlet rig-live` reads one JSON request per line from `stdin` and writes one JSON reply per line to `stdout`:

```bash
printf '%s\n' \
  '{"op":"describe"}' \
  '{"op":"render","frame":"0000.png"}' \
  | "$VOXLET" rig-live "$TMP/sample.vxrig" --out "$TMP/frames"
```

Example NDJSON replies (`asset` matches the SHA-256 of `source.png` and `render_us` varies by machine):

```json
{"asset":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","channels":{},"controls":{},"ok":true,"size":[64,64]}
{"controls":{},"ok":true,"render_us":420}
```
