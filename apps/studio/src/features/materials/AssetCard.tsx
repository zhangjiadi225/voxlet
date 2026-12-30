import React from 'react';
import {
  categoryShort,
  compactAssetSpec,
  type StudioAsset,
} from '../../registries';
import { lakeThumbnail } from '../../registries/featured/lake';
import { COLORS, SANS, localizeAssetLabel, useI18n } from '../../shared';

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
  const { lang, tr } = useI18n();
  const displayLabel = localizeAssetLabel(asset, lang);
  const cardLabel = asset.study ? displayLabel.split(' · ')[0] : displayLabel;
  const shortCat = categoryShort(asset.category);
  const statText = asset.study ? tr(...asset.study.title) : compactAssetSpec(asset);

  if (viewMode === 'list') {
    return (
      <button
        type="button"
        className="vx-asset-card"
        data-selected={selected ? 'true' : 'false'}
        onClick={() => onSelect(asset)}
        title={`${displayLabel} · ${asset.specBadge}`}
        style={{
          width: '100%',
          padding: 6,
          display: 'grid',
          gridTemplateColumns: '34px 1fr auto',
          gap: 9,
          alignItems: 'center',
          fontFamily: SANS,
        }}
      >
        <div
          style={{
            width: 34,
            height: 34,
            borderRadius: 6,
            overflow: 'hidden',
            background: asset.shanhaiDrawing ? lakeThumbnail : asset.category === '3d-voxel' ? '#171920' : '#111216',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          <img
            loading="lazy" src={asset.dayImage}
            alt={displayLabel}
            style={{
              width: '100%',
              height: '100%',
              objectFit: asset.category === 'video-particle' ? 'cover' : 'contain',
              transform: asset.coverScale ? 'scale(' + asset.coverScale + ')' : undefined,
              imageRendering:
                asset.hasLiveLayers || asset.category === '3d-voxel' || asset.category === 'video-particle'
                  ? 'auto'
                  : 'pixelated',
            }}
          />
        </div>
        <div style={{ minWidth: 0 }}>
          <div
            style={{
              fontSize: 11.5,
              fontWeight: selected ? 600 : 500,
              color: COLORS.textPrimary,
              whiteSpace: 'nowrap',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
            }}
          >
            {cardLabel}
          </div>
          <div
            className="vx-num"
            style={{
              fontSize: 10,
              color: COLORS.textTertiary,
              marginTop: 1,
              whiteSpace: 'nowrap',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
            }}
          >
            {statText}
          </div>
        </div>
        <span
          className="vx-num"
          style={{
            fontSize: 9,
            fontWeight: 600,
            color:
              asset.category === 'video-particle'
                ? '#c084fc'
                : asset.category === '3d-voxel'
                  ? COLORS.ice
                  : COLORS.textSecondary,
            background: 'rgba(255, 255, 255, 0.06)',
            borderRadius: 5,
            padding: '2px 5px',
          }}
        >
          {shortCat}
        </span>
      </button>
    );
  }

  const dense = viewMode === 'grid3';
  return (
    <button
      type="button"
      className="vx-asset-card"
      data-selected={selected ? 'true' : 'false'}
      onClick={() => onSelect(asset)}
      title={`${displayLabel} · ${asset.specBadge}`}
      style={{
        width: '100%',
        padding: dense ? 4 : 6,
        borderRadius: dense ? 8 : 10,
        display: 'flex',
        flexDirection: 'column',
        gap: dense ? 4 : 6,
        fontFamily: SANS,
      }}
    >
      <div
        style={{
          position: 'relative',
          width: '100%',
          aspectRatio: '1 / 1',
          borderRadius: dense ? 5 : 6,
          overflow: 'hidden',
          background: asset.shanhaiDrawing ? lakeThumbnail : asset.category === '3d-voxel' ? '#171a21' : '#121317',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}
      >
        <img
          loading="lazy" src={asset.dayImage}
          alt={displayLabel}
          style={{
            width: '100%',
            height: '100%',
            objectFit: 'contain',
            transform: asset.coverScale ? 'scale(' + asset.coverScale + ')' : undefined,
            imageRendering: asset.hasLiveLayers || asset.category === '3d-voxel' ? 'auto' : 'pixelated',
          }}
        />
        {!dense && (
          <span
            className="vx-num"
            style={{
              position: 'absolute',
              top: 5,
              right: 5,
              fontSize: 8.5,
              fontWeight: 600,
              padding: '1.5px 5px',
              borderRadius: 5,
              background: 'rgba(14, 15, 18, 0.72)',
              backdropFilter: 'blur(8px)',
              WebkitBackdropFilter: 'blur(8px)',
              border: '1px solid rgba(255, 255, 255, 0.1)',
              color:
                asset.category === 'video-particle'
                  ? '#c084fc'
                  : asset.category === '3d-voxel'
                    ? COLORS.ice
                    : 'rgba(245, 245, 247, 0.86)',
              lineHeight: 1.25,
            }}
          >
            {shortCat}
          </span>
        )}
      </div>
      <div style={{ minWidth: 0, width: '100%', padding: dense ? '0 1px' : '0 2px' }}>
        <div
          style={{
            fontSize: dense ? 9.5 : 11.5,
            fontWeight: selected ? 600 : 500,
            color: COLORS.textPrimary,
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            lineHeight: 1.3,
          }}
        >
          {cardLabel}
        </div>
        {!dense && (
          <div
            className="vx-num"
            style={{
              fontSize: 9.5,
              color: COLORS.textTertiary,
              marginTop: 2,
              whiteSpace: 'nowrap',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
            }}
          >
            {statText}
          </div>
        )}
      </div>
    </button>
  );
};
