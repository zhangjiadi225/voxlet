// Vite substitutes the module selected for this particular desktop build.
// The data protocol can also be imported outside a browser.
export function creationUnavailable() {
  if (typeof __DESKTOP_AUTHORING__ !== 'undefined' && !__DESKTOP_AUTHORING__)
    return '缺少桌面创作组件。开发环境请先运行 pnpm --filter @voxlet/desktop-pet build:wasm，再重启应用。';
  if (typeof window !== 'undefined' && !('gpu' in navigator))
    return '当前窗口没有 WebGPU，无法预览这份作品。原存档会保留。';
}
