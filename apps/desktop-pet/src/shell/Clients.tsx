import type { useLocalService } from '../connection/native.ts';
import { Check, Plug, RefreshCw, X } from 'lucide-react';
type Service = ReturnType<typeof useLocalService>;

export function Clients({ service: s }: { service: Service }) {
  const { pending, links, detected, working, change } = s;
  const choices = ['Codex', 'Claude', 'Cursor'].filter(
    (name) => !links.some((l) => l.name === name && l.managed)
  );
  const connect = (name: string) => (
    <div key={name} className="client-row">
      <strong>{name === 'Claude' ? 'Claude Desktop' : name}</strong>
      <button disabled={working} onClick={() => void change('register', name)}>
        <Plug />
        连接
      </button>
    </div>
  );
  return (
    <section className="clients">
      <div className="client-row">
        <strong>{s.online ? '本机服务已开启' : '本机服务未就绪'}</strong>
        <button aria-label="刷新连接" title="刷新连接" onClick={s.retry}>
          <RefreshCw />
        </button>
      </div>
      {s.error && (
        <small className="alert" role="alert">
          {s.error}
        </small>
      )}
      {pending && (
        <section className="invitation">
          <strong>{pending.name} 请求互动</strong>
          <p>
            核对对方显示的 <bdi>{pending.code}</bdi>。允许后可查看世界、互动并在下次自动连接。
          </p>
          <div className="client-row">
            <button disabled={working} onClick={() => void change('decline', pending.id)}>
              <X />
              拒绝
            </button>
            <button disabled={working} className="primary" onClick={() => void change('accept', pending.id)}>
              <Check />
              允许
            </button>
          </div>
        </section>
      )}
      {links.map((g) => (
        <details key={g.id}>
          <summary>
            <strong>{g.name}</strong> ·{' '}
            {s.recent(g.id) ? (s.contacts[g.id].used ? '已执行请求' : '最近在线') : '已授权'}
          </summary>
          <small>
            {g.managed ? '已配置，首次使用请在客户端新开对话。' : '已允许本机客户端访问。'}
            客户端可以查看当前伙伴和世界。
          </small>
          {(
            [
              ['play', '互动与重访'],
              ['edit', '读取源稿、预览与提议改造'],
              ['memory', '检索记忆与提议记住'],
            ] as const
          ).map(([key, label]) => (
            <label className="inline" key={key}>
              {label}
              <input
                disabled={working}
                type="checkbox"
                checked={g[key]}
                onChange={(e) => void change('permissions', g.id, key, e.target.checked)}
              />
            </label>
          ))}
          <div className="client-row">
            {g.managed && (
              <button disabled={working} onClick={() => void change('register', g.name)}>
                修复连接
              </button>
            )}
            <button className="danger" disabled={working} onClick={() => void change('remove', g.id)}>
              撤销
            </button>
          </div>
        </details>
      ))}
      {choices.filter((name) => detected.includes(name)).map(connect)}
      {!!choices.length && (
        <small>点「连接」允许互动和创作提案，记忆默认关闭。首次使用若未发现工具，请重启对应客户端。</small>
      )}
      <details>
        <summary>其他连接方式</summary>
        {choices.filter((name) => !detected.includes(name)).map(connect)}
        <small>支持探测的 AI 可以直接申请访问，请核对两边显示的代码。</small>
        {s.url && <code>{s.url}</code>}
        <code>/.well-known/voxlet-desktop.json</code>
      </details>
    </section>
  );
}
