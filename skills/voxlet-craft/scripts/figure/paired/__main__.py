"""CLI entry point for `python -m paired`."""

from __future__ import annotations

from .bundle import main

if __name__ == "__main__":
    raise SystemExit(main())
