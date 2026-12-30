import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { renderPreview, styleIds } from '../preview.mjs';

const out = fileURLToPath(new URL('../../target/style-previews/', import.meta.url));
for (const id of process.argv.length > 2 ? process.argv.slice(2) : styleIds) {
  renderPreview(id, join(out, id + '.png'));
  console.log('Rendered', id);
}
