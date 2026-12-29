import { useState } from 'react';
import { ArrowRight, Check, ChevronLeft, House, Footprints, Sun, Trash2, Plus } from 'lucide-react';
import { accents } from '../world/change.ts';
import {
  biomeNames,
  itemNames,
  itemUses,
  weatherNames,
  speciesNames,
  type World,
  type Command,
  type Character,
  type House as Dwelling,
  type Item,
} from '../world/schema.ts';
import { contents, here, sites } from '../world/space.ts';

export type Run = (command: Command, review?: boolean) => void;
const keys = <T extends object>(o: T) => Object.keys(o) as Array<keyof T & string>;

function Color({ label, value, onChange }: { label: string; value: string; onChange: (s: string) => void }) {
  return (
    <label className="inline">
      {label}
      <input type="color" value={value} onChange={(e) => onChange(e.target.value)} />
    </label>
  );
}
export function EditResident({ current, run }: { current: Character; run: Run }) {
  const [p, set] = useState(current);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        run({ op: 'resident', ...p }, true);
      }}
    >
      <label>
        名字
        <input maxLength={28} required value={p.name} onChange={(e) => set({ ...p, name: e.target.value })} />
      </label>
      <div className="pair">
        <label>
          形象
          <select
            value={p.species}
            onChange={(e) => set({ ...p, species: e.target.value as Character['species'] })}
          >
            {keys(speciesNames).map((k) => (
              <option key={k} value={k}>
                {speciesNames[k]}
              </option>
            ))}
          </select>
        </label>
        <label>
          性格
          <select
            value={p.personality}
            onChange={(e) => set({ ...p, personality: e.target.value as Character['personality'] })}
          >
            <option value="curious">好奇</option>
            <option value="shy">内向</option>
            <option value="gentle">温柔</option>
            <option value="playful">活泼</option>
          </select>
        </label>
      </div>
      {p.sprite && (
        <button type="button" onClick={() => set({ ...p, sprite: null })}>
          恢复自动生成的身体
        </button>
      )}
      {p.accessory && (
        <button type="button" onClick={() => set({ ...p, accessory: null })}>
          摘下自定义配饰
        </button>
      )}
      <label>
        花纹
        <select
          value={p.pattern}
          onChange={(e) => set({ ...p, pattern: e.target.value as Character['pattern'] })}
        >
          <option value="plain">纯色</option>
          <option value="stripe">条纹</option>
          <option value="spots">斑点</option>
        </select>
      </label>
      <Color label="毛色" value={p.coat} onChange={(coat) => set({ ...p, coat })} />
      <label className="inline">
        戴围巾
        <input
          type="checkbox"
          checked={!!p.scarf}
          onChange={(e) => set({ ...p, scarf: e.target.checked ? '#cc544a' : null })}
        />
      </label>
      {p.scarf && <Color label="围巾颜色" value={p.scarf} onChange={(scarf) => set({ ...p, scarf })} />}
      <label>
        耳朵大小
        <input
          type="range"
          min={0}
          max={4}
          value={p.ears}
          onChange={(e) => set({ ...p, ears: +e.target.value })}
        />
      </label>
      {!['panda', 'rabbit', 'bear'].includes(p.species) && (
        <label>
          尾巴长度
          <input
            type="range"
            min={0}
            max={4}
            value={p.tail}
            onChange={(e) => set({ ...p, tail: +e.target.value })}
          />
        </label>
      )}
      <button className="primary">
        预览形象
        <ArrowRight />
      </button>
    </form>
  );
}

const houseStyles = { cedar: '暖木', moss: '青苔', ocean: '海风', rose: '蔷薇', midnight: '星月' };
export function EditHouse({ current, run }: { current: Dwelling; run: Run }) {
  const [h, set] = useState(current);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        run({ op: 'house', ...h }, true);
      }}
    >
      <label>
        家的名字
        <input required maxLength={28} value={h.name} onChange={(e) => set({ ...h, name: e.target.value })} />
      </label>
      <label>
        风格
        <select
          value={h.style}
          onChange={(e) => {
            const style = e.target.value as Dwelling['style'];
            set({ ...h, style, accent: accents[style] });
          }}
        >
          {keys(houseStyles).map((k) => (
            <option key={k} value={k}>
              {houseStyles[k]}
            </option>
          ))}
        </select>
      </label>
      {h.wallpaper && (
        <button type="button" onClick={() => set({ ...h, wallpaper: null })}>
          揭下自定义墙纸
        </button>
      )}
      <Color label="窗帘与家具主色" value={h.accent} onChange={(accent) => set({ ...h, accent })} />
      <div className="pair">
        <label>
          墙面
          <select value={h.wall} onChange={(e) => set({ ...h, wall: e.target.value as Dwelling['wall'] })}>
            <option value="timber">木板</option>
            <option value="brick">砌砖</option>
            <option value="plaster">灰泥</option>
          </select>
        </label>
        <label>
          窗型
          <select
            value={h.window}
            onChange={(e) => set({ ...h, window: e.target.value as Dwelling['window'] })}
          >
            <option value="wide">大窗</option>
            <option value="arch">拱窗</option>
            <option value="pair">双窗</option>
          </select>
        </label>
      </div>
      <label>
        默认天气
        <select
          value={h.weather}
          onChange={(e) => set({ ...h, weather: e.target.value as Dwelling['weather'] })}
        >
          {keys(weatherNames).map((k) => (
            <option key={k} value={k}>
              {weatherNames[k]}
            </option>
          ))}
        </select>
      </label>
      <button className="primary">
        预览改造
        <ArrowRight />
      </button>
    </form>
  );
}

