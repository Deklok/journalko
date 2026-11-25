#!/usr/bin/env python3
"""Checks that the character art is in place before a release build.

Every champion in crates/core/roster.json needs ui/public/faces/<slug>.png, and every
fuse in ui/src/lib/fuse.ts needs ui/public/fuses/<slug>.png; each must be a PNG file.
Paths are read from the current folder. Exits 1 and names each file that is missing or
not a PNG, or when either source lists no slug.
"""
import json
import os
import re
import sys

PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
ROSTER = "crates/core/roster.json"
FUSES = "ui/src/lib/fuse.ts"
FUSE_SLUG_RE = re.compile(r"\bslug: '([^']+)'")


def _path(root, rel):
    return os.path.join(root, *rel.split("/"))


def face_slugs(root):
    with open(_path(root, ROSTER), encoding="utf-8") as f:
        champions = json.load(f).get("champions", {})
    return sorted({c["slug"] for c in champions.values()})


def fuse_slugs(root):
    with open(_path(root, FUSES), encoding="utf-8") as f:
        return sorted(set(FUSE_SLUG_RE.findall(f.read())))


def expected(root):
    return sorted(["ui/public/faces/%s.png" % s for s in face_slugs(root)]
                  + ["ui/public/fuses/%s.png" % s for s in fuse_slugs(root)])


def _is_png(path):
    try:
        with open(path, "rb") as f:
            return f.read(len(PNG_SIGNATURE)) == PNG_SIGNATURE
    except OSError:
        return False


def missing(root):
    return [p for p in expected(root) if not _is_png(_path(root, p))]


def main(root="."):
    try:
        faces, fuses = face_slugs(root), fuse_slugs(root)
    except (OSError, ValueError, KeyError, AttributeError) as e:
        print("cannot read the art list: %s" % e, file=sys.stderr)
        return 1
    if not faces or not fuses:
        print("no slug found in %s" % (ROSTER if not faces else FUSES), file=sys.stderr)
        return 1
    absent = missing(root)
    if absent:
        print("art missing or not a PNG:", file=sys.stderr)
        for path in absent:
            print("  " + path, file=sys.stderr)
        return 1
    print("art in place: %d faces, %d fuses" % (len(faces), len(fuses)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
