// Vite emits the SDK's new URL(...) asset before Rollup drops unused exports.
// Apps can supply their own compiler instead. Keep the SDK binary whenever
// any output (including a worker) actually references it.
export function omitUnusedPlayer() {
  return {
    name: 'voxlet-omit-unused-player',
    apply: 'build',
    enforce: 'post',
    generateBundle(_, bundle) {
      const outputs = Object.values(bundle);
      for (const file of outputs) {
        if (file.type !== 'asset' || !file.originalFileNames.some(path =>
          path.endsWith('/packages/web/wasm/voxlet_ffi_bg.wasm'))) continue;
        const name = file.fileName.split('/').pop();
        const used = outputs.some(output => {
          if (output.type === 'chunk') return output.code.includes(name);
          // A worker can already have been bundled as a standalone JS asset.
          return /\.(?:[cm]?js|html)$/.test(output.fileName) && Buffer.from(output.source).includes(name);
        });
        if (!used) delete bundle[file.fileName];
      }
    },
  };
}
