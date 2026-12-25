# 山海像素图鉴 (`shanhai-dex`) — Voxlet Official MIT Mascot Collection

> **License:** **MIT** (100% original pixel artwork inspired by public-domain *Shan Hai Jing* / 《山海经》 mythology). Commercial-friendly, zero trademark restrictions, zero pedestals (`chunks = 0`).

An official 2D + 2.5D hybrid pixel creature collection crafted in a **Nintendo DS Pokémon Gen 4/5 aesthetic** with **bright Song-Dynasty mineral palettes** and colored dark outlines. Every creature includes **5 full animated clips** (`idle`, `thinking`, `working`, `celebrate`, `sleep` — 20 lossless RGBA8 frames aligned to a shared baseline) paired with **2 depth-layered 2.5D emissive elemental aura cards** that glow automatically in Voxlet nighttime mode (`night_blend`).

<div align="center">

<img src="./media/shanhai_dex_10_day.png" width="100%" alt="ShanHai VoxDex Wave 1 Daylight (10 Creatures)" />
<img src="./media/shanhai_dex_10_night.png" width="100%" alt="ShanHai VoxDex Wave 1 Nighttime Emissive Auras (10 Creatures)" />

</div>

---

## Shipped Wave 1 Roster (10 Creatures · 50 Animated Clips · 200 Lossless RGBA8 Frames)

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

> The complete 30-creature specification (including all 6 elemental palettes & 12 shared 2.5D emissive aura icons under [`shared/auras/`](./shared/auras/)) lives in [`dex.json`](./dex.json) for future wave expansions.

---

## Standard 7-Clip Agent State Machine (Identical Across All Creatures)

Every rig (`creatures/<id>/rigs/<id>_rig.rig.json`) exposes the same 7 semantic clips (covering all 7 `AgentBehaviorState` states) and asymmetric left/right 2.5D emissive aura depth separation (`y = -4.2` foreground / `y = +4.4` background) so host apps can swap companions without changing any state-machine code:

| Clip ID | Duration | Behavior |
| :--- | :---: | :--- |
| `idle` | `1000 ms` | Calm breathing, soft blink, subtle sway; counter-phase 2.5D aura orbit |
| `thinking` | `1000 ms` | Curious head tilt, paw/wing/tail to chin, thought dots `1→2→3→2`; high aura orbit |
| `working` | `800 ms` | Fast-tapping miniature pixel keyboard with golden sparks; rhythmic left/right aura pulse |
| `talking` | `720 ms` | Lively conversational bounce & bend; expressive aura sway synced with Agent dialogue |
| `celebrate` | `800 ms` | Ready crouch → joyful hop (`^ ^` eyes, pixel stars & heart) → landing; upward aura spiral |
| `error` | `700 ms` | Startled recoil shake with outward warning aura jitter |
| `sleep` | `1400 ms` | Cozy curled-up nap with `z Z`; both 2.5D emissive auras lower into serene night-lights |

---

## Build & Verify Any Creature

```bash
# Example: validate, compile, and GPU-QA #06 yinglong
./target/release/voxlet check examples/packs/shanhai-dex/creatures/yinglong/pack.json
./target/release/voxlet build examples/packs/shanhai-dex/creatures/yinglong/scene.json \
  --out target/shanhai-dex/yinglong.vxc
./target/release/voxlet check target/shanhai-dex/yinglong.vxc
./target/release/voxlet render-qa target/shanhai-dex/yinglong.vxc --out target/qa/yinglong \
  --width 520 --height 520 --upscale 1 --clip idle
```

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
  state: 'idle' | 'thinking' | 'working' | 'celebrate' | 'sleep';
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
