# 山海像素图鉴 (`shanhai-dex`) — Voxlet Official MIT Mascot Collection

> **License:** **MIT** (100% original pixel artwork inspired by public-domain *Shan Hai Jing* / 《山海经》 mythology). Commercial-friendly, zero trademark restrictions, zero pedestals (`chunks = 0`).

Each `scene.json` loads a local `pack.vxpack`. The pack stores twenty lossless RGBA8 drawings, the rig for seven states, and two palette-based aura cards that glow at night. The ten stages run directly from a checkout.

---

## Shipped Wave 1 Roster (10 Creatures · 70 Animated Clips · 200 Lossless RGBA8 Frames)

| # | ID | Name | Element | 2.5D Emissive Auras | Classic Source | Pack & Stage |
| :---: | :--- | :--- | :---: | :--- | :--- | :--- |
| `#01` | `jiuwei` | **青丘小九尾** (Qingqiu Nine-Tail Fox) | 灵火 · 丹霞 | Jade & Gold Foxfire | 《南山经》青丘之山 | [`creatures/jiuwei/`](./creatures/jiuwei/) |
| `#02` | `bifang` | **毕方幼鸟** (Bifang Flame Crane) | 灵火 · 丹霞 | Jade & Gold Foxfire | 《西山经》章莪之山 | [`creatures/bifang/`](./creatures/bifang/) |
| `#03` | `danfeng` | **丹穴小凤** (Danxue Baby Phoenix) | 灵火 · 丹霞 | Jade & Gold Foxfire | 《南山经》丹穴之山 | [`creatures/danfeng/`](./creatures/danfeng/) |
| `#04` | `feiyi` | **肥遗小火蛇** (Feiyi Twin-Tail Serpent) | 灵火 · 丹霞 | Jade & Gold Foxfire | 《西山经》太华之山 | [`creatures/feiyi/`](./creatures/feiyi/) |
| `#05` | `huodou` | **祸斗小火犬** (Huodou Ember Shiba) | 灵火 · 丹霞 | Jade & Gold Foxfire | 《大荒南经》厌火国 | [`creatures/huodou/`](./creatures/huodou/) |
| `#06` | `yinglong` | **云翼小应龙** (Yinglong Cloud Dragon) | 云雷 · 青岚 | Auspicious Cloud & Lightning | 《大荒东经》有翼之龙 | [`creatures/yinglong/`](./creatures/yinglong/) |
| `#08` | `dijiang` | **帝江小团子** (Dijiang Melody Puff) | 云雷 · 青岚 | Auspicious Cloud & Lightning | 《西山经》天山 | [`creatures/dijiang/`](./creatures/dijiang/) |
| `#12` | `kun` | **北海小灵鲲** (Beihai Baby Kun) | 沧溟 · 碧水 | Aqua Bubble & Pearl Drop | 《庄子·逍遥游》北海冥灵 | [`creatures/kun/`](./creatures/kun/) |
| `#20` | `feifei` | **朏朏小狸猫** (Feifei Comfort Wildcat) | 草木 · 丰饶 | Spring Sprout & Pollen Seed | 《中山经》霍山（养之可以已忧） | [`creatures/feifei/`](./creatures/feifei/) |
| `#29` | `baize` | **白泽小玉兽** (Baize Sage Beast) | 金石 · 祥瑞 | Imperial Sun-Orb & Jade Knot | 古代瑞兽 · 通晓万物白泽 | [`creatures/baize/`](./creatures/baize/) |

[dex.json](./dex.json) describes the larger roster of 30 creatures, six elemental palettes and twelve aura designs. The ten packs above include their own aura cards.

---

## Standard 7-Clip Agent State Machine (Identical Across All Creatures)

Every [rig](./creatures/jiuwei/rigs/jiuwei_rig.rig.json) exposes the same seven `AgentBehaviorState` clips. The first aura moves in front of the creature and the other behind it. The timings below refer to these example packs. Studio builds a separate 180-frame performance from each pack.

| Clip ID | Duration | Behavior |
| :--- | :---: | :--- |
| `idle` | 1000 ms | Blink, sway and orbiting lights |
| `thinking` | 1000 ms | Tilt the head as thought bubbles rise |
| `working` | 720 ms | Tap the keyboard |
| `talking` | 760 ms | Bounce and respond |
| `celebrate` | 760 ms | Jump, cheer and land |
| `error` | 680 ms | Recoil as the lights flick out |
| `sleep` | 1360 ms | Curl up as the lights settle |

---

## Build and verify a stage

Run the following from the repository root with a development build of the CLI.

```bash
dex=examples/packs/shanhai-dex
target/debug/voxlet check "$dex/creatures/yinglong/pack.vxpack"
target/debug/voxlet build "$dex/creatures/yinglong/scene.json" --out target/yinglong.vxc
target/debug/voxlet check target/yinglong.vxc
target/debug/voxlet render-qa target/yinglong.vxc --out target/qa/yinglong \
  --width 640 --height 480 --upscale 1 --clip idle --sprite-qa
```

## Export drawings and rebuild packs

The [card reader](./extract/src/main.rs) uses `voxlet-format`. Studio and the two-seat development server build it automatically during preparation. For a single drawing, give the reader a pack, a destination directory, a zero-based card index and a frame index. This example writes `0-2.png` in the destination. Omit both indices to export every drawing, including palette cards in their daytime colours.

```bash
dex=examples/packs/shanhai-dex
out="${CARGO_TARGET_DIR:-target}"
cargo build --locked --manifest-path "$dex/extract/Cargo.toml" --target-dir "$out"
"$out/debug/shanhai-cards" "$dex/creatures/jiuwei/pack.vxpack" "$out/fox" 0 2
```

The [pack recipe](./creatures/jiuwei/pack.json) lists the local artwork filenames in drawing order. Keep those source files under `$VOXLET_ARTWORK_DIR/examples/packs/shanhai-dex/creatures/<id>/cards/`. With the full local art tree available, use the following command to replace all ten packs from the local drawings and the checked-in rig recipes. Set `VOXLET_BIN` to select another development CLI.

```bash
VOXLET_ARTWORK_DIR=/path/to/local/artwork node examples/packs/shanhai-dex/bake.mjs
```

Run the stage checks above on each changed creature. Leave `VOXLET_ARTWORK_DIR` unset for normal use so Studio and the two-seat example read the baked packs.

## Host Integration Snippet

```tsx
import { VoxletView } from '@voxlet/react-native'; // or <VoxletStage /> from '@voxlet/web'

type ShanHaiId =
  | 'jiuwei' | 'bifang' | 'danfeng' | 'feiyi' | 'huodou'
  | 'yinglong' | 'dijiang' | 'kun' | 'feifei' | 'baize';

export function ShanHaiCompanion({
  creature,
  state,
}: {
  creature: ShanHaiId;
  state: 'idle' | 'thinking' | 'working' | 'talking' | 'celebrate' | 'error' | 'sleep';
}) {
  return (
    <VoxletView
      style={{ width: 200, height: 200 }}
      bundleUri={`file:///.../shanhai-dex/${creature}.vxc`}
      packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: state }}
    />
  );
}
```
