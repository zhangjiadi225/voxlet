// One painting and one dusk tint for the library, stage and opaque exports.
export const lakeArt = new URL('../../../art/featured/lake.png', import.meta.url).href;
export const duskStops = [
  [0, '#40296852'], [.36, '#ee806650'], [.5, '#ffd5966e'], [.58, '#b4658529'], [.95, '#b4658500'],
] as const;
export const dusk = 'linear-gradient(' + duskStops.map(([y, color]) => color + ' ' + Math.round(y * 100) + '%').join(', ') + ')';
export const lakeBackground = `#011b2c url("${lakeArt}") center / cover no-repeat`;
export const lakeThumbnail = dusk + ', ' + lakeBackground;
