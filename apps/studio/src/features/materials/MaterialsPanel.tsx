import React from 'react';
import type { StudioAsset, StudioAssetCategory } from '../../registries';
import { BORDER, MONO, sectionTitleStyle } from '../../shared';
import { AssetCard, type AssetViewMode } from './AssetCard';

export type AssetFilter = 'all' | StudioAssetCategory;

export interface MaterialsPanelProps {
  totalCount: number;
  filteredAssets: StudioAsset[];
  assetCounts: Record<AssetFilter, number>;
  selectedAssetId: string;
  assetFilter: AssetFilter;
  assetSearch: string;
  viewMode: AssetViewMode;
  onFilterChange: (filter: AssetFilter) => void;
  onSearchChange: (q: string) => void;
  onViewModeChange: (mode: AssetViewMode) => void;
  onSelectAsset: (asset: StudioAsset) => void;
  onImportVxc: (file: File) => void | Promise<void>;
}

export const MaterialsPanel: React.FC<MaterialsPanelProps> = ({
  totalCount,
  filteredAssets,
  assetCounts,
  selectedAssetId,
  assetFilter,
  assetSearch,
  viewMode,
  onFilterChange,
  onSearchChange,
  onViewModeChange,
  onSelectAsset,
  onImportVxc,
}) => (
  <aside
    aria-label="Materials library"
    style={{
      background: '#111620',
      borderRight: BORDER,
      display: 'flex',
      flexDirection: 'column',
      minHeight: 0,
      overflow: 'hidden',
    }}
  >
    <div
      style={{
        padding: '9px 10px 8px',
        borderBottom: BORDER,
        flexShrink: 0,
        display: 'grid',
        gap: 7,
      }}
    >
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
        <div style={{ display: 'flex', alignItems: 'baseline', gap: 5, minWidth: 0, flexShrink: 0 }}>
          <span style={{ ...sectionTitleStyle, marginBottom: 0, whiteSpace: 'nowrap' }}>
            Materials
          </span>
          <span style={{ fontSize: 9.5, fontFamily: MONO, color: '#475569', whiteSpace: 'nowrap' }}>
            {filteredAssets.length}/{totalCount}
          </span>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 3, flexShrink: 0 }}>
          {([
            ['grid2', '2×', '2-column thumbnail grid'],
            ['grid3', '3×', '3-column dense grid'],
            ['list', '≡', 'Compact list view'],
          ] as const).map(([mode, icon, tip]) => (
            <button
              key={mode}
              title={tip}
              aria-label={tip}
              onClick={() => onViewModeChange(mode)}
              style={{
                background: viewMode === mode ? '#1e3a5f' : '#141a26',
                color: viewMode === mode ? '#e0f2fe' : '#64748b',
                border: `1px solid ${viewMode === mode ? '#38bdf8' : '#232d3f'}`,
                borderRadius: 3,
                padding: '2px 5px',
                fontSize: 9.5,
                fontFamily: MONO,
                cursor: 'pointer',
                lineHeight: 1.2,
              }}
            >
              {icon}
            </button>
          ))}
          <label
            title="Import local .vxc bundle"
            style={{
              padding: '2px 6px',
              borderRadius: 3,
              border: '1px solid #2e4b6e',
              background: '#132133',
              color: '#7dd3fc',
              fontSize: 9.5,
              fontFamily: MONO,
              cursor: 'pointer',
              lineHeight: 1.2,
            }}
          >
            +.vxc
            <input
              type="file"
              accept=".vxc"
              style={{ display: 'none' }}
              onChange={async (e) => {
                const f = e.target.files?.[0];
                if (f) await onImportVxc(f);
                e.target.value = '';
              }}
            />
          </label>
        </div>
      </div>

      <div style={{ position: 'relative', display: 'flex', alignItems: 'center' }}>
        <input
          type="text"
          value={assetSearch}
          onChange={(e) => onSearchChange(e.target.value)}
          placeholder="Search assets... 搜索物料"
          aria-label="Search assets"
          style={{
            width: '100%',
            background: '#0c1018',
            color: '#e2e8f0',
            border: BORDER,
            borderRadius: 3,
            padding: '4px 22px 4px 7px',
            fontSize: 10.5,
            fontFamily: MONO,
            outline: 'none',
            boxSizing: 'border-box',
          }}
        />
        {assetSearch && (
          <button
            aria-label="Clear search"
            onClick={() => onSearchChange('')}
            style={{
              position: 'absolute',
              right: 4,
              background: 'transparent',
              border: 'none',
              color: '#64748b',
              cursor: 'pointer',
              fontSize: 12,
              lineHeight: 1,
              padding: '2px 4px',
            }}
          >
            ×
          </button>
        )}
      </div>

      <div style={{ display: 'flex', gap: 3 }}>
        {([
          ['all', 'All'],
          ['2d-sprite', '2D'],
          ['2.5d-layer', '2.5D'],
          ['3d-voxel', '3D'],
        ] as const).map(([key, label]) => {
          const active = assetFilter === key;
          return (
            <button
              key={key}
              onClick={() => onFilterChange(key)}
              style={{
                flex: 1,
                background: active ? '#1e3a5f' : '#141a26',
                color: active ? '#e0f2fe' : '#64748b',
                border: `1px solid ${active ? '#38bdf8' : '#232d3f'}`,
                borderRadius: 3,
                padding: '3px 2px',
                fontSize: 9.5,
                fontFamily: MONO,
                cursor: 'pointer',
                whiteSpace: 'nowrap',
              }}
            >
              {label} <span style={{ opacity: 0.72 }}>{assetCounts[key]}</span>
            </button>
          );
        })}
      </div>
    </div>

    <div style={{ flex: 1, minHeight: 0, overflowY: 'auto', padding: '8px 10px' }}>
      {filteredAssets.length === 0 ? (
        <div
          style={{
            fontSize: 10,
            fontFamily: MONO,
            color: '#475569',
            padding: '16px 8px',
            textAlign: 'center',
            border: '1px dashed #232d3f',
            borderRadius: 4,
          }}
        >
          {assetSearch ? `未找到匹配 "${assetSearch}" 的物料` : '暂无此分类物料，点击上方 +.vxc 导入'}
        </div>
      ) : (
        <div
          style={{
            display: 'grid',
            gridTemplateColumns:
              viewMode === 'list'
                ? '1fr'
                : viewMode === 'grid3'
                  ? 'repeat(3, minmax(0, 1fr))'
                  : 'repeat(2, minmax(0, 1fr))',
            gap: viewMode === 'grid3' ? 4 : viewMode === 'list' ? 4 : 6,
          }}
        >
          {filteredAssets.map((asset) => (
            <AssetCard
              key={asset.id}
              asset={asset}
              selected={asset.id === selectedAssetId}
              viewMode={viewMode}
              onSelect={onSelectAsset}
            />
          ))}
        </div>
      )}
    </div>
  </aside>
);
