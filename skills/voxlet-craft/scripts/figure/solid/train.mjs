// Learn a small shape prior from real measured examples. Only sections and
// semantic landmarks enter the fit, never hints or optimized candidates.
import { read } from './engine.mjs';
import { train } from './profile.mjs';

const records = process.argv.slice(2).map(path => {
  const { measurement } = read(path);
  const pin = measurement?.evidence.candidates.find(c => c.kind === 'named_piece' || c.kind === 'named_weights');
  if (!pin) throw Error('Expected a head node or head skin cluster in ' + path);
  return { rows: measurement.profile.rows, head_end: pin.head_end };
});
console.log(JSON.stringify(train(records)));
