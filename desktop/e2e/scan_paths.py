# SPDX-License-Identifier: Apache-2.0
"""Look for local paths in the installer and in what it installed.

    python scan_paths.py --needle TEXT [--needle TEXT ...] [--setup SETUP.exe] DIR_OR_FILE ...

Text is matched as UTF-8 and UTF-16LE, ignoring ASCII case and which slash is used. For
--setup the NSIS payload is decompressed and scanned too, and every file given that is not
the uninstaller must be inside it. Exit 1 on any hit.
"""
import argparse
import lzma
import pathlib
import sys

MAGIC = b"\xef\xbe\xad\xdeNullsoftInst"


def _fold(data):
    # One slash, one at a time: also covers the doubled backslash of escaped strings.
    data = data.lower().replace(b"/", b"\\")
    return data.replace(b"\\\\", b"\\")


def hits(data, needles):
    folded = _fold(data)
    wide = data.lower().replace(b"/\0", b"\x5c\0").replace(b"\x5c\0\x5c\0", b"\x5c\0")
    found = []
    for needle in needles:
        text = needle.lower().replace("/", "\\")
        count = folded.count(text.encode()) + wide.count(text.encode("utf-16le"))
        if count:
            found.append((needle, count))
    return found


def nsis_payload(setup):
    """The solid LZMA stream of an NSIS installer: 8 bytes of lengths, then the data."""
    start = setup.find(MAGIC)
    if start < 0:
        raise ValueError("not an NSIS installer")
    stream = setup[start + len(MAGIC) + 8 :]
    alone = stream[:5] + b"\xff" * 8 + stream[5:]
    return lzma.LZMADecompressor(format=lzma.FORMAT_ALONE).decompress(alone)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--needle", action="append", required=True)
    parser.add_argument("--setup")
    parser.add_argument("paths", nargs="+")
    args = parser.parse_args()

    files = []
    for path in map(pathlib.Path, args.paths):
        files += sorted(p for p in path.rglob("*") if p.is_file()) if path.is_dir() else [path]
    contents = {str(p): p.read_bytes() for p in files}
    bad = 0
    if args.setup:
        setup = pathlib.Path(args.setup).read_bytes()
        payload = nsis_payload(setup)
        missing = [n for n, c in contents.items() if not n.endswith("uninstall.exe") and c not in payload]
        print(f"payload: {len(payload)} bytes; installed files not found in it: {len(missing)}")
        for name in missing:
            print(f"  missing {name}")
        bad += len(missing)
        contents["setup.exe"] = setup
        contents["setup.exe payload"] = payload
    for name, data in contents.items():
        for needle, count in hits(data, args.needle):
            print(f"HIT {count} x [{needle}] in {name}")
            bad += 1
    print(f"scanned {len(contents)} items for {len(args.needle)} needles; problems: {bad}")
    return 1 if bad or not files else 0


if __name__ == "__main__":
    sys.exit(main())
