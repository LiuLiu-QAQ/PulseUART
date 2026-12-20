#!/usr/bin/env python3
"""Generate the multi-resolution application icon without external packages."""

from __future__ import annotations

import math
import pathlib
import struct
import zlib


def rounded_box_distance(x: float, y: float, half: float, radius: float) -> float:
    qx = abs(x) - half + radius
    qy = abs(y) - half + radius
    outside = math.hypot(max(qx, 0.0), max(qy, 0.0))
    inside = min(max(qx, qy), 0.0)
    return outside + inside - radius


def segment_distance(
    px: float, py: float, ax: float, ay: float, bx: float, by: float
) -> float:
    vx, vy = bx - ax, by - ay
    wx, wy = px - ax, py - ay
    length_squared = vx * vx + vy * vy
    if length_squared == 0.0:
        return math.hypot(wx, wy)
    t = max(0.0, min(1.0, (wx * vx + wy * vy) / length_squared))
    return math.hypot(px - (ax + t * vx), py - (ay + t * vy))


def mix(a: tuple[int, int, int], b: tuple[int, int, int], t: float) -> tuple[int, int, int]:
    return (
        round(a[0] + (b[0] - a[0]) * t),
        round(a[1] + (b[1] - a[1]) * t),
        round(a[2] + (b[2] - a[2]) * t),
    )


WAVEFORM = [
    (0.15, 0.56),
    (0.32, 0.56),
    (0.41, 0.34),
    (0.51, 0.72),
    (0.61, 0.42),
    (0.70, 0.56),
    (0.85, 0.56),
]


def sample_color(u: float, v: float) -> tuple[int, int, int, int]:
    x = u - 0.5
    y = v - 0.5
    distance = rounded_box_distance(x, y, 0.46, 0.15)
    if distance > 0.0:
        return (0, 0, 0, 0)

    top = (9, 27, 43)
    bottom = (17, 65, 88)
    color = mix(top, bottom, max(0.0, min(1.0, 0.35 * u + 0.65 * v)))

    if distance > -0.022:
        color = mix(color, (47, 183, 201), 0.92)

    line_distance = min(
        segment_distance(u, v, WAVEFORM[i][0], WAVEFORM[i][1], WAVEFORM[i + 1][0], WAVEFORM[i + 1][1])
        for i in range(len(WAVEFORM) - 1)
    )

    if line_distance < 0.075:
        glow = max(0.0, 1.0 - line_distance / 0.075)
        color = mix(color, (26, 113, 131), glow * glow * 0.42)
    if line_distance <= 0.032:
        color = mix((82, 227, 194), (150, 247, 224), 0.35 * (1.0 - line_distance / 0.032))

    return (color[0], color[1], color[2], 255)


def render_icon(size: int) -> bytes:
    supersample = 2 if size >= 256 else 4
    rows = bytearray()
    for py in range(size):
        rows.append(0)
        for px in range(size):
            red = green = blue = alpha = 0
            for sy in range(supersample):
                v = (py + (sy + 0.5) / supersample) / size
                for sx in range(supersample):
                    u = (px + (sx + 0.5) / supersample) / size
                    r, g, b, a = sample_color(u, v)
                    red += r * a
                    green += g * a
                    blue += b * a
                    alpha += a
            count = supersample * supersample
            if alpha == 0:
                rows.extend((0, 0, 0, 0))
            else:
                rows.extend(
                    (
                        round(red / alpha),
                        round(green / alpha),
                        round(blue / alpha),
                        round(alpha / count),
                    )
                )
    return bytes(rows)


def png_chunk(kind: bytes, payload: bytes) -> bytes:
    return (
        struct.pack(">I", len(payload))
        + kind
        + payload
        + struct.pack(">I", zlib.crc32(kind + payload) & 0xFFFFFFFF)
    )


def render_png(size: int) -> bytes:
    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    pixels = render_icon(size)
    return (
        b"\x89PNG\r\n\x1a\n"
        + png_chunk(b"IHDR", header)
        + png_chunk(b"IDAT", zlib.compress(pixels, 9))
        + png_chunk(b"IEND", b"")
    )


def write_ico(path: pathlib.Path) -> None:
    sizes = [16, 32, 48, 256]
    images = [(size, render_png(size)) for size in sizes]
    header = struct.pack("<HHH", 0, 1, len(images))
    directory = bytearray()
    payload = bytearray()
    offset = 6 + 16 * len(images)
    for size, image in images:
        directory.extend(
            struct.pack(
                "<BBBBHHII",
                0 if size == 256 else size,
                0 if size == 256 else size,
                0,
                0,
                1,
                32,
                len(image),
                offset,
            )
        )
        payload.extend(image)
        offset += len(image)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(header + directory + payload)


if __name__ == "__main__":
    output = pathlib.Path(__file__).resolve().parent.parent / "resources" / "app.ico"
    write_ico(output)
    print(f"Wrote {output} ({output.stat().st_size} bytes)")
