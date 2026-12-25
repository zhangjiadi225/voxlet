# 青丘小九尾 (`shanhai-jiuwei`) — Voxlet Official Mascot Pack

> **License:** **MIT** (100% original artwork inspired by public-domain *Shan Hai Jing* / 《山海经》 mythology). Safe for commercial and non-commercial use in apps, games, and AI companions.

An official 2D + 2.5D hybrid pixel mascot pack crafted in a **bright Song-Dynasty mineral palette** with colored indigo-slate/umber outlines (zero harsh pure-black borders), inspired by classic Nintendo DS Gen 4/5 creature sprites.

## Contents

- **Main Sprite (`shanhai_jiuwei_card`)**: 20 lossless `131×128` RGBA8 frames (`cards/shanhai_jiuwei_f00.png`..`f19.png`), `true_color: true`, aligned to a shared ground baseline across all actions.
- **2.5D Emissive Foxfire Layers** (palette-indexed for dynamic nighttime glow):
  - `foxfire_jade_card` (`cards/foxfire_jade.png`, `15×24`) — foreground 2.5D depth layer (`y = -1.8`), emissive slots `10–12` (`180–245`).
  - `foxfire_gold_card` (`cards/foxfire_gold.png`, `14×22`) — background 2.5D depth layer (`y = +1.8`), emissive slots `13–15` (`185–248`).
- **Multi-Bone Rig (`rigs/shanhai_jiuwei_rig.rig.json`)**: Pairs razor-sharp `StepHold` doubled keyframes on `sprite_body` (zero cross-fade ghosting) with smooth `EaseInOutSine` parallax & roll motion on both foxfire layers (`art_tick_hz: 0`).
- **Showcase Stage**: [`examples/scenes/shanhai-jiuwei-stage/scene.json`](../../scenes/shanhai-jiuwei-stage/scene.json)

## Action Clips (`shanhai_jiuwei_rig`)

| Clip ID | Duration | Frames | Description |
| :--- | :---: | :---: | :--- |
| `idle` | `1000 ms` | `0–3` | Calm breathing, soft blink, tail sway; counter-phase bobbing jade & gold foxfire |
| `thinking` | `1000 ms` | `4–7` | Head tilt, paw-to-chin tap, thought dots `1→2→3→2`; jade foxfire orbits above head |
| `working` | `800 ms` | `8–11` | Fast-tapping ice-cyan mini-keyboard with golden sparks; jade wisp hovers near keys, gold wisp balances rear-left |
| `celebrate` | `800 ms` | `12–15` | Anticipation crouch → joyful hop (`^ ^` eyes, stars, pink heart) → landing; vertical jump lift + surging foxfire |
| `sleep` | `1400 ms` | `16–19` | Curled snugly in tails with breathing & `z Z`; both wisps lower beside fox as gentle night-lights |

## Build & Visual QA

```bash
./target/release/voxlet check examples/packs/shanhai-jiuwei/pack.json
./target/release/voxlet build examples/scenes/shanhai-jiuwei-stage/scene.json --out target/shanhai-jiuwei-stage.vxc
./target/release/voxlet check target/shanhai-jiuwei-stage.vxc
./target/release/voxlet render-qa target/shanhai-jiuwei-stage.vxc --out target/qa \
  --width 520 --height 520 --upscale 1 --clip idle
```

## Usage Snippet

```tsx
import { VoxletView } from '@voxlet/react-native'; // or <VoxletStage /> from '@voxlet/web'

export function JiuweiCompanion({
  state,
}: {
  state: 'idle' | 'thinking' | 'working' | 'celebrate' | 'sleep';
}) {
  return (
    <VoxletView
      style={{ width: 200, height: 200 }}
      bundleUri="file:///.../shanhai-jiuwei-stage.vxc"
      packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: state }}
    />
  );
}
```
