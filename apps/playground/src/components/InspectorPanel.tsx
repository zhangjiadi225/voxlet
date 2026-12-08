import React, { useState } from 'react';
import {
  BUILTIN_PALETTES,
  CORE_STATE_IDS,
  UNIVERSAL_CLIPS,
  type CharacterSpec,
  type PaletteSlots,
  type ThemeMode,
} from '@voxlet/core';
import { Send, Sparkles, Terminal } from 'lucide-react';

interface InspectorPanelProps {
  character: CharacterSpec;
  stateId: string;
  paletteId: string;
  theme: ThemeMode;
  lightPalette: PaletteSlots;
  darkPalette: PaletteSlots;
  ampScale: number;
  layerMute: Partial<Record<'L0' | 'L1' | 'L2' | 'L3' | 'L4' | 'L5', boolean>>;
  commandLog: string[];
  onSelectState: (stateId: string) => void;
  onDispatchCommand: (cmdId: string) => void;
  onRunSequence: (cmdIds: string[]) => void;
  onAmpScaleChange: (amp: number) => void;
  onToggleLayerMute: (layer: 'L0' | 'L1' | 'L2' | 'L3' | 'L4' | 'L5') => void;
  onSelectPalettePreset: (paletteId: string) => void;
  onChangePaletteSlot: (slot: keyof PaletteSlots, hex: string) => void;
}

const UNIVERSAL_COMMANDS = ['celebrate', 'wave', 'jump'];

export const InspectorPanel: React.FC<InspectorPanelProps> = ({
  character,
  stateId,
  paletteId,
  theme,
  lightPalette,
  darkPalette,
  ampScale,
  layerMute,
  commandLog,
  onSelectState,
  onDispatchCommand,
  onRunSequence,
  onAmpScaleChange,
  onToggleLayerMute,
  onSelectPalettePreset,
  onChangePaletteSlot,
}) => {
  const [cmdInput, setCmdInput] = useState('cmd:catbot:laser_eyes');
  const activePalette = theme === 'dark' ? darkPalette : lightPalette;
  const sigCommands = character.signatureCommands ?? [];

  const handleConsoleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const raw = cmdInput.trim();
    if (!raw) return;
    if (raw.startsWith('state:')) {
      onSelectState(raw.slice(6).trim());
    } else if (raw.startsWith('cmd:')) {
      onDispatchCommand(raw.slice(4).trim());
    } else if (raw.startsWith('seq:')) {
      const parts = raw
        .slice(4)
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      if (parts.length > 0) onRunSequence(parts);
    } else if ((CORE_STATE_IDS as readonly string[]).includes(raw)) {
      onSelectState(raw);
    } else {
      onDispatchCommand(raw);
    }
  };

  return (
    <aside className="panel panel-right">
      <div className="panel-head">
        <span>State Machine &amp; Commands</span>
        <span className="mono">{character.id}</span>
      </div>
      <div className="panel-scroll">
        <div className="section-box">
          <div className="section-title">
            <span>持久状态机 (States)</span>
            <span className="mono">{stateId}</span>
          </div>
          <div className="state-grid">
            {CORE_STATE_IDS.map((id) => (
              <button
                key={id}
                type="button"
                className={`state-pill ${stateId === id ? 'active' : ''}`}
                onClick={() => onSelectState(id)}
              >
                <span className="mono">{id}</span>
              </button>
            ))}
          </div>
        </div>

        <div className="section-box">
          <div className="section-title">
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
              <Sparkles size={12} color="#f59e0b" />
              精灵专属必杀动作 (One-Shot)
            </span>
          </div>
          <div className="state-grid">
            {sigCommands.map((cmdId) => {
              const clip = character.customClips?.[cmdId];
              return (
                <button
                  key={cmdId}
                  type="button"
                  className="state-pill cmd"
                  onClick={() => onDispatchCommand(cmdId)}
                >
                  <span className="mono">{clip?.name ?? cmdId}</span>
                </button>
              );
            })}
            {UNIVERSAL_COMMANDS.map((cmdId) => (
              <button
                key={cmdId}
                type="button"
                className="state-pill"
                onClick={() => onDispatchCommand(cmdId)}
              >
                <span className="mono">{UNIVERSAL_CLIPS[cmdId]?.name ?? cmdId}</span>
              </button>
            ))}
          </div>
          <button
            type="button"
            className="chip-btn accent-green"
            style={{ justifyContent: 'center' }}
            onClick={() =>
              onRunSequence([
                'jump',
                sigCommands[0] ?? 'celebrate',
                'wave',
              ])
            }
          >
            <span>连招测试：jump → {sigCommands[0] ?? 'celebrate'} → wave</span>
          </button>
        </div>

        <div className="section-box">
          <div className="section-title">
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
              <Terminal size={12} color="#38bdf8" />
              指令触发台 (state: / cmd: / seq:)
            </span>
          </div>
          <form onSubmit={handleConsoleSubmit} style={{ display: 'flex', gap: 6 }}>
            <input
              className="studio-input mono"
              style={{ flex: 1 }}
              value={cmdInput}
              onChange={(e) => setCmdInput(e.target.value)}
              placeholder="cmd:catbot:laser_eyes 或 state:thinking"
            />
            <button type="submit" className="chip-btn active">
              <Send size={11} />
              <span>发送</span>
            </button>
          </form>
          <div
            className="mono"
            style={{
              fontSize: 10,
              color: '#9b9ba6',
              background: '#141416',
              padding: '5px 7px',
              borderRadius: 4,
              maxHeight: 54,
              overflowY: 'auto',
            }}
          >
            {commandLog.length === 0
              ? '等待指令触发…'
              : commandLog.slice(0, 4).map((line, i) => <div key={i}>{line}</div>)}
          </div>
        </div>

        <div className="section-box">
          <div className="section-title">
            <span>渲染分层与动作幅度</span>
          </div>
          <div className="slider-row">
            <span>动作幅度</span>
            <input
              type="range"
              min={20}
              max={180}
              value={Math.round(ampScale * 100)}
              onChange={(e) => onAmpScaleChange(Number(e.target.value) / 100)}
            />
            <span className="mono">{Math.round(ampScale * 100)}%</span>
          </div>
          <div className="brush-bar">
            {(['L0', 'L1', 'L2', 'L3', 'L4', 'L5'] as const).map((layer) => (
              <button
                key={layer}
                type="button"
                className={`chip-btn mono ${!layerMute[layer] ? 'active' : ''}`}
                onClick={() => onToggleLayerMute(layer)}
              >
                {layer}
              </button>
            ))}
          </div>
        </div>

        <div className="section-box">
          <div className="section-title">
            <span>双主题色板 ({theme === 'dark' ? 'Dark' : 'Light'} 实时编辑)</span>
          </div>
          <div className="brush-bar">
            {Object.values(BUILTIN_PALETTES).map((p) => (
              <button
                key={p.id}
                type="button"
                className={`chip-btn ${paletteId === p.id ? 'active' : ''}`}
                onClick={() => onSelectPalettePreset(p.id)}
              >
                {p.name}
              </button>
            ))}
          </div>
          <div className="palette-slot-row mono">
            {(['o', 'b', 's', 'h', 'a', 'e'] as const).map((slot) => (
              <label key={slot} className="palette-slot-item">
                <input
                  type="color"
                  value={activePalette[slot]}
                  onChange={(e) => onChangePaletteSlot(slot, e.target.value)}
                />
                <span>{slot}</span>
              </label>
            ))}
          </div>
        </div>
      </div>
    </aside>
  );
};
