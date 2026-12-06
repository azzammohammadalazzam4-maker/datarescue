#!/usr/bin/env python3
"""Generate a deterministic, offline test dataset for DATARESCUE.

Every fixture is written from scratch here, and expected.json is derived from the
bytes actually written, so tests compare against ground truth instead of the
tool's own output. No third-party packages, no network.

Usage: python scripts/make_test_dataset.py [outdir]
"""

from __future__ import annotations

import hashlib
import json
import os
import random
import struct
import sys
import zlib

SEED = 1234


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


# --------------------------------------------------------------------------- #
# PDF
# --------------------------------------------------------------------------- #
def make_pdf(text: str = "DATARESCUE test document") -> bytes:
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
        b"/Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    stream = ("BT /F1 18 Tf 60 760 Td (" + text + ") Tj ET").encode("latin-1")
    objects.append(
        b"<< /Length " + str(len(stream)).encode() + b" >>\nstream\n" + stream + b"\nendstream"
    )

    out = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets = []
    for index, body in enumerate(objects, start=1):
        offsets.append(len(out))
        out += str(index).encode() + b" 0 obj\n" + body + b"\nendobj\n"
    xref_at = len(out)
    out += b"xref\n0 " + str(len(objects) + 1).encode() + b"\n"
    out += b"0000000000 65535 f \n"
    for offset in offsets:
        out += ("%010d 00000 n \n" % offset).encode()
    out += (
        b"trailer\n<< /Size " + str(len(objects) + 1).encode() + b" /Root 1 0 R >>\nstartxref\n"
        + str(xref_at).encode() + b"\n%%EOF\n"
    )
    return bytes(out)


# --------------------------------------------------------------------------- #
# PNG
# --------------------------------------------------------------------------- #
def chunk(kind: bytes, payload: bytes) -> bytes:
    return (
        struct.pack(">I", len(payload))
        + kind
        + payload
        + struct.pack(">I", zlib.crc32(kind + payload) & 0xFFFFFFFF)
    )


def make_png(width: int = 16, height: int = 16) -> bytes:
    raw = bytearray()
    for y in range(height):
        raw.append(0)  # filter: none
        for x in range(width):
            raw += bytes(((x * 16) & 0xFF, (y * 16) & 0xFF, 0x40))
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


# --------------------------------------------------------------------------- #
# JPEG
# --------------------------------------------------------------------------- #
def make_jpeg() -> bytes:
    """A structurally valid baseline JPEG skeleton (headers + entropy + EOI)."""
    out = bytearray(b"\xff\xd8")
    out += b"\xff\xe0" + struct.pack(">H", 16) + b"JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00"
    # Quantisation table
    table = bytes([16] * 64)
    out += b"\xff\xdb" + struct.pack(">H", 67) + b"\x00" + table
    # Frame header: 8-bit, 16x16, one component
    out += b"\xff\xc0" + struct.pack(">H", 11) + b"\x08" + struct.pack(">HH", 16, 16) + b"\x01\x01\x11\x00"
    # Huffman table (DC, id 0)
    out += b"\xff\xc4" + struct.pack(">H", 20) + b"\x00" + bytes([0] * 16) + bytes(range(12))
    # Scan header
    out += b"\xff\xda" + struct.pack(">H", 8) + b"\x01\x01\x00\x00\x3f\x00"
    out += bytes(((i * 37) & 0xFF) for i in range(256)).replace(b"\xff", b"\xff\x00")
    out += b"\xff\xd9"
    return bytes(out)


# --------------------------------------------------------------------------- #
# ZIP
# --------------------------------------------------------------------------- #
def make_zip(entries: dict[str, bytes]) -> bytes:
    out = bytearray()
    central = bytearray()
    for name, body in entries.items():
        crc = zlib.crc32(body) & 0xFFFFFFFF
        name_bytes = name.encode()
        offset = len(out)
        out += struct.pack("<IHHHHHIIIHH", 0x04034B50, 20, 0, 0, 0, 0, crc, len(body), len(body), len(name_bytes), 0)
        out += name_bytes + body
        central += struct.pack(
            "<IHHHHHHIIIHHHHHII",
            0x02014B50, 20, 20, 0, 0, 0, 0, crc, len(body), len(body), len(name_bytes), 0, 0, 0, 0, 0, offset,
        )
        central += name_bytes
    cd_at = len(out)
    out += central
    out += struct.pack("<IHHHHIIH", 0x06054B50, 0, 0, len(entries), len(entries), len(central), cd_at, 0)
    return bytes(out)


# --------------------------------------------------------------------------- #
# MP3
# --------------------------------------------------------------------------- #
def mp3_frame(payload: int) -> bytes:
    # MPEG-1 Layer III, 128 kbit/s, 44.1 kHz, no padding  -> 417 bytes
    header = b"\xff\xfb\x90\x64"
    return header + bytes(payload)


def make_mp3(frames: int = 8) -> bytes:
    return b"".join(mp3_frame((i * 13) & 0xFF) for i in range(frames))


# --------------------------------------------------------------------------- #
# MP4
# --------------------------------------------------------------------------- #
def box(kind: bytes, payload: bytes) -> bytes:
    return struct.pack(">I", len(payload) + 8) + kind + payload


def make_mp4() -> bytes:
    ftyp = box(b"ftyp", b"isom" + struct.pack(">I", 512) + b"isomiso2mp41")
    mdat = box(b"mdat", bytes((i * 7) & 0xFF for i in range(2048)))
    moov = box(
        b"moov",
        box(b"mvhd", b"\x00" * 100) + box(b"trak", box(b"tkhd", b"\x00" * 84)),
    )
    return ftyp + mdat + moov


