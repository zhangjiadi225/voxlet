// Only local per-proposal raster failures are recoverable. A stale revision,
// invalid binding, failed integrity assertion or I/O error stops the study.
export function rejection(error) {
  const message = error.stderr?.toString().trim() ?? '';
  if (/shape task \d+ would make no change$/.test(message)) return 'unchanged_pixels';
  if (/form would clip occupied source row \d+ at the canvas edge$/.test(message)) return 'clipped_pixels';
  if (message.endsWith('form removes every occupied source pixel')) return 'empty_drawing';
  if (message.endsWith('warp raster workspace exceeds byte budget') ||
      message.endsWith('warp raster work exceeds budget, use smaller local patches')) return 'warp_budget';
  throw error;
}
