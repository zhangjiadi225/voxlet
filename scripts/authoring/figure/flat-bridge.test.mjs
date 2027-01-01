import { test } from 'node:test';
import assert from 'node:assert/strict';
import { crc32 } from 'node:zlib';
import { margin, drawing } from '../../../skills/voxlet-craft/scripts/figure/flat/project.mjs';
import { rgbaPng } from '../../../skills/voxlet-craft/scripts/figure/rgba-png.mjs';
import { probeLines } from '../../../skills/voxlet-craft/scripts/figure/flat/strain.mjs';
import { narrowJoin, bridge, bridgeTask } from '../../../skills/voxlet-craft/scripts/figure/flat/bridge.mjs';

test('optional border cannot push an 8K source outside the live budget', async () => {
  assert.equal(margin(400, 100),60);
  const p = margin(6500,8000);
  assert.ok(p > 0 && (6500+2*p)*(8000+2*p) < 8192**2);
  assert.equal(margin(8200,120),0);
  const input = rgbaPng(2,2,Buffer.alloc(16,255));
  const { source } = await drawing(input);
  assert.equal(source.representations.front.live.tiles.paper.png, input.toString('base64'));
  const marker = Buffer.alloc(20);
  marker.writeUInt32BE(8);
  marker.write('acTL',4);
  marker.writeUInt32BE(crc32(marker.subarray(4,16)),16);
  await assert.rejects(drawing(Buffer.concat([input.subarray(0,33),marker,input.subarray(33)])),/static frame/);
  await assert.rejects(drawing(input.subarray(0,-1)),/PNG chunk/);
});

test('line deviation is independent of rotation, elongation and motion along the chord', () => {
  const marks = [];
  const inspect = probeLines([[[6,3],[9,64]]],{ center:1, H:100 },marks);
  assert.equal(marks.length,7);
  const transformed = marks.map((_,i) => [1+i*i, 2+2*i*i]);
  assert.equal(inspect(transformed).bow,0);
  transformed[4][1] += 5;
  assert.ok(inspect(transformed).mean_bow > .02);
});

test('a narrow bridge and two long lower rails allow repartition without moving the stance', () => {
  const rows = Array.from({ length:101 },(_,i) => ({ y:300+i, spans_at_min:[Math.abs(i-50) < 5 ?
    [144,156] : [100,200]] }));
  const io = { base:{}, profile:() => ({ source:{ rows }, mask_consumers:[] }) };
  const g = { top:0, base:500, center:150, jaw:350, H:500, h:350, foot:29, clipped:true, requested:223, achieved:319 };
  const lines = [[[114,415],[115,491]],[[188,416],[188,490]]];
  const m = { detail:{ lines }, eye_gap:64, layers:[{}], evidence:{ feet:{ source:'outer' } } };
  assert.equal(narrowJoin(rows,g),355);
  const result = bridge(io,m,g);
  assert.equal(result.goal.step_heads,500/223);
  const { stations } = bridgeTask(result.goal,result.p).input;
  for (let i=1; i<stations.length; i++) {
    assert.ok(stations[i].at>stations[i-1].at && stations[i].to>stations[i-1].to);
    assert.ok(stations[i].scale[0] > 0);
  }
  assert.deepEqual(stations.slice(-3).map(s => s.scale[0]),[1,1,1]);
  assert.equal(stations.at(-1).rigid_from_previous,true);
  assert.equal(bridge(io,{ ...m, detail:{ lines:lines.slice(0,1) } },g),null);
  rows[50].spans_at_min.push([185,194]);
  assert.equal(bridge(io,m,g),null);
});
