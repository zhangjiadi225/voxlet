// Pure per-index sampling keeps the sky, bridge and dissolve stable on seek.
export const random = (n: number) => Math.abs(Math.sin(n * 97.7584 + 4.31) * 41827.75) % 1;
