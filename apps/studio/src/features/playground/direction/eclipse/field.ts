import tracks from '../../../../../art/featured/eclipse-tracks.json';
import particles from './particles.vert?raw';
import exposure from './exposure.frag?raw';
import type { chamber } from './timing';

type Sample = ReturnType<typeof chamber>;
const common = `#version 300 es
precision highp float;
precision highp int;
const float tau = 6.28318530718;
uniform float t, radius, angle, tilt, edge, seal, cut, power;
uniform vec2 centre, view;
vec2 heading(float a) { return vec2(cos(a),sin(a)); }
vec2 rotate(vec2 p, float a) {
    vec2 dir = heading(a);
    return dir*p.x + vec2(-dir.y,dir.x)*p.y;
}
float bell(float x) { return exp(-x*x); }
`;

const pointSpread = `
in vec3 energy;
out vec4 light;
void main() {
    vec2 w = 1. - abs(2.*gl_PointCoord-1.);
    light = vec4(energy*w.x*w.y,0.);
}`;

const fullscreen = `
out vec2 uv;
void main() {
    uv = vec2(gl_VertexID == 1 ? 2. : 0., gl_VertexID == 2 ? 2. : 0.);
    gl_Position = vec4(uv*2.-1.,0.,1.);
}`;

function pipeline(gl: WebGL2RenderingContext, vs: string, fs: string) {
  const program = gl.createProgram()!;
  for (const [kind, source] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]] as const) {
    const shader = gl.createShader(kind)!;
    gl.shaderSource(shader, common + source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
    gl.deleteShader(shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    const info = gl.getAttachedShaders(program)?.map(shader => gl.getShaderInfoLog(shader)).join('\n');
    gl.deleteProgram(program);
    throw Error('Eclipse shader: ' + info);
  }
  const names = ['t', 'radius', 'angle', 'tilt', 'edge', 'seal', 'cut', 'power'] as const;
  const floats = names.map(name => [gl.getUniformLocation(program, name), name] as const);
  const centre = gl.getUniformLocation(program, 'centre');
  const view = gl.getUniformLocation(program, 'view');
  return {
    program,
    use(s: Sample) {
      gl.useProgram(program);
      gl.uniform2f(centre, s.x, s.y);
      gl.uniform2f(view, gl.drawingBufferWidth, gl.drawingBufferHeight);
      for (const [location, name] of floats) gl.uniform1f(location, s[name]);
    },
  };
}

// The study's light field is additive and can exceed white by several stops.
// Without a blendable floating-point target keep the native eclipse visible.
export function createField(canvas: HTMLCanvasElement) {
  const gl = canvas.getContext('webgl2', { antialias: false, depth: false, alpha: false });
  if (!gl || !(gl.getExtension('EXT_color_buffer_float') || gl.getExtension('EXT_color_buffer_half_float'))) return;
  const dots = pipeline(gl, particles, pointSpread);
  const lens = pipeline(gl, fullscreen, exposure);
  const layer = gl.getUniformLocation(dots.program, 'layer');
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(tracks.flat()), gl.STATIC_DRAW);
  for (const index of [0, 1]) {
    gl.enableVertexAttribArray(index);
    gl.vertexAttribPointer(index, 4 - index, gl.FLOAT, false, 7 * 4, index * 16);
    gl.vertexAttribDivisor(index, 1);
  }
  const anchors = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, anchors);
  gl.vertexAttribPointer(2, 2, gl.FLOAT, false, 0, 0);
  gl.vertexAttribDivisor(2, 1);
  let count = 0;
  const target = gl.createFramebuffer();
  const field = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, field);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  gl.bindFramebuffer(gl.FRAMEBUFFER, target);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, field, 0);
  gl.blendFunc(gl.ONE, gl.ONE);
  let width = 0, height = 0;
  return {
    seed(points: number[]) {
      count = points.length / 2;
      gl.bindBuffer(gl.ARRAY_BUFFER, anchors);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(points), gl.STATIC_DRAW);
    },
    paint(s: Sample) {
      if (width !== canvas.width || height !== canvas.height) {
        width = canvas.width;
        height = canvas.height;
        gl.viewport(0, 0, width, height);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, width, height, 0, gl.RGBA, gl.HALF_FLOAT, null);
      }
      gl.bindFramebuffer(gl.FRAMEBUFFER, target);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.enable(gl.BLEND);
      dots.use(s);
      gl.uniform1i(layer, 7);
      gl.drawArrays(gl.POINTS, 0, 5760);
      if (count && ((s.t > 1 && s.t < 3.38) || (s.t > 5.6 && s.t < 7.25))) {
        gl.uniform1i(layer, 5);
        gl.disableVertexAttribArray(0);
        gl.disableVertexAttribArray(1);
        gl.enableVertexAttribArray(2);
        gl.drawArraysInstanced(gl.POINTS, 0, 64 * 24, count);
        gl.disableVertexAttribArray(2);
        gl.enableVertexAttribArray(0);
        gl.enableVertexAttribArray(1);
      }
      if (s.power > .0001) {
        gl.uniform1i(layer, 0);
        gl.drawArraysInstanced(gl.POINTS, 0, 525, tracks.length);
        gl.uniform1i(layer, 1);
        gl.drawArrays(gl.POINTS, 0, 21500);
        if (s.radius > .001) {
          gl.uniform1i(layer, 2);
          gl.drawArrays(gl.POINTS, 0, 51000);
        }
      }
      if (s.t > 5.652 && s.t < 6.7) {
        gl.uniform1i(layer, 3);
        gl.drawArrays(gl.POINTS, 0, 46750);
        gl.uniform1i(layer, 4);
        gl.drawArrays(gl.POINTS, 0, 1450 * 60);
      }
      if (s.t > 5.648 && s.t < 7.77) {
        gl.uniform1i(layer, 6);
        gl.drawArrays(gl.POINTS, 0, 46750);
      }
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.disable(gl.BLEND);
      gl.generateMipmap(gl.TEXTURE_2D);
      lens.use(s);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
    dispose() {
      gl.deleteFramebuffer(target);
      gl.deleteTexture(field);
      gl.deleteBuffer(buffer);
      gl.deleteBuffer(anchors);
      gl.deleteProgram(dots.program);
      gl.deleteProgram(lens.program);
    },
  };
}
