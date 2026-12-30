import { REGALIA } from '../../registries/showcaseRegistry';
import { useI18n } from '../../shared';

export function Regalia({ value, choose }: { value: number; choose: (value: number) => void }) {
  const { tr } = useI18n();
  return <section className="vx-card">
    <strong>{tr('Outfits', '换装')}</strong>
    <div className="vx-seg" role="group" aria-label={tr('Select regalia', '选择冠饰与披风')} style={{display: 'flex'}}>
      {REGALIA.map(look => <button key={look.value} type="button" className="vx-seg-item"
        style={{flex: 1, padding: '6px 4px'}} aria-pressed={value === look.value}
        data-accent={value === look.value ? 'true' : 'false'} onClick={() => choose(look.value)}>
        {tr(look.en, look.zh)}
      </button>)}
    </div>
  </section>;
}
