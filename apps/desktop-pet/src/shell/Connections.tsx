import { useEffect, useRef, useState } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import { Cable, Check, Copy, Pencil, Trash2 } from 'lucide-react';
import { connect, type Grant, type Link } from '../connection/agents.ts';
import { relevant, syncPreferences, type Settings } from '../connection/services.ts';
import type { Desktop } from '../world/runtime.ts';
import type { Book } from '../world/schema.ts';
import { recall } from '../world/change.ts';

import { useLocalService } from '../connection/native.ts';
import { Clients } from './Clients.tsx';

export function useConnections(desktop: Desktop, book: Book) {
  const [settings, setSettings] = useState<Settings>(() => {
    try {
      return { life: localStorage.getItem('voxlet.desktop.life') !== 'off' };
    } catch {
      return { life: true };
    }
  });
  const [links, setLinks] = useState<Link[]>([]);
  const [sync, setSync] = useState('');
  const current = useRef(settings);
  current.current = settings;
  const chain = useRef(Promise.resolve());
  const prefs = book.notes
    .filter((n) => n.type === 'preference')
    .map((n) => n.id)
    .join(',');
  const service = useLocalService(desktop, () => current.current);
  useEffect(() => {
    const provider = settings.mem0;
    if (!provider) {
      setSync('仅存本机');
      return;
    }
    let mounted = true;
    setSync('正在更新索引…');
    chain.current = chain.current.then(async () => {
      if (!mounted) return;
      try {
        await syncPreferences(book, provider, () => mounted);
        if (mounted) setSync(prefs ? '已同步偏好' : '没有待同步的偏好');
      } catch {
        if (mounted) setSync('索引未同步，正在用本地记忆。请重新连接以重试。');
      }
    });
    return () => {
      mounted = false;
    };
  }, [settings.mem0, prefs]);
  async function pair(grant: Grant) {
    const name = grant.name;
    if (links.some((link) => link.name === name)) throw Error('请给新连接取一个不同的名字。');
    const settings = () => current.current;
    const link = await connect(desktop, grant, settings);
    setLinks((old) => [...old, link]);
  }
  async function remove(link: Link) {
    await link.revoke();
    setLinks((old) => old.filter((row) => row !== link));
  }
  return { settings, setSettings, links, pair, remove, sync, service };
}
type Connections = ReturnType<typeof useConnections>;

function Token({ link, remove }: { link: Link; remove: Connections['remove'] }) {
  const config = JSON.stringify(
    {
      mcpServers: {
        'voxlet-desktop': {
          url: link.url,
          headers: { Authorization: 'Bearer ' + link.token },
        },
      },
    },
    null,
    2
  );
  const [copied, setCopied] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  return (
    <div className="token">
      <div className="row">
        <strong>{link.name}</strong>
        <button className="danger" onClick={() => void remove(link)}>
          撤销
        </button>
      </div>
      <small>
        {['观察', link.play && '互动', link.edit && '提议改造', link.memory && '记忆']
          .filter(Boolean)
          .join(' · ')}
      </small>
      <label>
        临时 MCP 配置 · 仅复制给可信客户端
        <input ref={field} readOnly aria-label="会话配置" value={config} onFocus={(e) => e.target.select()} />
      </label>
      <div className="pair">
        <input readOnly aria-label="会话令牌" value={link.token} onFocus={(e) => e.target.select()} />
        <button
          onClick={async () => {
            try {
              await navigator.clipboard.writeText(config);
              setCopied(true);
            } catch {
              field.current?.select();
            }
          }}
        >
          {copied ? <Check /> : <Copy />}
          {copied ? '已复制' : '复制配置'}
        </button>
      </div>
    </div>
  );
}

