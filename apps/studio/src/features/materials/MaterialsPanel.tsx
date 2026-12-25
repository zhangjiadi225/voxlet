import React from 'react';
import type { StudioAsset, StudioAssetCategory } from '../../registries';
import {
  BORDER,
  COLORS,
  IconClose,
  IconGrid2,
  IconGrid3,
  IconList,
  IconPlus,
  IconSearch,
  SANS,
  SegmentedControl,
  useI18n,
} from '../../shared';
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
  onOpenImporter: () => void;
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
  onOpenImporter,
}) => {
  const { tr } = useI18n();
  return (
    <aside
      aria-label={tr('Library', '素材库')}
      style={{
        background: COLORS.bgPanel,
        borderRight: BORDER,
        display: 'flex',
        flexDirection: 'column',
        minHeight: 0,
        overflow: 'hidden',
        fontFamily: SANS,
        userSelect: 'none',
      }}
    >
      {/* Header + Search + Category Segmented */}
      <div
        style={{
          padding: '10px 10px 9px',
          borderBottom: BORDER,
          flexShrink: 0,
          display: 'flex',
          flexDirection: 'column',
          gap: 8,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
            <span
              style={{
                fontSize: 12.5,
                fontWeight: 600,
                color: COLORS.textPrimary,
                letterSpacing: '-0.01em',
                whiteSpace: 'nowrap',
              }}
            >
              {tr('Library', '素材库')}
            </span>
            <span
              className="vx-num"
              style={{
                fontSize: 10,
                color: COLORS.textTertiary,
                background: COLORS.bgTrough,
                border: BORDER,
                borderRadius: 999,
                padding: '1px 6px',
              }}
            >
              {filteredAssets.length === totalCount
                ? totalCount
                : `${filteredAssets.length}/${totalCount}`}
            </span>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 4, flexShrink: 0 }}>
            <div className="vx-seg" style={{ padding: 2, borderRadius: 7 }}>
              {(
                [
                  ['grid2', IconGrid2, tr('2-Column Grid', '双列网格')],
                  ['grid3', IconGrid3, tr('Compact 3-Column Grid', '紧凑三列网格')],
                  ['list', IconList, tr('List View', '列表视图')],
                ] as const
              ).map(([mode, Icon, tip]) => (
                <button
                  key={mode}
                  type="button"
                  title={tip}
                  aria-label={tip}
                  data-active={viewMode === mode ? 'true' : 'false'}
                  className="vx-seg-item"
                  onClick={() => onViewModeChange(mode)}
                  style={{ padding: '3px 5px' }}
                >
                  <Icon size={12} />
                </button>
              ))}
            </div>

            <button
              type="button"
              className="vx-btn"
              title={tr(
                'Import image, 3D model (.glb/.vrm), or .vxc bundle',
                '导入图片、3D 模型（.glb/.vrm）或 .vxc 资源包'
              )}
              onClick={onOpenImporter}
              style={{ padding: '4px 7px', fontSize: 11 }}
            >
              <IconPlus size={12} />
              <span>{tr('Import', '导入')}</span>
            </button>
          </div>
        </div>

        {/* Soft Rounded Search Pill */}
        <div style={{ position: 'relative', display: 'flex', alignItems: 'center' }}>
          <IconSearch
            size={13}
            color={COLORS.textTertiary}
            style={{ position: 'absolute', left: 9, pointerEvents: 'none' }}
          />
          <input
            type="text"
            className="vx-input"
            value={assetSearch}
            onChange={(e) => onSearchChange(e.target.value)}
            placeholder={tr('Search assets...', '搜索素材...')}
            aria-label={tr('Search assets', '搜索素材')}
            style={{
              width: '100%',
              borderRadius: 8,
              padding: '5px 26px 5px 28px',
              fontSize: 11.5,
            }}
          />
          {assetSearch && (
            <button
              type="button"
              aria-label={tr('Clear search', '清空搜索')}
              onClick={() => onSearchChange('')}
              className="vx-btn-ghost"
              style={{
                position: 'absolute',
                right: 4,
                width: 20,
                height: 20,
                borderRadius: 5,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                padding: 0,
                cursor: 'pointer',
              }}
            >
              <IconClose size={11} />
            </button>
          )}
        </div>

        {/* Category Filter Segmented Control */}
        <SegmentedControl<AssetFilter>
          fullWidth
          size="xs"
          ariaLabel={tr('Filter assets by category', '按分类筛选素材')}
          value={assetFilter}
          onChange={onFilterChange}
          options={[
            { value: 'all', label: tr('All', '全部'), count: assetCounts.all },
            { value: '2d-sprite', label: '2D', count: assetCounts['2d-sprite'] },
            { value: '2.5d-layer', label: '2.5D', count: assetCounts['2.5d-layer'] },
            { value: '3d-voxel', label: '3D', count: assetCounts['3d-voxel'] },
            { value: 'video-particle', label: tr('Video', '视频'), count: assetCounts['video-particle'] },
          ]}
        />
      </div>

      {/* Asset Grid / List */}
      <div style={{ flex: 1, minHeight: 0, overflowY: 'auto', padding: '10px 10px 14px' }}>
        {filteredAssets.length === 0 ? (
          <div
            style={{
              fontSize: 11.5,
              color: COLORS.textTertiary,
              padding: '24px 12px',
              textAlign: 'center',
              border: '1px dashed rgba(255, 255, 255, 0.1)',
              borderRadius: 10,
              lineHeight: 1.5,
            }}
          >
            {assetSearch
              ? tr(`No matching assets for "${assetSearch}"`, `未找到匹配 "${assetSearch}" 的素材`)
              : tr('No matching assets. Click "+ Import" to add one.', '暂无匹配素材，点击右上角“导入”添加。')}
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
              gap: viewMode === 'grid3' ? 5 : viewMode === 'list' ? 5 : 8,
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
};
