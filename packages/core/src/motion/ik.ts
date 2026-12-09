export type Vec3 = [number, number, number];

/**
 * Analytic two-bone inverse kinematics solver using the law of cosines.
 * Returns the middle joint (knee or elbow) position between `root` and `target`.
 */
export function solveTwoBoneIK(
  root: Vec3,
  target: Vec3,
  upperLen: number,
  lowerLen: number,
  bendHint: Vec3
): Vec3 {
  const rx = target[0] - root[0];
  const ry = target[1] - root[1];
  const rz = target[2] - root[2];
  const len = Math.hypot(rx, ry, rz) || 1e-6;
  const ux = rx / len;
  const uy = ry / len;
  const uz = rz / len;

  const minReach = Math.abs(upperLen - lowerLen) + 1e-3;
  const maxReach = upperLen + lowerLen - 1e-3;
  const d = Math.min(Math.max(len, minReach), Math.max(minReach, maxReach));

  const cosA = Math.max(-1, Math.min(1, (upperLen * upperLen + d * d - lowerLen * lowerLen) / (2 * upperLen * d)));
  const sinA = Math.sqrt(Math.max(0, 1 - cosA * cosA));

  // Orthonormalize bendHint against the limb axis (u)
  const along = bendHint[0] * ux + bendHint[1] * uy + bendHint[2] * uz;
  let px = bendHint[0] - along * ux;
  let py = bendHint[1] - along * uy;
  let pz = bendHint[2] - along * uz;
  const pLen = Math.hypot(px, py, pz);
  if (pLen < 1e-6) {
    // Pick a stable fallback perpendicular when hint aligns with limb axis
    if (Math.abs(uz) < 0.9) {
      px = -uy;
      py = ux;
      pz = 0;
    } else {
      px = 1;
      py = 0;
      pz = 0;
    }
    const fLen = Math.hypot(px, py, pz) || 1;
    px /= fLen;
    py /= fLen;
    pz /= fLen;
  } else {
    px /= pLen;
    py /= pLen;
    pz /= pLen;
  }

  return [
    root[0] + ux * upperLen * cosA + px * upperLen * sinA,
    root[1] + uy * upperLen * cosA + py * upperLen * sinA,
    root[2] + uz * upperLen * cosA + pz * upperLen * sinA,
  ];
}

export function evaluateTwoBoneLimb(
  root: Vec3,
  target: Vec3,
  upperLen: number,
  lowerLen: number,
  bendHint: Vec3
): { root: Vec3; mid: Vec3; end: Vec3 } {
  const mid = solveTwoBoneIK(root, target, upperLen, lowerLen, bendHint);
  return { root: [...root], mid, end: [...target] };
}
