# Voxlet 4-View Sprite-Stacking Specification

## 1. Orthographic Carving Formula

Each sprite is stored as four `16×16` ASCII matrices: `front`, `back`, `side`, `top`.
For every 3D voxel coordinate `(x, y, z)` where `x ∈ [0..15]`, `y ∈ [0..15]`, `z ∈ [0..15]` and `r = 15 - z`:

```text
solid(z, y, x) =
  front[r][x]     != '.'  AND
  back[r][15 - x] != '.'  AND
  side[r][y]      != '.'  AND
  top[y][x]       != '.'
```

Because intersection is `AND`, any mismatch in silhouette height (`r`) or depth (`y`) across views carves away voxels unexpectedly.

## 2. Structural Integrity Gates

1. **Back-Projection IoU (`meanIoU >= 0.85`, target `>= 0.90`)**
   - Re-project the 3D occupancy volume back onto all 4 planes (`front`, `back`, `side`, `top`) and measure Intersection over Union against the input ASCII views.
   - Common failure cause: ears/antennas drawn in `front` (`x = 2..4`, `r = 1..2`), with matching pixels forgotten in `top[y][x]` or `side[r][y]`.
2. **Zero Stray Voxels (`strayVoxelCount === 0`)**
   - 6-connected component analysis in 3D space must yield a single connected solid volume (no floating antennas or detached feet).
   - If you want twin feet (`x=4..5` and `x=10..11`), connect them upward into a unified torso by row `r <= 12`.
3. **Ground Anchor (`z <= 2`)**
   - Keep row `15` empty (`.`) so the outer silhouette stroke never clips against the bottom frame, and ensure feet/base reach rows `13–14`.
4. **Expression Backing (`z = 7..10, x = 5..10`)**
   - Sprites with `supportsExpression: true` need solid backing behind the facial band so runtime L2 expressions (`happy`, `alert`, `dizzy`, `laser`) align cleanly.

## 3. Semantic Color Slots & Dual-Theme Contrast

Always design views with semantic characters rather than hex values:

| Slot | Meaning | Light Mode Contrast Rule | Dark Mode Contrast Rule |
| :--- | :--- | :--- | :--- |
| `o` | Outer ink / trim | Near-black (`#111113` or dark hue) | Deep dark outline (`#09090b`) |
| `b` | Primary body | Rich mid-dark tone (`#27272a` or saturated mid) so 24pt never washes out on white | Bright crisp ceramic (`#f4f4f5` or vivid pastel) |
| `s` | Underside / shadow | Darker shade of `b` | Muted shade of `b` |
| `h` | Top rim highlight | Distinct lighter top band of `b` | Pure bright specular (`#ffffff`) |
| `a` | Accent badge/antenna | High-chroma accent (`#10b981`, `#38bdf8`) | High-chroma luminous accent |
| `e` | Eyes / screen glass | Crisp bright or high-contrast dark relative to `b` | Deep dark eye or glowing visor |
