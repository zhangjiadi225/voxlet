"""Generic CLI entrypoint for assembling and validating `.vxrig` particle rigs.

Usage:
    python3 scripts/authoring/rig ASSETS --out X.vxrig [--voxlet voxlet] [--motion PATH/motion.json | --recipe PATH/recipe.json]
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
from typing import Callable, Iterable, Optional, Sequence

MAGIC = b"VXLRIG01"


def _load_builders() -> tuple[Callable[..., tuple], Callable[..., tuple[bytes, bytes]]]:
    """Import sibling `layers` and `motion` modules for both direct and `-m` runs."""
    if __package__:
        from .layers import load_layers
        from .motion import encode_motion
    else:
        from layers import load_layers
        from motion import encode_motion
    return load_layers, encode_motion


def _assemble_from_recipe(
    recipe_path: Path,
    assets_dir: Path,
    load_layers: Callable[..., tuple],
    used_paths: list[Path],
) -> tuple[int, int, bytes, bytes, bytes, bytes]:
    """Lazily compile `--recipe` and serialize/budget-check its motion payload."""
    try:
        if __package__:
            from .motion import encode_compiled_motion
            from .recipe import compile_recipe
        else:
            from motion import encode_compiled_motion
            from recipe import compile_recipe
        asset, width, height, parts, rgba_bytes, owners_bytes, spec, motion_payload = (
            compile_recipe(recipe_path, assets_dir, load_layers, used_paths)
        )
    except ModuleNotFoundError as exc:
        if exc.name == "scipy" or (exc.name and exc.name.startswith("scipy.")):
            raise RuntimeError(
                "--recipe requires SciPy, which is not installed. "
                "Install it with: python3 -m pip install scipy"
            ) from None
        raise
    spec_json, motion_payload = encode_compiled_motion(
        spec, motion_payload, asset, width, height, parts
    )
    return width, height, rgba_bytes, owners_bytes, spec_json, motion_payload


def _check_target_regular_or_absent(path: Path) -> None:
    """Reject symlinks, directories, and other non-regular existing targets."""
    try:
        st = os.lstat(path)
    except FileNotFoundError:
        return
    if not stat.S_ISREG(st.st_mode):
        raise ValueError(f"Refusing to overwrite non-regular file: {path}")


def _paths_collide(out_path: Path, candidate: Path) -> bool:
    """Return True if output path refers to the same location as an input path."""
    if os.path.lexists(out_path) and os.path.lexists(candidate):
        try:
            if os.path.samefile(out_path, candidate):
                return True
        except OSError:
            pass
    try:
        return out_path.resolve(strict=False) == candidate.resolve(strict=False)
    except OSError:
        return False


def _ensure_no_collision(target: Path, protected: Iterable[Path]) -> None:
    for path in protected:
        if _paths_collide(target, path):
            raise ValueError(f"Refusing to overwrite input path: {path}")


def _resolve_voxlet_path(voxlet_cmd: str) -> Optional[Path]:
    """Resolve `voxlet_cmd` via PATH or local filesystem if present."""
    resolved = shutil.which(voxlet_cmd)
    if resolved:
        return Path(resolved).resolve(strict=False)
    candidate = Path(voxlet_cmd)
    return candidate.resolve(strict=False) if candidate.exists() else None


def _run_voxlet_check(voxlet_cmd: str, candidate: Path) -> str:
    """Validate a candidate `.vxrig` file using `voxlet check`."""
    try:
        proc = subprocess.run(
            [voxlet_cmd, "check", str(candidate)],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as exc:
        raise RuntimeError(f"Failed to execute voxlet CLI '{voxlet_cmd}': {exc}") from exc

    if proc.returncode != 0:
        details = "\n".join(p for p in (proc.stderr.strip(), proc.stdout.strip()) if p)
        message = f"voxlet check failed (exit {proc.returncode})"
        raise RuntimeError(f"{message}: {details}" if details else message)

    return proc.stdout.strip()


def build_rig(
    assets_dir: Path,
    out_path: Path,
    voxlet_cmd: str = "voxlet",
    motion_path: Optional[Path] = None,
    recipe_path: Optional[Path] = None,
) -> Path:
    """Assemble, validate via `voxlet check`, and atomically write a `.vxrig` file."""
    if motion_path is not None and recipe_path is not None:
        raise ValueError("--motion and --recipe are mutually exclusive")
    if not isinstance(voxlet_cmd, str) or not voxlet_cmd.strip():
        raise ValueError("--voxlet must be a non-empty command or path")
    if not str(out_path) or out_path.name in ("", ".", ".."):
        raise ValueError(f"Invalid output file path: {out_path}")

    # Inspect the raw path before resolving so symlinks are never followed.
    _check_target_regular_or_absent(out_path)
    target = out_path.parent.resolve(strict=False) / out_path.name

    assets_resolved = assets_dir.resolve(strict=False)
    initial_protected: list[Path] = [
        assets_resolved,
        assets_resolved / "source.png",
        assets_resolved / "manifest.json",
    ]
    if motion_path is not None:
        initial_protected.append(motion_path.resolve(strict=False))
    if recipe_path is not None:
        initial_protected.append(recipe_path.resolve(strict=False))
    voxlet_resolved = _resolve_voxlet_path(voxlet_cmd)
    if voxlet_resolved is not None:
        initial_protected.append(voxlet_resolved)
    _ensure_no_collision(target, initial_protected)

    load_layers, encode_motion = _load_builders()
    used_paths: list[Path] = []
    if recipe_path is not None:
        width, height, rgba_bytes, owners_bytes, spec_json, motion_payload = (
            _assemble_from_recipe(recipe_path, assets_dir, load_layers, used_paths)
        )
    else:
        asset, width, height, parts, rgba_bytes, owners_bytes = load_layers(
            assets_dir, used_paths=used_paths
        )
        spec_json, motion_payload = encode_motion(
            motion_path, asset, width, height, parts, used_paths=used_paths
        )

    if len(rgba_bytes) != width * height * 4:
        raise ValueError(
            f"RGBA payload length mismatch: expected {width * height * 4}, got {len(rgba_bytes)}"
        )
    if len(owners_bytes) != width * height * 2:
        raise ValueError(
            f"Owners payload length mismatch: expected {width * height * 2}, got {len(owners_bytes)}"
        )
    _ensure_no_collision(target, used_paths)

    target.parent.mkdir(parents=True, exist_ok=True)
    stem = target.stem or "rig"
    tmp_path: Optional[Path] = None
    committed = False

    try:
        # Use a sibling temp file with `.vxrig` suffix so `voxlet check` recognizes it
        # and `os.replace` stays atomic on the same filesystem.
        with tempfile.NamedTemporaryFile(
            mode="wb",
            dir=target.parent,
            prefix=f".{stem}.",
            suffix=".vxrig",
            delete=False,
        ) as tmp_fh:
            tmp_path = Path(tmp_fh.name)
            tmp_fh.write(MAGIC)
            tmp_fh.write(struct.pack("<I", len(spec_json)))
            tmp_fh.write(spec_json)
            tmp_fh.write(rgba_bytes)
            tmp_fh.write(owners_bytes)
            if motion_payload:
                tmp_fh.write(motion_payload)
            tmp_fh.flush()

        _run_voxlet_check(voxlet_cmd, tmp_path)
        _check_target_regular_or_absent(target)
        os.replace(tmp_path, target)
        committed = True
    finally:
        if not committed and tmp_path is not None:
            try:
                tmp_path.unlink()
            except OSError:
                pass

    return target


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Assemble a .vxrig particle rig from 2D assets and optional "
            "motion or recipe data, verify it with `voxlet check`, and write it atomically."
        )
    )
    parser.add_argument(
        "assets",
        type=Path,
        help=(
            "Input assets directory containing source.png (plus manifest.json and layer PNGs "
            "unless --recipe defines parts)."
        ),
    )
    parser.add_argument("--out", "-o", required=True, type=Path, help="Output .vxrig file path.")
    parser.add_argument(
        "--voxlet",
        default="voxlet",
        help="Path or command name for the voxlet CLI binary (default: voxlet).",
    )
    source_group = parser.add_mutually_exclusive_group()
    source_group.add_argument(
        "--motion",
        type=Path,
        default=None,
        help="Optional motion.json file describing motion spec and binary payload.",
    )
    source_group.add_argument(
        "--recipe",
        type=Path,
        default=None,
        help="Optional recipe.json file for compiling rig layers, spec, and motion payload.",
    )
    return parser


def main(argv: Optional[Sequence[str]] = None) -> int:
    args = _build_parser().parse_args(argv)
    try:
        out = build_rig(
            assets_dir=args.assets,
            out_path=args.out,
            voxlet_cmd=args.voxlet,
            motion_path=args.motion,
            recipe_path=args.recipe,
        )
    except (ValueError, OSError, RuntimeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    print(f"OK: {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
