import { composeSchema } from './schema.ts';
import type { Desktop } from '../world/runtime.ts';

// File imports and connected clients all use the same writer.
export async function importDesign(file: File, desktop: Desktop) {
  const { book } = desktop.snapshot();
  // A local export can contain many individually approved network proposals.
  const data = JSON.parse(await file.text());
  const result = composeSchema.safeParse(data);
  if (!result.success) throw Error('需要 compose 创作源稿。请检查 ' + result.error.issues[0].path.join('.'));
  await desktop.submit(result.data, true, file.name, undefined, book.revision);
}
export function download(name: string, text: string) {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 30000);
}
