/**
 * Resolves a public/static asset path against Vite's `BASE_URL` so the exact same build
 * works at `/` locally and at `/voxlet/playground/` on GitHub Pages.
 */
export function assetUrl(path: string): string {
  const rawBase = import.meta.env?.BASE_URL || '/';
  const base = rawBase.endsWith('/') ? rawBase : `${rawBase}/`;
  return `${base}${path.replace(/^\/+/, '')}`;
}

export const STAR_FIELD = `url("${assetUrl('media/stars.png')}")`;
