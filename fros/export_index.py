#!/usr/bin/env python3
"""Read a rekordbox USB's classic DeviceSQL index. Emit headerless UTF-8 TSV."""

from collections import defaultdict
from pathlib import Path
from struct import error, unpack_from
import sys


def word(data, pos):
    return unpack_from("<H", data, pos)[0]


def uint(data, pos):
    return unpack_from("<I", data, pos)[0]


def string(row, pos):
    kind = row[pos]
    if kind & 1:
        length, header, encoding = kind >> 1, 1, "utf-8"
        if length == 0:
            return ""
    elif kind in (0x40, 0x90):
        length, header = word(row, pos + 1), 4
        encoding = "utf-16-le" if kind == 0x90 else "utf-8"
    else:
        raise ValueError("unknown DeviceSQL string")
    if length < header or pos + length > len(row):
        raise ValueError("invalid DeviceSQL string length")
    return row[pos + header:pos + length].decode(encoding, "replace").rstrip("\0")


def rows(data):
    # Same page chain and live-row bitmap as crates/export/src/check/pdb.rs.
    size, tables = unpack_from("<II", data, 4)
    if not 512 <= size <= 65536 or len(data) % size or 28 + 16 * tables > size:
        raise ValueError("invalid DeviceSQL header")
    for table in range(tables):
        kind, _, page, last = unpack_from("<IIII", data, 28 + 16 * table)
        if kind not in (0, 2, 5, 7, 8):
            continue
        visited = set()
        while page:
            if page in visited or page >= len(data) // size:
                raise ValueError("invalid page chain")
            visited.add(page)
            buf = data[page * size:(page + 1) * size]
            if (uint(buf, 4), uint(buf, 8)) != (page, kind):
                raise ValueError("page index or type mismatch")
            if not buf[27] & 0x40:
                count = word(buf, 24) & 0x1FFF
                end = size - 2 * count - 4 * ((count + 15) // 16)
                if end < 40:
                    raise ValueError("invalid row count")
                offsets = []
                for i in range(count):
                    base = size - 36 * (i // 16)
                    if word(buf, base - 4) & (1 << (i % 16)):
                        offsets.append(40 + word(buf, base - 6 - 2 * (i % 16)))
                offsets.sort()
                for start, stop in zip(offsets, offsets[1:] + [end]):
                    if start >= stop or stop > end:
                        raise ValueError("invalid row bounds")
                    yield kind, buf[start:stop]
            if page == last:
                break
            page = uint(buf, 12)
            if not page:
                raise ValueError("truncated page chain")


def index(data):
    tracks, artists, keys, lists = {}, {}, {}, {}
    memberships = defaultdict(dict)
    for kind, row in rows(data):
        if kind == 0:
            path = string(row, word(row, 134)).replace("\\", "/").lstrip("/")
            if (":" in path
                    or any(part in ("", ".", "..") for part in path.split("/"))
                    or any(ord(ch) < 32 for ch in path)):
                continue
            title = string(row, word(row, 128))
            tracks[uint(row, 72)] = (path, title, uint(row, 68), uint(row, 56), uint(row, 32))
        elif kind == 2:
            artists[uint(row, 4)] = string(row, word(row, 10) if word(row, 0) & 4 else row[9])
        elif kind == 5:
            keys[uint(row, 0)] = string(row, 8)
        elif kind == 7 and not uint(row, 16):
            lists[uint(row, 12)] = string(row, 20).replace("|", "/")
        elif kind == 8:
            memberships[uint(row, 4)][uint(row, 8)] = uint(row, 0)
    # Preserve the primary set's running order in a flat, unique track list.
    counts = {pid: 0 for pid in lists}
    for membership in memberships.values():
        for pid in membership:
            if pid in counts:
                counts[pid] += 1
    primary = max(counts, key=counts.get, default=None)
    for tid in sorted(tracks, key=lambda t: memberships[t].get(primary, float("inf"))):
        path, title, artist, tempo, key = tracks[tid]
        names = "|".join(lists[p] for p in memberships[tid] if p in lists)
        yield path, title, artists.get(artist, ""), f"{tempo / 100:.2f}", keys.get(key, ""), names


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: export_index.py DRIVE_ROOT")
    source = Path(sys.argv[1]) / "PIONEER" / "rekordbox" / "export.pdb"
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    clean = str.maketrans("\t\r\n\0", "    ")
    try:
        for fields in index(source.read_bytes()):
            print("\t".join(value.translate(clean) for value in fields))
    except (ValueError, OSError, IndexError, error) as exc:
        sys.exit(f"export.pdb: {exc}")