export function Trip({ world: w, run }: { world: World; run: Run }) {
  const [name, setName] = useState('');
  const place = here(w);
  return (
    <>
      {place && (
        <button className="primary" onClick={() => run({ op: 'travel', to: 'home' })}>
          <House />
          回到{w.home?.name}
        </button>
      )}
      <h3>去一个新地方</h3>
      <label>
        给新地点取名
        <input
          maxLength={28}
          placeholder="留空让伙伴来取"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
      </label>
      <div className="tiles">
        {keys(biomeNames).map((biome) => (
          <button
            key={biome}
            onClick={() => run({ op: 'explore', biome, name: name.trim() || undefined }, true)}
          >
            <Plus />
            {biomeNames[biome]}
          </button>
        ))}
      </div>
      {w.places.length > 0 && <h3>走过的地方</h3>}
      {w.places.map((p) => (
        <button
          className="row"
          key={p.id}
          disabled={p === place}
          onClick={() => run({ op: 'travel', to: p.id })}
        >
          <Footprints />
          {p.name}
          <small>
            {p === place
              ? '就在这里'
              : '从' + (w.places.find((a) => a.id === p.parent)?.name ?? w.home?.name) + '出发'}
          </small>
        </button>
      ))}
    </>
  );
}

export function Arrange({ world: w, run }: { world: World; run: Run }) {
  const [selection, setSelection] = useState<{ kind: Item['kind']; item?: Item }>();
  const items = contents(w);
  const coast = ['sea', 'lake'].includes(here(w)?.biome ?? '');
  if (selection)
    return (
      <>
        <button onClick={() => setSelection(undefined)}>
          <ChevronLeft />
          全部物品
        </button>
        <EditObject world={w} run={run} {...selection} />
      </>
    );
  return (
    <>
      <h3>添一件</h3>
      <div className="tiles">
        {keys(itemNames)
          .filter((kind) => kind !== 'pier' || coast)
          .map((kind) => (
            <button key={kind} onClick={() => setSelection({ kind })}>
              <Plus />
              {itemNames[kind]}
            </button>
          ))}
      </div>
      {items.length > 0 && (
        <h3>
          已布置 · {items.length} / {sites.length}
        </h3>
      )}
      {items.map((item) => (
        <div className="row" key={item.id}>
          <span>{item.name}</span>
          <button onClick={() => run({ op: 'use', id: item.id })}>{itemUses[item.kind]}</button>
          <button onClick={() => setSelection({ kind: item.kind, item })}>调整</button>
        </div>
      ))}
      <h3>
        <Sun /> 此刻的天气
      </h3>
      <div className="tiles">
        {keys(weatherNames).map((weather) => (
          <button key={weather} onClick={() => run({ op: 'atmosphere', weather })}>
            {weatherNames[weather]}
          </button>
        ))}
      </div>
      <p>半小时后恢复家的默认天气。</p>
    </>
  );
}

function EditObject({
  world: w,
  kind,
  item,
  run,
}: {
  world: World;
  kind: Item['kind'];
  item?: Item;
  run: Run;
}) {
  const items = contents(w);
  const [slot, select] = useState(
    item?.slot ?? [1, 3, 0, 2, 4, 7, 5, 6].find((n) => !items.some((i) => i.slot === n))
  );
  const [name, setName] = useState(item?.name ?? itemNames[kind]);
  const [color, setColor] = useState(item?.color ?? here(w)?.accent ?? w.home!.accent);
  const [variant, setVariant] = useState<Item['variant']>(item?.variant ?? 'simple');
  const [use, setUse] = useState(!item);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        const patch = { name, slot, color, variant };
        run(item ? { op: 'edit', id: item.id, ...patch } : { op: 'furnish', kind, ...patch, use }, true);
      }}
    >
      <label>
        名字
        <input required maxLength={28} value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      <Color label="颜色" value={color} onChange={setColor} />
      {['chair', 'bench', 'table'].includes(kind) && (
        <label>
          形状
          <select value={variant} onChange={(e) => setVariant(e.target.value as Item['variant'])}>
            <option value="simple">方正</option>
            <option value="round">圆润</option>
            {kind !== 'table' && <option value="carved">雕花</option>}
          </select>
        </label>
      )}
      <h3>放在哪里</h3>
      <div className="slots">
        {sites.map((_, i) => {
          const taken = items.find((a) => a.slot === i && a.id !== item?.id);
          return (
            <button
              type="button"
              key={i}
              aria-pressed={i === slot}
              disabled={!!taken}
              onClick={() => select(i)}
            >
              {taken?.name ?? (i === slot ? <Check /> : (i < 4 ? '后排' : '前排') + ((i % 4) + 1))}
            </button>
          );
        })}
      </div>
      {!item && (
        <label className="inline">
          放好后{itemUses[kind]}
          <input type="checkbox" checked={use} onChange={(e) => setUse(e.target.checked)} />
        </label>
      )}
      <button className="primary" disabled={slot === undefined}>
        {slot === undefined ? '已经摆满了' : '预览摆放'}
        <ArrowRight />
      </button>
      {item && (
        <button className="danger" type="button" onClick={() => run({ op: 'remove', id: item.id }, true)}>
          <Trash2 />
          收起这件物品
        </button>
      )}
    </form>
  );
}