export function ConnectionsPanel({ connections: api }: { connections: Connections }) {
  const { settings, setSettings, links, pair, remove, sync } = api;
  const [name, setName] = useState('');
  const [play, setPlay] = useState(true),
    [edit, setEdit] = useState(true),
    [memory, setMemory] = useState(false);
  const [linking, setLinking] = useState(false),
    [error, setError] = useState('');
  const [mem, setMem] = useState(settings.mem0 ?? { endpoint: 'http://127.0.0.1:8000', key: '' });
  return (
    <>
      {isTauri() ? (
        <>
          {links.map((link) => (
            <Token key={link.token} link={link} remove={remove} />
          ))}
          {navigator.platform.startsWith('Mac') && <Clients service={api.service} />}
          {error && (
            <p className="alert" role="alert">
              {error}
            </p>
          )}
          <details>
            <summary>临时连接 · 高级</summary>
            <p>
              仅连接可信程序。所有连接可查看伙伴和地点，创作权限可读取源稿、附带代码和自己的预览图。改造与记忆需要你确认。
            </p>
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                setLinking(true);
                setError('');
                try {
                  await pair({ name: name.trim(), play, edit, memory });
                  setName('');
                } catch (e) {
                  setError(String(e));
                } finally {
                  setLinking(false);
                }
              }}
            >
              <label>
                连接名称
                <input
                  value={name}
                  required
                  placeholder="客户端名称"
                  maxLength={28}
                  onChange={(e) => setName(e.target.value)}
                />
              </label>
              <label className="inline">
                互动与重访
                <input type="checkbox" checked={play} onChange={(e) => setPlay(e.target.checked)} />
              </label>
              <label className="inline">
                读取创作源稿、预览与提议改造
                <input type="checkbox" checked={edit} onChange={(e) => setEdit(e.target.checked)} />
              </label>
              <label className="inline">
                检索记忆与提议记住
                <input type="checkbox" checked={memory} onChange={(e) => setMemory(e.target.checked)} />
              </label>
              <button className="primary" disabled={linking || !name.trim()}>
                <Cable />
                生成连接令牌
              </button>
            </form>
            <p>把配置复制到客户端，请它读取创作指南和当前世界。退出后需重新配对。</p>
          </details>
        </>
      ) : (
        <p>请在桌面版配对。浏览器里可以导入创作文件。</p>
      )}
      <label className="inline">
        让伙伴有自己的日常
        <input
          type="checkbox"
          checked={settings.life}
          onChange={(e) => {
            const life = e.target.checked;
            setSettings({ ...settings, life });
            try {
              localStorage.setItem('voxlet.desktop.life', life ? 'on' : 'off');
            } catch {
              setError('本次开关已生效，但暂时无法保留到下次启动。');
            }
          }}
        />
      </label>
      <details>
        <summary>外部记忆索引 · Mem0 · {settings.mem0 ? '已启用' : '关闭'}</summary>
        <p>
          启用后将已确认的偏好和检索词发送给你的 Mem0
          服务。关闭后仅删除本地记录，重新连接同一服务可同步待删除的索引。
        </p>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            setSettings({ ...settings, mem0: { ...mem } });
          }}
        >
          <label>
            Mem0 OSS 地址
            <input
              required
              type="url"
              value={mem.endpoint}
              onChange={(e) => setMem({ ...mem, endpoint: e.target.value, key: '' })}
            />
          </label>
          <label>
            服务密钥（可选）
            <input
              type="password"
              autoComplete="off"
              value={mem.key}
              onChange={(e) => setMem({ ...mem, key: e.target.value })}
            />
          </label>
          <button className="primary">{settings.mem0 ? '重新连接并同步' : '启用并同步偏好'}</button>
          {settings.mem0 && (
            <button
              type="button"
              onClick={() => {
                setSettings({ ...settings, mem0: undefined });
                setMem({ ...mem, key: '' });
              }}
            >
              停止同步
            </button>
          )}
          <small role="status">{sync}</small>
        </form>
      </details>
    </>
  );
}

export function Journal({ desktop, book, api }: { desktop: Desktop; book: Book; api: Connections }) {
  const [query, search] = useState(''),
    [value, set] = useState(''),
    [edit, select] = useState('');
  const [notes, show] = useState(() => recall(book.notes, ''));
  useEffect(() => {
    let current = true;
    show(recall(book.notes, query));
    if (!api.settings.mem0 || !query) return;
    const timer = setTimeout(
      () =>
        void relevant(book, query, api.settings.mem0).then((hits) => {
          if (current) show([...new Set([...hits, ...recall(book.notes, query)])]);
        }),
      400
    );
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [book, query, api.settings.mem0]);
  return (
    <>
      <p>日常会参考你喜欢和不喜欢的活动。修改或删除偏好后，下次选择就会生效。</p>
      <form
        className="pair"
        onSubmit={(e) => {
          e.preventDefault();
          void desktop
            .submit(
              edit ? { op: 'revise', id: edit, text: value.trim() } : { op: 'remember', text: value.trim() }
            )
            .then(() => {
              set('');
              select('');
            })
            .catch(desktop.fail);
        }}
      >
        <input
          aria-label="记一条偏好"
          placeholder="例如，我喜欢晚上看书，不喜欢跳舞"
          maxLength={280}
          value={value}
          onChange={(e) => set(e.target.value)}
        />
        <button className="primary" disabled={!value.trim()}>
          {edit ? '更新' : '记住'}
        </button>
      </form>
      {edit && (
        <button
          onClick={() => {
            select('');
            set('');
          }}
        >
          取消修改
        </button>
      )}
      <input
        type="search"
        placeholder="找一段回忆…"
        aria-label="搜索记忆"
        value={query}
        maxLength={280}
        onChange={(e) => search(e.target.value)}
      />
      <small>{api.sync}</small>
      {!notes.length && <p>{query ? '没找到相关回忆。' : '相遇之后，故事会慢慢写在这里。'}</p>}
      {notes.map((n) => (
        <div className="row" key={n.id}>
          <span>
            <small>
              {n.type === 'event' ? '经历' : '偏好'} · {new Date(n.at).toLocaleDateString()}
            </small>
            {n.text}
          </span>
          {n.type === 'preference' && (
            <button
              aria-label="编辑偏好"
              onClick={() => {
                select(n.id);
                set(n.text);
              }}
            >
              <Pencil />
            </button>
          )}
          <button
            className="danger"
            aria-label="删除这条记忆"
            onClick={() => {
              if (edit === n.id) {
                select('');
                set('');
              }
              void desktop.submit({ op: 'forget', id: n.id }).catch(desktop.fail);
            }}
          >
            <Trash2 />
          </button>
        </div>
      ))}
    </>
  );
}
