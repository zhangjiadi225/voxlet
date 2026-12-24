#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"
BIN="$REPO_ROOT/target/release/voxlet"
FETCHED="$SCRIPT_DIR/.fetched"

SOURCE="aboutme-pets"
if [[ "${1:-}" == "--source" && -n "${2:-}" ]]; then
  SOURCE="$2"
elif [[ "${1:-}" == --source=* ]]; then
  SOURCE="${1#--source=}"
elif [[ -n "${1:-}" ]]; then
  echo "Usage: $0 [--source aboutme-pets|crosspet]" >&2
  exit 1
fi

if [[ ! -x "$BIN" ]]; then
  echo "Building voxlet CLI (release)..."
  (cd "$REPO_ROOT" && cargo build --release -p voxlet-cli)
fi

url_encode() {
  python3 -c 'import urllib.parse, sys; print(urllib.parse.quote(sys.argv[1]))' "$1"
}

case "$SOURCE" in
  aboutme-pets)
    RAW_DIR="$FETCHED/raw_dsh"
    PACK_DIR="$FETCHED/pack"
    SCENE_DIR="$FETCHED/scene"
    BUNDLE="$FETCHED/deepseek-whale-stage.vxc"
    QA_DIR="$FETCHED/qa"
    BASE_URL="https://raw.githubusercontent.com/hunmer/aboutme-pets/main/pets/dsh/spritesheet"

    rm -rf "$PACK_DIR" "$SCENE_DIR" "$QA_DIR"
    mkdir -p "$RAW_DIR" "$QA_DIR"

    # Fetch 4 real native-RGBA WebP spritesheets + JSON manifests
    ACTIONS=(
      "idle:待机呼吸休闲"
      "coding:写代码"
      "eat_rice:吃白饭"
      "pout:点击回应-傲娇生气"
    )
    ACTION_ARGS=()
    for pair in "${ACTIONS[@]}"; do
      clip="${pair%%:*}"
      name="${pair#*:}"
      enc="$(url_encode "$name")"
      webp="$RAW_DIR/${clip}.webp"
      json="$RAW_DIR/${clip}.json"
      if [[ ! -s "$webp" ]]; then
        echo "Downloading ${name}.webp -> ${clip}.webp ..."
        curl -fsSL "${BASE_URL}/${enc}.webp" -o "$webp"
      fi
      if [[ ! -s "$json" ]]; then
        echo "Downloading ${name}.json -> ${clip}.json ..."
        curl -fsSL "${BASE_URL}/${enc}.json" -o "$json"
      fi
      ACTION_ARGS+=(--action "${clip}:${webp}:${json}")
    done

    echo "Dissecting 4 animated actions via voxlet dissect-sprite ..."
    "$BIN" dissect-sprite \
      "${ACTION_ARGS[@]}" \
      --id deepseek_whale \
      --max-frames 16 \
      --target-height 160 \
      --world-height 28 \
      --align auto \
      --out-pack "$PACK_DIR" \
      --out-scene "$SCENE_DIR"

    echo "Compiling & checking bundle -> $BUNDLE ..."
    "$BIN" build "$SCENE_DIR/scene.json" --out "$BUNDLE"
    "$BIN" check "$BUNDLE"

    echo "Rendering GPU QA preview & per-action GIFs -> $QA_DIR ..."
    "$BIN" render-qa "$BUNDLE" --out "$QA_DIR/idle" \
      --width 520 --height 520 --upscale 1 --clip idle \
      --gif-frames 16 --gif-width 360 --gif-height 360 --gif-step-ms 625 --gif-delay-ms 140
    for clip in coding eat_rice pout; do
      "$BIN" render-qa "$BUNDLE" --out "$QA_DIR/${clip}" \
        --width 520 --height 520 --upscale 1 --clip "$clip" \
        --gif-frames 16 --gif-width 360 --gif-height 360 --gif-step-ms 625 --gif-delay-ms 140
    done
    echo "Done! Outputs in $FETCHED"
    ;;

  crosspet)
    RAW_DIR="$FETCHED/raw_crosspet"
    PACK_DIR="$FETCHED/pack_crosspet"
    SCENE_DIR="$FETCHED/scene_crosspet"
    BUNDLE="$FETCHED/deepseek-whale-crosspet.vxc"
    QA_DIR="$FETCHED/qa_crosspet"
    BASE_URL="https://raw.githubusercontent.com/lokicorvus/crosspet/main/characters/deepseek"

    rm -rf "$PACK_DIR" "$SCENE_DIR" "$QA_DIR"
    mkdir -p "$RAW_DIR" "$QA_DIR"

    STATES=(idle idle-blink thinking deepthink writing eat swim happy pout sleeping)
    for st in "${STATES[@]}"; do
      dst="$RAW_DIR/${st}.webp"
      if [[ ! -s "$dst" ]]; then
        echo "Downloading ${st}.webp ..."
        curl -fsSL "${BASE_URL}/${st}.webp" -o "$dst"
      fi
    done

    STATES_CSV="$(IFS=,; echo "${STATES[*]}")"
    echo "Dissecting ${#STATES[@]} crosspet states via voxlet dissect-sprite --from-dir ..."
    "$BIN" dissect-sprite \
      --from-dir "$RAW_DIR" \
      --states "$STATES_CSV" \
      --id deepseek_crosspet \
      --target-height 160 \
      --world-height 28 \
      --fps 2 \
      --out-pack "$PACK_DIR" \
      --out-scene "$SCENE_DIR"

    echo "Compiling & checking bundle -> $BUNDLE ..."
    "$BIN" build "$SCENE_DIR/scene.json" --out "$BUNDLE"
    "$BIN" check "$BUNDLE"

    echo "Rendering GPU QA preview & tour GIF -> $QA_DIR ..."
    "$BIN" render-qa "$BUNDLE" --out "$QA_DIR/tour" \
      --width 520 --height 520 --upscale 1 --clip tour \
      --gif-frames 10 --gif-width 360 --gif-height 360 --gif-step-ms 500 --gif-delay-ms 450
    for st in idle thinking writing swim eat; do
      "$BIN" render-qa "$BUNDLE" --out "$QA_DIR/${st}" \
        --width 520 --height 520 --upscale 1 --clip "$st" \
        --gif-frames 0
    done
    echo "Done! Outputs in $FETCHED"
    ;;

  *)
    echo "Unknown --source '$SOURCE' (expected aboutme-pets or crosspet)" >&2
    exit 1
    ;;
esac
