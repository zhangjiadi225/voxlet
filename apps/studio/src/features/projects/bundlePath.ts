// Saved boards may use the original standalone URL as their target.
export function standalonePath(url: string) {
  return url.endsWith('.vxc.json') ? url.slice(0, -5) : url;
}

export function matchesBundle(url: string | undefined, key: string) {
  return url !== undefined && (url === key || standalonePath(url) === key);
}