# --------------------------------------------------------------------------- #
# SQLite
# --------------------------------------------------------------------------- #
def make_sqlite() -> bytes:
    try:
        import sqlite3  # noqa: PLC0415  (stdlib, optional at runtime)
    except ImportError:
        return b""

    import tempfile

    handle, path = tempfile.mkstemp(suffix=".sqlite")
    os.close(handle)
    try:
        connection = sqlite3.connect(path)
        connection.executescript(
            """
            CREATE TABLE files (id INTEGER PRIMARY KEY, name TEXT NOT NULL, size INTEGER, sha256 TEXT);
            CREATE TABLE sessions (id INTEGER PRIMARY KEY, started_at TEXT, note TEXT);
            """
        )
        for index in range(40):
            connection.execute(
                "INSERT INTO files (name, size, sha256) VALUES (?, ?, ?)",
                (f"document-{index:03d}.pdf", 1000 + index, sha256(f"doc-{index}".encode())),
            )
        connection.execute("INSERT INTO sessions (started_at, note) VALUES ('2026-12-06T10:00:00Z', 'fixture')")
        connection.commit()
        connection.close()
        with open(path, "rb") as fh:
            return fh.read()
    finally:
        try:
            os.unlink(path)
        except OSError:
            pass


# --------------------------------------------------------------------------- #
# Assembly
# --------------------------------------------------------------------------- #
def write(path: str, data: bytes) -> dict:
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as fh:
        fh.write(data)
    return {"path": path, "bytes": len(data), "sha256": sha256(data)}


def main() -> int:
    root = sys.argv[1] if len(sys.argv) > 1 else "test-data"
    rng = random.Random(SEED)
    expected: dict = {"seed": SEED, "files": {}, "image": {}, "notes": []}

    pdf, png, jpg = make_pdf(), make_png(), make_jpeg()
    zip_ok = make_zip({"readme.txt": b"DATARESCUE fixture\n", "data/table.csv": b"a,b\n1,2\n"})
    mp3, mp4 = make_mp3(), make_mp4()
    sqlite = make_sqlite()

    valid = {
        "document.pdf": pdf,
        "image.png": png,
        "photo.jpg": jpg,
        "archive.zip": zip_ok,
        "audio.mp3": mp3,
        "clip.mp4": mp4,
    }
    if sqlite:
        valid["db.sqlite"] = sqlite
    else:
        expected["notes"].append("sqlite3 module unavailable: db.sqlite was not generated")

    for name, body in valid.items():
        expected["files"][f"valid/{name}"] = write(os.path.join(root, "valid", name), body)

    damaged = {
        "truncated.pdf": pdf[: len(pdf) // 2],
        "broken-crc.png": png[:33] + b"\x00" * 4 + png[37:],
        "no-eof.jpg": jpg[:-2],
        "zip-no-central.zip": zip_ok[: len(zip_ok) - 22],
    }
    for name, body in damaged.items():
        expected["files"][f"damaged/{name}"] = write(os.path.join(root, "damaged", name), body)

    mislabeled = {"actually-png.jpg": png, "actually-zip.pdf": zip_ok}
    for name, body in mislabeled.items():
        expected["files"][f"mislabeled/{name}"] = write(os.path.join(root, "mislabeled", name), body)

    noise = bytes(rng.getrandbits(8) for _ in range(256 * 1024))
    expected["files"]["noise/random.bin"] = write(os.path.join(root, "noise", "random.bin"), noise)

    # Synthetic "unallocated" image with three planted signatures.
    image = bytearray(bytes(rng.getrandbits(8) for _ in range(64 * 1024)))
    planted = []
    cursor = 8192
    for name, body in (("pdf", pdf), ("png", png), ("jpg", jpg)):
        image[cursor : cursor + len(body)] = body
        planted.append({"format": name, "offset": cursor, "length": len(body), "sha256": sha256(body)})
        cursor += len(body) + 12288
    expected["image"]["planted.img"] = write(os.path.join(root, "image", "planted.img"), bytes(image))
    expected["image"]["planted"] = planted

    # Contiguous "deleted" payload in an otherwise zero image.
    unallocated = bytearray(96 * 1024)
    start = 24 * 1024
    unallocated[start : start + len(pdf)] = pdf
    expected["image"]["unallocated.img"] = write(os.path.join(root, "image", "unallocated.img"), bytes(unallocated))
    expected["image"]["unallocated"] = {"offset": start, "length": len(pdf), "sha256": sha256(pdf)}

    with open(os.path.join(root, "expected.json"), "w", encoding="utf-8") as fh:
        json.dump(expected, fh, indent=2, sort_keys=True)

    with open(os.path.join(root, "README.txt"), "w", encoding="utf-8") as fh:
        fh.write(
            "DATARESCUE test dataset\n"
            f"seed={SEED}\n"
            "All content is synthetic and safe to share.\n"
            "valid/       structurally valid fixtures\n"
            "damaged/     truncated, CRC-broken, missing-EOI, missing-central-directory\n"
            "mislabeled/  real content under a wrong extension\n"
            "noise/       random bytes: a correct scanner finds nothing here\n"
            "image/       planted.img (3 signatures) and unallocated.img\n"
            "expected.json ground truth: offsets, lengths and SHA-256\n"
        )

    total = sum(entry["bytes"] for entry in expected["files"].values())
    total += sum(entry["bytes"] for entry in expected["image"].values() if isinstance(entry, dict) and "bytes" in entry)
    print(f"dataset written to {root}: {len(expected['files'])} files, {total} bytes")
    for note in expected["notes"]:
        print(f"note: {note}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
