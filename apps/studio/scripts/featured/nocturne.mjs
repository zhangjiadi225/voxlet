import { ffmpeg, plate } from './images.mjs';

// Staging requires a single indexed card for both skies. Quantize the two
// frames together so the original timeline can still switch at the same beat.
export function backdrop(setting) {
  const source = structuredClone(setting);
  const vista = source.representations.vista;
  const landscape = vista.layers[0];
  const data = Buffer.from(landscape.frames[0].flatMap(row => row.match(/../g))
    .map(key => vista.palette[key].slice(1) + 'ff').join(''), 'hex');
  const width = 832, height = 468;
  const scale = ({ data, width: w, height: h }) => ffmpeg([
    '-f','rawvideo','-pix_fmt','rgba','-s',w + 'x' + h,'-i','pipe:0',
    '-vf','scale=' + width + ':' + height + ':flags=lanczos','-pix_fmt','rgba','-f','rawvideo',
  ], data);
  const input = Buffer.concat([
    scale({ data, width: vista.canvas[0], height: vista.canvas[1] }), scale(plate('nocturne')),
  ]);
  const pixels = ffmpeg(['-f','rawvideo','-pix_fmt','rgba','-s',width + 'x' + height,'-i','pipe:0',
    '-filter_complex','split[a][b];[a]palettegen=reserve_transparent=0[p];[b][p]paletteuse=dither=bayer',
    '-pix_fmt','rgba','-f','rawvideo'], input);
  vista.canvas = [width,height];
  vista.palette = {};
  const colors = new Map();
  landscape.frames = [0,1].map(frame => Array.from({ length: height }, (_, y) => {
    let row = '';
    for (let x = 0; x < width; x++) {
      const rgb = pixels.readUInt32BE(4 * ((frame * height + y) * width + x)) >>> 8;
      if (!colors.has(rgb)) {
        const token = colors.size.toString(36).padStart(2, '0');
        colors.set(rgb, token);
        vista.palette[token] = '#' + rgb.toString(16).padStart(6, '0');
      }
      row += colors.get(rgb);
    }
    return row;
  }));
  landscape.keys.idle = landscape.keys.idle.map(({ frame }) => ({ frame: frame ? 1 : 0 }));
  return source;
}

export function enamel(base) {
  const source = structuredClone(base);
  const nodes = source.representations.solid.nodes;
  const tones = {
    '245,193,59': [242,181,83], '221,160,51': [199,127,51], '232,127,38': [183,81,34],
    '255,240,165': [255,229,155], '62,151,227': [56,156,193], '20,74,160': [28,77,118],
    '162,213,250': [161,239,244], '8,19,78': [8,24,49], '8,39,121': [14,44,84],
  };
  for (const part of ['stock','lock','grip','well','forearm','crown','solstice']) {
    for (const patch of Object.values(nodes[part].patches)) {
      const color = tones[patch.material.rgb.join()];
      if (color) patch.material.rgb = color;
    }
  }
  // Taper the broad rotating paint bands into individual broken dabs.
  // Keep the central wash long enough to cover the switch of backdrop.
  const swirl = nodes.vortex.patches;
  swirl.portal.shape.radius = 16.9;
  swirl.portal.material.rgb = [5, 13, 39];
  for (const [i, [name, dab]] of Object.entries(swirl).entries()) {
    if (name === 'portal') continue;
    const [x, y, z] = dab.center;
    const [w, h] = dab.shape.size;
    const phase = Math.sin(i * 17.41);
    const r = Math.hypot(x, z);
    const edge = (h * .37 + .23) / r;
    dab.center = [x * (1 + edge * phase), y, z * (1 + edge * phase)];
    dab.shape.size = [w * (.76 + .31 * phase), h * (.39 + .16 * Math.cos(i))];
    dab.spacing = .21;
    const [red, green, blue] = dab.material.rgb;
    const bright = red > 200;
    if (bright) dab.material.rgb = [255, 179 + i % 53, 86 + i % 78];
    swirl[name + '_dry'] = {
      ...dab, center: [x * (1 - edge), y + .01, z * (1 - edge)],
      shape: { kind: 'plane', size: [w * (.47 + phase * .27), .145] },
      material: { rgb: bright ? [249, 158, 62] : [red, Math.round(green * .82), blue], emissive: .11 },
    };
  }
  return source;
}
