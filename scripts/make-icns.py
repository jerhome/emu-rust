#!/usr/bin/env python3
"""Writes emu-rust.icns from the rendered PNGs, or checks its entry types (--check). Standard library only.

    make-icns.py <png dir with 16.png ... 1024.png> <dest.icns>
    make-icns.py --check <file.icns>

16 and 32 px are stored as raw RGB planes plus an 8-bit mask, not as PNG: the icp4/icp5/icp6 PNG types
are shown as random pixels in the Finder for an application bundle (seen on macOS 12.7).
"""

import struct
import sys
import zlib

# (RGB type, mask type, pixel size)
RAW = [(b"is32", b"s8mk", 16), (b"il32", b"l8mk", 32)]
# (PNG type, pixel size); ic11 to ic14 are the @2x images.
PNG = [(b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024),
       (b"ic11", 32), (b"ic12", 64), (b"ic13", 256), (b"ic14", 512)]
PNG_MAGIC = b"\x89PNG\r\n\x1a\n"


def read_rgba(data, size):
    """Pixels of a size x size, 8-bit RGBA, non-interlaced PNG (what gen-icons.sh renders)."""
    if data[:8] != PNG_MAGIC or struct.unpack(">IIBBBBB", data[16:29]) != (size, size, 8, 6, 0, 0, 0):
        sys.exit(f"expected a {size}x{size} 8-bit RGBA non-interlaced PNG")
    pos, idat = 8, b""
    while pos < len(data):
        length = struct.unpack(">I", data[pos:pos + 4])[0]
        if data[pos + 4:pos + 8] == b"IDAT":
            idat += data[pos + 8:pos + 8 + length]
        pos += 12 + length
    raw = zlib.decompress(idat)
    stride = size * 4
    out = bytearray()
    prev = bytes(stride)
    for y in range(size):
        kind = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for x in range(stride):
            a = line[x - 4] if x >= 4 else 0
            b = prev[x]
            c = prev[x - 4] if x >= 4 else 0
            if kind == 1:
                pred = a
            elif kind == 2:
                pred = b
            elif kind == 3:
                pred = (a + b) // 2
            elif kind == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if pa <= pb and pa <= pc else b if pb <= pc else c
            else:
                pred = 0
            line[x] = (line[x] + pred) & 0xFF
        out += line
        prev = line
    return bytes(out)


def pack(plane):
    """icns run-length coding: n < 128 copies n+1 bytes, n >= 128 repeats the next byte n-125 times."""
    out, literal, i = bytearray(), bytearray(), 0

    def flush():
        for start in range(0, len(literal), 128):
            chunk = literal[start:start + 128]
            out.append(len(chunk) - 1)
            out.extend(chunk)
        literal.clear()

    while i < len(plane):
        run = 1
        while run < 130 and i + run < len(plane) and plane[i + run] == plane[i]:
            run += 1
        if run >= 3:
            flush()
            out.extend((run + 125, plane[i]))
        else:
            literal.extend(plane[i:i + run])
        i += run
    flush()
    return bytes(out)


def entry(kind, data):
    return kind + struct.pack(">I", 8 + len(data)) + data


def build(png_dir, dest):
    def png(size):
        with open(f"{png_dir}/{size}.png", "rb") as f:
            return f.read()

    body = b""
    for rgb, mask, size in RAW:
        pixels = read_rgba(png(size), size)
        body += entry(rgb, b"".join(pack(pixels[c::4]) for c in range(3)))
        body += entry(mask, pixels[3::4])
    for kind, size in PNG:
        body += entry(kind, png(size))
    with open(dest, "wb") as f:
        f.write(entry(b"icns", body))


def check(path):
    with open(path, "rb") as f:
        data = f.read()
    if data[:4] != b"icns" or struct.unpack(">I", data[4:8])[0] != len(data):
        sys.exit(f"{path}: not an icns file, or wrong total length")
    found, pos = [], 8
    while pos < len(data):
        length = struct.unpack(">I", data[pos + 4:pos + 8])[0]
        if length < 8 or pos + length > len(data):
            sys.exit(f"{path}: broken entry at byte {pos}")
        found.append(data[pos:pos + 4])
        pos += length
    expected = [t for rgb, mask, _ in RAW for t in (rgb, mask)] + [t for t, _ in PNG]
    if found != expected:
        sys.exit(f"{path}: entries {b' '.join(found).decode()}, expected {b' '.join(expected).decode()}")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    if sys.argv[1] == "--check":
        check(sys.argv[2])
    else:
        build(sys.argv[1], sys.argv[2])
