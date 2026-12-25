export interface ParsedMediaSource {
  kind: 'video' | 'iframe' | 'empty';
  url: string;
  provider: string;
  rawUrl: string;
}

function parseStartSeconds(raw: string | null): number | null {
  if (!raw) return null;
  const trimmed = raw.trim().toLowerCase();
  if (/^\d+$/.test(trimmed)) return Number(trimmed);
  const match = /^(?:(\d+)h)?(?:(\d+)m)?(?:(\d+)s?)?$/.exec(trimmed);
  if (!match) return null;
  const h = Number(match[1] ?? 0);
  const m = Number(match[2] ?? 0);
  const s = Number(match[3] ?? 0);
  const total = h * 3600 + m * 60 + s;
  return total > 0 ? total : null;
}

function looksLikeDirectVideo(input: string): boolean {
  if (input.startsWith('blob:') || input.startsWith('data:video/')) return true;
  if (input.startsWith('/')) return /\.(mp4|webm|mov|m4v|ogv)(\?.*)?$/i.test(input);
  try {
    const u = new URL(input);
    return /\.(mp4|webm|mov|m4v|ogv)$/i.test(u.pathname);
  } catch {
    return /\.(mp4|webm|mov|m4v|ogv)(\?.*)?$/i.test(input);
  }
}

/**
 * Resolves a user-supplied video URL or player link into either a direct `<video>` source
 * or an embeddable player `<iframe>` URL (YouTube, Bilibili, Vimeo, or generic HTTPS embed).
 */
export function parseVideoSourceUrl(
  input: string | undefined,
  fallbackStartSec?: number
): ParsedMediaSource {
  const raw = (input ?? '').trim();
  if (!raw) {
    return { kind: 'empty', url: '', provider: 'None', rawUrl: '' };
  }

  if (looksLikeDirectVideo(raw)) {
    return { kind: 'video', url: raw, provider: 'Direct Video', rawUrl: raw };
  }

  let parsed: URL;
  try {
    parsed = new URL(raw);
  } catch {
    return { kind: 'video', url: raw, provider: 'Local Video', rawUrl: raw };
  }

  if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') {
    return { kind: 'empty', url: '', provider: 'Unsupported', rawUrl: raw };
  }

  const host = parsed.hostname.replace(/^www\./, '').toLowerCase();
  const startSec =
    parseStartSeconds(parsed.searchParams.get('t') ?? parsed.searchParams.get('start')) ??
    (fallbackStartSec && fallbackStartSec > 0 ? Math.floor(fallbackStartSec) : null);

  // YouTube watch / youtu.be / shorts / embed
  if (host === 'youtube.com' || host === 'm.youtube.com' || host === 'youtu.be' || host === 'youtube-nocookie.com') {
    let videoId = '';
    if (host === 'youtu.be') {
      videoId = parsed.pathname.split('/').filter(Boolean)[0] ?? '';
    } else if (parsed.pathname.startsWith('/embed/')) {
      videoId = parsed.pathname.split('/')[2] ?? '';
    } else if (parsed.pathname.startsWith('/shorts/')) {
      videoId = parsed.pathname.split('/')[2] ?? '';
    } else {
      videoId = parsed.searchParams.get('v') ?? '';
    }
    if (videoId && /^[a-zA-Z0-9_-]{6,20}$/.test(videoId)) {
      const qs = new URLSearchParams({ rel: '0', modestbranding: '1' });
      if (startSec !== null) qs.set('start', String(startSec));
      return {
        kind: 'iframe',
        url: `https://www.youtube.com/embed/${videoId}?${qs.toString()}`,
        provider: 'YouTube',
        rawUrl: raw,
      };
    }
  }

  // Bilibili BV / player iframe
  if (host === 'bilibili.com' || host === 'm.bilibili.com' || host === 'player.bilibili.com') {
    if (host === 'player.bilibili.com') {
      return { kind: 'iframe', url: raw, provider: 'Bilibili', rawUrl: raw };
    }
    const bvMatch = /\/video\/(BV[a-zA-Z0-9]+)/i.exec(parsed.pathname);
    if (bvMatch) {
      const qs = new URLSearchParams({
        bvid: bvMatch[1],
        high_quality: '1',
        autoplay: '0',
      });
      if (startSec !== null) qs.set('t', String(startSec));
      return {
        kind: 'iframe',
        url: `https://player.bilibili.com/player.html?${qs.toString()}`,
        provider: 'Bilibili',
        rawUrl: raw,
      };
    }
  }

  // Vimeo
  if (host === 'vimeo.com' || host === 'player.vimeo.com') {
    if (host === 'player.vimeo.com') {
      return { kind: 'iframe', url: raw, provider: 'Vimeo', rawUrl: raw };
    }
    const idMatch = /\/(\d+)/.exec(parsed.pathname);
    if (idMatch) {
      const hash = startSec !== null ? `#t=${startSec}s` : '';
      return {
        kind: 'iframe',
        url: `https://player.vimeo.com/video/${idMatch[1]}${hash}`,
        provider: 'Vimeo',
        rawUrl: raw,
      };
    }
  }

  // Generic embeddable player URL
  return { kind: 'iframe', url: raw, provider: host, rawUrl: raw };
}
