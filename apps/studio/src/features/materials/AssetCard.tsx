import React from 'react';
import {
  categoryShort,
  compactAssetSpec,
  type StudioAsset,
} from '../../registries';
import { BORDER, MONO } from '../../shared';

export type AssetViewMode = 'grid2' | 'grid3' | 'list';

export interface AssetCardProps {
  asset: StudioAsset;
  selected: boolean;
  viewMode: AssetViewMode;
  onSelect: (asset: StudioAsset) => void;
}

export const AssetCard: React.FC<AssetCardProps> = ({
  asset,
  selected,
  viewMode,
  onSelect,
}) => {
  if (viewMode === 'list') {
    return (
      <button
        onClick={() => onSelect(asset)}
        style={{
          width: '100%',
          padding: '4px 6px',
          display: 'grid',
          gridTemplateColumns: '28px 1fr auto',
          gap: 7,
          alignItems: 'center',
          background: selected ? '#172740' : '#141a26',
          border: `1px solid ${selected ? '#38bdf8' : '#232d3f'}`,
          borderRadius: 4,
          cursor: 'pointer',
          textAlign: 'left',
        }}
      >
        <div
          style={{
            width: 28,
            height: 28,
            borderRadius: 3,
            overflow: 'hidden',
            background: '#0c1018',
            border: BORDER,
          }}
        >
          <img
            src={asset.dayImage}
            alt={asset.label}
            style={{
              width: '100%',
              height: '100%',
              objectFit: 'contain',
              imageRendering: asset.category === '2d-sprite' ? 'pixelated' : 'auto',
            }}
          />
        </div>
        <div style={{ minWidth: 0 }}>
          <div
            style={{
              fontSize: 10.5,
              fontFamily: MONO,
              color: selected ? '#e0f2fe' : '#e2e8f0',
              whiteSpace: 'nowrap',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
            }}
          >
            {asset.label}
          </div>
          <div style={{ fontSize: 8.5, fontFamily: MONO, color: '#64748b' }}>
            {compactAssetSpec(asset)}
          </div>
        </div>
        <span
          style={{
            fontSize: 8,
            fontFamily: MONO,
            color: asset.category === '3d-voxel' ? '#7dd3fc' : '#94a3b8',
            background: '#0c1018',
            border: BORDER,
            borderRadius: 2,
            padding: '1px 4px',
          }}
        >
          {categoryShort(asset.category)}
        </span>
      </button>
    );
  }

  const dense = viewMode === 'grid3';
  return (
    <button
      onClick={() => onSelect(asset)}
      title={`${asset.label} · ${asset.specBadge}`}
      style={{
        width: '100%',
        padding: dense ? 3 : 4,
        display: 'flex',
        flexDirection: 'column',
        gap: dense ? 3 : 4,
        background: selected ? '#172740' : '#141a26',
        border: `1px solid ${selected ? '#38bdf8' : '#232d3f'}`,
        borderRadius: 4,
        cursor: 'pointer',
        textAlign: 'left',
        minWidth: 0,
      }}
    >
      <div
        style={{
          position: 'relative',
          width: '100%',
          aspectRatio: '1 / 1',
          borderRadius: 3,
          overflow: 'hidden',
          background: asset.category === '3d-voxel' ? '#182030' : '#0c1018',
          border: BORDER,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}
      >
        <img
          src={asset.dayImage}
          alt={asset.label}
          style={{
            width: '100%',
            height: '100%',
            objectFit: 'contain',
            imageRendering: asset.category === '2d-sprite' ? 'pixelated' : 'auto',
          }}
        />
        {!dense && (
          <span
            style={{
              position: 'absolute',
              top: 3,
              right: 3,
              fontSize: 8,
              fontFamily: MONO,
              padding: '1px 4px',
              borderRadius: 2,
              background: 'rgba(11, 14, 20, 0.82)',
              border: `1px solid ${asset.category === '3d-voxel' ? '#2f5f8f' : '#2a364d'}`,
              color: asset.category === '3d-voxel' ? '#7dd3fc' : '#cbd5e1',
              lineHeight: 1.2,
            }}
          >
            {categoryShort(asset.category)}
          </span>
        )}
      </div>
      <div style={{ minWidth: 0, width: '100%' }}>
        <div
          style={{
            fontSize: dense ? 8.5 : 10,
            fontFamily: MONO,
            color: selected ? '#e0f2fe' : '#e2e8f0',
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
          }}
        >
          {asset.label}
        </div>
        {!dense && (
          <div
            style={{
              fontSize: 8.5,
              fontFamily: MONO,
              color: '#64748b',
              marginTop: 1,
              whiteSpace: 'nowrap',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
            }}
          >
            {compactAssetSpec(asset)}
          </div>
        )}
      </div>
    </button>
  );
};
