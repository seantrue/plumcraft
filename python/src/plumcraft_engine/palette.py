"""The PALETTE value, as `crates/proto/src/palette.rs` (docs/research/31-palettes.md): sRGB colours in
order, a JSON list of ``#rrggbb``. Read leniently (a colour upper case, ``#rgb``, without ``#``, or
``[r, g, b]`` in 0..1; the list as a string, or as text separated by commas, spaces or new lines);
anything else in the list is skipped. `crates/proto/fixtures/palette.json` pins it against Rust.

A node with a palette port takes and returns a list of ``#rrggbb`` strings."""

from __future__ import annotations

import json
import math
import re
from typing import Any

import numpy as np

MAX_COLORS = 4096
MAX_TEXT = 1 << 20
STRIP = (160, 32)

_HEX = re.compile(r"[0-9a-fA-F]+")


def unit_byte(x: float) -> int:
    """A channel in 0..1 as a byte: clamped, NaN 0, round half away from zero (as Rust's round)."""
    if math.isnan(x):
        return 0
    return int(math.floor(min(max(x, 0.0), 1.0) * 255.0 + 0.5))


def parse_hex(text: str) -> tuple[int, int, int] | None:
    t = text.strip()
    t = t[1:] if t.startswith("#") else t
    if not t.isascii() or not _HEX.fullmatch(t or "x"):
        return None
    if len(t) == 6:
        return (int(t[0:2], 16), int(t[2:4], 16), int(t[4:6], 16))
    if len(t) == 3:
        return (int(t[0], 16) * 17, int(t[1], 16) * 17, int(t[2], 16) * 17)
    return None


def _color(v: Any) -> tuple[int, int, int] | None:
    if isinstance(v, str):
        return parse_hex(v)
    if isinstance(v, list) and len(v) == 3:
        if not all(isinstance(x, (int, float)) and not isinstance(x, bool) and math.isfinite(x) for x in v):
            return None
        return (unit_byte(v[0]), unit_byte(v[1]), unit_byte(v[2]))
    return None


def parse_value(v: Any) -> list[tuple[int, int, int]]:
    """A palette as any side sends it; never fails (what holds no colours is an empty palette)."""
    if isinstance(v, list):
        return [c for c in (_color(x) for x in v) if c is not None][:MAX_COLORS]
    if isinstance(v, str):
        return parse_text(v)
    return []


def parse_text(text: str) -> list[tuple[int, int, int]]:
    if len(text.encode()) > MAX_TEXT:
        return []
    t = text.strip()
    if t.startswith("["):
        try:
            return parse_value(json.loads(t))
        except ValueError:
            pass
    parts = re.split(r"[,;\s]+", t)
    return [c for c in (parse_hex(p) for p in parts if p) if c is not None][:MAX_COLORS]


def hex_of(c: tuple[int, int, int]) -> str:
    return "#{:02x}{:02x}{:02x}".format(*c)


def to_value(p: list[tuple[int, int, int]]) -> list[str]:
    """The canonical value: ``["#rrggbb", …]``."""
    return [hex_of(c) for c in p]


def summary(p: list[tuple[int, int, int]]) -> str:
    return "palette, 1 colour" if len(p) == 1 else f"palette, {len(p)} colours"


def to_rows(p: list[tuple[int, int, int]]) -> list[float]:
    """A palette as the rows of an (N, 3) table, r, g, b in 0..1."""
    return [ch / 255.0 for c in p for ch in c]


def from_rows(values: list[float], cols: int) -> list[tuple[int, int, int]] | None:
    """A table's rows (row-major, ``cols`` columns) as a palette: the first three columns are r, g, b."""
    if cols < 3:
        return None
    n = len(values) // cols
    return [tuple(unit_byte(float(values[r * cols + k])) for k in range(3)) for r in range(min(n, MAX_COLORS))]  # type: ignore[misc]


def strip(p: list[tuple[int, int, int]], w: int = STRIP[0], h: int = STRIP[1]) -> np.ndarray | None:
    """An (h, w, 4) uint8 picture: the colours side by side in equal shares of the width, as Rust's."""
    if not p or w <= 0 or h <= 0:
        return None
    n = len(p)
    idx = np.minimum((np.arange(w, dtype=np.uint64) * n) // w, n - 1).astype(np.int64)
    colours = np.array([[*c, 255] for c in p], dtype=np.uint8)
    return np.ascontiguousarray(np.broadcast_to(colours[idx][None, :, :], (h, w, 4)))
