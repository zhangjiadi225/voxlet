import { Moon, Sun, X } from 'lucide-react';
import type { Exhibit } from '../../registries/featured';
import { spirits, spiritOf } from '../../registries/featured/bestiary';
import { island } from '../../registries/featured/island';
import { useI18n } from '../../shared/i18n';
import { Choice, IconButton, Motions, Scrub } from './controls';
import type { Player } from './usePerformance';

const clock = (ms: number) => Math.floor(ms / 60000) + ':' + String(Math.floor(ms / 1000) % 60).padStart(2, '0');

export function WorkControls({ work, player: p, chooseSpirit }: { work: Exhibit; player: Player; chooseSpirit:(name:string)=>void }) {
  const { tr } = useI18n();
  const daylight = <button onClick={p.changeLight} aria-pressed={p.night}>
    {p.night ? <Sun /> : <Moon />}{p.night ? work.id==='isometric'?tr('Sunset','黄昏'):tr('Day', '白昼') : tr('Night', '入夜')}
  </button>;
  const motion = <Motions current={p.effects.effect} play={p.playMotion} />;
  const phase = p.effects.effect && <div className="pg-phase">
    <Scrub label={tr('Effect progress', '特效进度')} value={p.effects.progress} change={p.holdEffect}
      start={tr('Phase', '定帧')} end={Math.round(p.effects.progress * 100) + '%'} />
    <IconButton label={tr('Restore actor', '还原角色')} action={p.effects.stop}><X /></IconButton>
  </div>;
  switch (work.id) {
    case 'qingqiu': {
      const lake=work.spirit==='lake';
      const pet=spiritOf(work.spirit ?? '');
      const all=p.adults.size===spirits.length;
      return <>
        <Choice label={lake ? tr('Lake','万灵泽') : tr(...pet.name)} value={work.spirit ?? ''} select={name=>p.switchSpirit(name,chooseSpirit)}>
          <option value="lake">{tr('Starfall Lake · All ten','万灵泽 · 十兽同游')}</option>
          {spirits.map(s=><option key={s.id} value={s.id}>{tr(...s.name)}</option>)}
        </Choice>
        {lake ? <div className="pg-actions"><button onClick={p.evolveAll}>
          {all ? tr('Return to cubs','回到幼年') : tr('Evolve all','全部进化')}</button></div> :
          <div className="pg-fox-views" role="group" aria-label={tr('View', '视角')}>
            <button aria-pressed={p.selected === 'cub'} onClick={() => p.frameFox('cub')}>{tr('Cub', '幼年')}</button>
            <button aria-pressed={!p.selected} onClick={() => p.frameFox('meeting')}>{tr('Together', '相遇')}</button>
            <button aria-pressed={p.selected === 'guardian'} onClick={() => p.frameFox('guardian')}>{tr('Adult', '成年')}</button>
          </div>}
      </>;
    }
    case 'qingming':
      return <div className="pg-actions">
        <button onClick={() => p.frameScroll('scroll')}>{tr('Panorama', '全卷')}</button>
        <button onClick={() => p.frameScroll('tour')}>{tr('Tour', '巡游')}</button>
        <Choice label={tr('View', '机位')} value="" select={p.frameScroll}>
          <option disabled value="">{tr('View', '机位')}</option>
          <option value="bridge">{tr('Rainbow Bridge', '虹桥')}</option>
          <option value="market">{tr('Market', '街市')}</option>
          <option value="wharf">{tr('Wharf', '码头')}</option>
        </Choice>
        {daylight}
      </div>;
    case 'particle':
      return <>{phase || <Scrub label={tr('Wing formation', '聚形成蝶')} value={p.pulse} change={p.changeShape}
        start={tr('Spiral', '星旋')} end={tr('Wings', '蝶翼')} />}{motion}</>;
    case 'anime':
      return <div className="pg-actions">
        <button onClick={() => p.act('jump')}>{tr('Jump', '跃起')}</button>
        <button onClick={() => p.act('fly')}>{tr('Spread wings', '展翼')}</button>
        <button onClick={() => p.act('lantern')}>{tr('Lantern', '提灯')}</button>
      </div>;
    case 'isometric':
      return <div className="pg-actions">
        {daylight}
        <button onClick={p.runTrain} aria-pressed={p.departing}>{p.departing ? tr('Reset train','列车复位') : tr('Run train','启动列车')}</button>
        {p.detail && <button onClick={p.stopFollow}>{tr('Skyline','看全城')}</button>}
      </div>;
    case 'hibit-3d': {
      const duration = p.duration.current;
      return <>
        <Scrub label={tr('Inspection time', '检视时间')} value={p.position} change={p.seek}
          start={clock(p.position * duration)} end={clock(duration)} valueText={clock(p.position * duration)} />
        <div className="pg-actions">
          <button onClick={() => p.shot(9550)}>{tr('Brushwork', '笔触')}</button>
          <button onClick={() => p.shot(15570)}>{tr('Inspect', '检视')}</button>
          <button onClick={p.changeSpeed} aria-pressed={p.fast} title={tr('Playback speed', '播放速度')}>{p.fast ? '1.6×' : '1×'}</button>
        </div>
      </>;
    }
    case 'shanhai': {
      const pet = island.find(item => item.id === p.selected);
      const all = p.adults.size === island.length;
      return <div className="pg-actions">
        <Choice label={pet ? tr(pet.en, pet.zh) : tr('Pick a pet', '选萌宠')} value={p.selected}
          select={p.selectPet}>
          <option value="">{tr('All pets', '全景')}</option>
          {island.map(item => <option key={item.id} value={item.id}>
            {tr(item.en, item.zh)}{p.adults.has(item.id) ? ' ✦' : ''}
          </option>)}
        </Choice>
        {pet && <button onClick={() => p.evolve(pet.id)}>
          {p.adults.has(pet.id) ? tr('Baby', '变幼崽') : tr('Evolve', '进化')}
        </button>}
        <button onClick={p.evolveAll}>{all ? tr('All babies', '全体还原') : tr('Evolve all', '全体进化')}</button>
      </div>;
    }
    default: return p.asset.category === '3d-voxel' ? <div className="pg-actions">{daylight}</div> : null;
  }
}
