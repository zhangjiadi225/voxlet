#!/usr/bin/env bash
set -euo pipefail

tag="${VOXLET_VIDEO_SHOWCASE_TAG:-studio-media-v1}"
base="https://github.com/zhangjiadi225/voxlet/releases/download/$tag"
mkdir -p "$VOXLET_VIDEO_SHOWCASE_DIR"
cd "$VOXLET_VIDEO_SHOWCASE_DIR"

# Expose the default release manifest only after its local video files are ready.
for file in thumb_20s_60fps.png source_20s_1080p60.mp4 particle_reconstructed_20s_1080p60.mp4 manifest.json; do
  [[ -s "$file" ]] && continue
  tmp="$(mktemp "./$file.XXXXXXXX")"
  trap 'rm -f "$tmp"' EXIT
  curl -fsSL "$base/$file" -o "$tmp"
  mv "$tmp" "$file"
  trap - EXIT
done
