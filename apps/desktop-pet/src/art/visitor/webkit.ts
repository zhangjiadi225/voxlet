import { isTauri } from '@tauri-apps/api/core';

// macOS WKWebView can lose the previous pass's visibility buffer on a
// read-only depth attachment. Keep the depth test and the pipeline's
// disabled depth writes, but explicitly load and preserve that buffer.
// Retire when the stock WebKit pass matches the native idle/flight frames.
type Pass = {
  label?: string;
  depthStencilAttachment?: {
    depthReadOnly?: boolean;
    depthLoadOp?: string;
    depthStoreOp?: string;
  };
};
type Encoder = { beginRenderPass(descriptor: Pass): unknown };

export function withDepthLoad<T>(prototype: Encoder, draw: () => T): T {
  const begin = prototype.beginRenderPass;
  // Only intercept the companion's synchronous frame. No other window,
  // editor, subsequent callback or unrelated render pass inherits the fix.
  prototype.beginRenderPass = function (descriptor) {
    const depth = descriptor.depthStencilAttachment;
    if (descriptor.label !== 'voxlet-surfel-ewa-accum-pass' || !depth?.depthReadOnly)
      return begin.call(this, descriptor);
    return begin.call(this, {
      ...descriptor,
      depthStencilAttachment: {
        ...depth,
        depthReadOnly: false,
        depthLoadOp: 'load',
        depthStoreOp: 'store',
      },
    });
  };
  try {
    return draw();
  } finally {
    prototype.beginRenderPass = begin;
  }
}

export function present<T>(draw: () => T): T {
  const gpu = (globalThis as { GPUCommandEncoder?: { prototype: Encoder } }).GPUCommandEncoder;
  if (gpu && isTauri() && navigator.userAgent.includes('Macintosh'))
    return withDepthLoad(gpu.prototype, draw);
  return draw();
}
