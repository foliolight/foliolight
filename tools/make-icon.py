#!/usr/bin/env python3
# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0

"""Draw the app icon: a page with lines, in neutral greys. No dependencies."""

import struct
import zlib
from pathlib import Path

ICONS = Path(__file__).parent.parent / "app/src-tauri/icons"


def inside(x: float, y: float, box: tuple, radius: float) -> bool:
    left, top, right, bottom = box
    if not (left <= x <= right and top <= y <= bottom):
        return False
    dx = max(left + radius - x, x - (right - radius), 0)
    dy = max(top + radius - y, y - (bottom - radius), 0)
    return dx * dx + dy * dy <= radius * radius


def color(x: float, y: float) -> tuple:
    """Color at a point of a 1 by 1 square."""
    if not inside(x, y, (0.17, 0.06, 0.83, 0.94), 0.07):
        return (0, 0, 0, 0)
    for i, end in enumerate((0.70, 0.62, 0.70, 0.52)):
        top = 0.27 + i * 0.135
        if inside(x, y, (0.30, top, end, top + 0.055), 0.025):
            return (245, 243, 239, 255)
    return (68, 64, 60, 255)


def png(size: int) -> bytes:
    rows = bytearray()
    for row in range(size):
        rows.append(0)
        for column in range(size):
            total = [0, 0, 0, 0]
            for sub in range(16):
                r, g, b, a = color(
                    (column + (sub % 4 + 0.5) / 4) / size, (row + (sub // 4 + 0.5) / 4) / size
                )
                for i, v in enumerate((r * a, g * a, b * a, a)):
                    total[i] += v
            alpha = total[3]
            rows += bytes(round(t / alpha) if alpha else 0 for t in total[:3])
            rows.append(round(alpha / 16))

    def chunk(kind: bytes, data: bytes) -> bytes:
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(bytes(rows), 9))
        + chunk(b"IEND", b"")
    )


def main() -> None:
    ICONS.mkdir(parents=True, exist_ok=True)
    (ICONS / "icon.png").write_bytes(png(512))
    sizes = (16, 24, 32, 48, 64, 256)
    images = [png(size) for size in sizes]
    offset = 6 + 16 * len(sizes)
    head = struct.pack("<HHH", 0, 1, len(sizes))
    for size, image in zip(sizes, images):
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(image), offset)
        offset += len(image)
    (ICONS / "icon.ico").write_bytes(head + b"".join(images))


main()
