#!/bin/zsh
# macOS Finder-clickable launcher for the local Voxlet particle editor.
# Packaged layout: R/编辑器.command, R/editor/server.py, R/assets/*.vxrig,
# R/target/debug/voxlet, R/projects, R/tmp.
# Source layout defaults output directories to
# <repo>/.context/particle-editor/{projects,tmp} to avoid dirtying the worktree.
# Developers running from source may override paths via VOXLET_HOME,
# VOXLET_ASSET, VOXLET_BIN, VOXLET_OUT, VOXLET_TMP, VOXLET_TITLE,
# VOXLET_PYTHON, and VOXLET_PORT.

set -euo pipefail

# Prevent Python from writing __pycache__ bytecode directories in either mode.
export PYTHONDONTWRITEBYTECODE=1

# Resolve script directory and workspace/package root.
SCRIPT_DIR="${0:A:h}"
if [[ -n "${VOXLET_HOME:-}" ]]; then
  ROOT="${VOXLET_HOME:A}"
elif [[ -f "$SCRIPT_DIR/editor/server.py" ]]; then
  ROOT="$SCRIPT_DIR"
elif [[ -f "$SCRIPT_DIR/server.py" && -f "$SCRIPT_DIR/../../Cargo.toml" ]]; then
  ROOT="${SCRIPT_DIR:h:h}"
else
  ROOT="$SCRIPT_DIR"
fi

cd "$ROOT"

# Resolve editor server script from packaged or source layout.
if [[ -f "$ROOT/editor/server.py" ]]; then
  SERVER="$ROOT/editor/server.py"
elif [[ -f "$SCRIPT_DIR/server.py" ]]; then
  SERVER="$SCRIPT_DIR/server.py"
elif [[ -f "$ROOT/apps/particle-editor/server.py" ]]; then
  SERVER="$ROOT/apps/particle-editor/server.py"
else
  print -u2 "错误：缺少编辑器服务脚本 server.py（已检查 $ROOT/editor 与 $SCRIPT_DIR）。"
  exit 1
fi

# Choose default output root: keep packaged layout under ROOT, but isolate
# source-mode runs under <repo>/.context/particle-editor.
if [[ -f "$ROOT/editor/server.py" ]]; then
  DEFAULT_DATA_ROOT="$ROOT"
elif [[ -f "$ROOT/Cargo.toml" && -f "$ROOT/apps/particle-editor/server.py" ]]; then
  DEFAULT_DATA_ROOT="$ROOT/.context/particle-editor"
else
  DEFAULT_DATA_ROOT="$ROOT"
fi

# Prepare project output and temporary directories (explicit overrides win).
OUT_DIR="${VOXLET_OUT:-$DEFAULT_DATA_ROOT/projects}"
TMP_DIR="${VOXLET_TMP:-$DEFAULT_DATA_ROOT/tmp}"
mkdir -p "$OUT_DIR" "$TMP_DIR"
export TMPDIR="$TMP_DIR"
export TEMP="$TMP_DIR"
export TMP="$TMP_DIR"

# Resolve .vxrig asset from VOXLET_ASSET (path or basename) or R/assets/*.vxrig.
ASSET=""
if [[ -n "${VOXLET_ASSET:-}" ]]; then
  if [[ -f "$VOXLET_ASSET" ]]; then
    ASSET="${VOXLET_ASSET:A}"
  elif [[ -f "$ROOT/assets/$VOXLET_ASSET" ]]; then
    ASSET="$ROOT/assets/$VOXLET_ASSET"
  elif [[ -f "$ROOT/assets/${VOXLET_ASSET}.vxrig" ]]; then
    ASSET="$ROOT/assets/${VOXLET_ASSET}.vxrig"
  else
    print -u2 "错误：环境变量 VOXLET_ASSET 指定的素材不存在：$VOXLET_ASSET"
    exit 1
  fi
else
  typeset -a ASSETS
  ASSETS=("$ROOT"/assets/*.vxrig(N))
  if (( ${#ASSETS[@]} == 0 )); then
    print -u2 "错误：未在 $ROOT/assets 目录中找到 .vxrig 素材文件。"
    print -u2 "请将素材放入该目录，或设置环境变量 VOXLET_ASSET 指定路径或文件名。"
    exit 1
  fi
  ASSET="${ASSETS[1]}"
fi

# Derive display title from VOXLET_TITLE or asset filename stem.
if [[ -n "${VOXLET_TITLE:-}" ]]; then
  TITLE="$VOXLET_TITLE"
else
  ASSET_STEM="${ASSET:t:r}"
  TITLE="${ASSET_STEM//[-_]/ }"
fi

# Resolve Python 3 interpreter without installing dependencies.
if [[ -n "${VOXLET_PYTHON:-}" ]]; then
  if [[ -x "$VOXLET_PYTHON" ]]; then
    PY="$VOXLET_PYTHON"
  elif command -v "$VOXLET_PYTHON" >/dev/null 2>&1; then
    PY="$(command -v "$VOXLET_PYTHON")"
  else
    print -u2 "错误：环境变量 VOXLET_PYTHON 无效或不可执行：$VOXLET_PYTHON"
    exit 1
  fi
elif command -v python3 >/dev/null 2>&1; then
  PY="$(command -v python3)"
else
  print -u2 "错误：未找到可用的 python3 解释器。"
  print -u2 "本脚本不会自动安装依赖，请先准备 Python 3.9+ 环境。"
  exit 1
fi

# Resolve voxlet binary: prefer VOXLET_BIN, then local target builds, then PATH.
if [[ -n "${VOXLET_BIN:-}" ]]; then
  if [[ -x "$VOXLET_BIN" ]]; then
    EXE="$VOXLET_BIN"
  elif command -v "$VOXLET_BIN" >/dev/null 2>&1; then
    EXE="$(command -v "$VOXLET_BIN")"
  else
    print -u2 "错误：环境变量 VOXLET_BIN 无效或不可执行：$VOXLET_BIN"
    exit 1
  fi
elif [[ -x "$ROOT/target/debug/voxlet" ]]; then
  EXE="$ROOT/target/debug/voxlet"
elif [[ -x "$ROOT/target/release/voxlet" ]]; then
  EXE="$ROOT/target/release/voxlet"
elif command -v voxlet >/dev/null 2>&1; then
  EXE="$(command -v voxlet)"
else
  print -u2 "错误：未找到 voxlet 可执行文件。"
  print -u2 "本机开发版请先手动运行：cargo build -p voxlet-cli"
  print -u2 "或设置环境变量 VOXLET_BIN 指向可执行文件（本脚本禁止自动编译或安装）。"
  exit 1
fi

PORT="${VOXLET_PORT:-0}"

# Print local-only usage guidance before starting the editor server.
print "=================================================="
print "Voxlet 实时粒子编辑器（仅本机服务）"
print "说明："
print "  1. 本服务仅在本机运行，不会对外网开放。"
print "  2. 服务启动后，请在浏览器中手动打开下方输出的地址。"
print "  3. 按 Ctrl+C 停止服务并退出。"
print "--------------------------------------------------"
print "根目录  : $ROOT"
print "标题    : $TITLE"
print "Python  : $PY"
print "Voxlet  : $EXE"
print "素材    : $ASSET"
print "服务脚本: $SERVER"
print "项目目录: $OUT_DIR"
print "临时目录: $TMP_DIR"
print "=================================================="

exec "$PY" -B "$SERVER" "$EXE" "$ASSET" --out "$OUT_DIR" --port "$PORT" --title "$TITLE"
