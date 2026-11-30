#!/usr/bin/env python3
"""Tester feed helper for CI.

build-config writes a Tauri config overlay that puts the tester feed ahead of the public
update address. site builds the static site that serves the tester feed. Both read the
tester feed address from the TESTER_FEED_URL environment variable and never print it.
Only 0.x versions get a tester feed.

The feed's "notes" (English) and "notes_es" come from release-notes.json next to this file,
one entry per version: {"<version>": {"en": "...", "es": "..."}}. A version without a
complete entry gets no feed.
"""
import argparse
import json
import os
import re
import shutil
import sys
from datetime import datetime, timezone

ENV_NAME = "TESTER_FEED_URL"
PLATFORM = "windows-x86_64"
URL_RE = re.compile(r"^https://[a-z0-9-]+\.pages\.dev/?$")
VERSION_RE = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")

NOTES_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "release-notes.json")
# A release line shows in one strip of the app's window.
NOTES_MAX = 140
# A release line describes the app, never vouches for it: no word claiming endorsement or safety.
BANNED = ("official", "approved", "allowed by riot", "safe", "riot api", "oficial", "aprobad", "permitid", "segur")

HEADERS = "/*\n  X-Robots-Tag: noindex, nofollow\n/latest.json\n  Cache-Control: no-store\n"
ROBOTS = "User-agent: *\nDisallow: /\n"


class FeedError(Exception):
    pass


def _parse(version):
    m = VERSION_RE.match(version)
    if not m:
        raise FeedError("not an x.y.z version: " + repr(version))
    return tuple(int(g) for g in m.groups())


def is_newer(a, b):
    return _parse(a) > _parse(b)


def check_tester_url(version, url):
    if _parse(version)[0] != 0:
        raise FeedError("a 1.x build has no tester feed")
    if not URL_RE.match(url):
        raise FeedError("the tester feed address must be an https pages.dev address")
    return url.rstrip("/")


def build_config(conf, tester_url):
    base = check_tester_url(conf["version"], tester_url)
    endpoints = conf.get("plugins", {}).get("updater", {}).get("endpoints", [])
    if (len(endpoints) != 1 or not isinstance(endpoints[0], str)
            or not endpoints[0].startswith("https://")):
        raise FeedError("the config must hold exactly one https update address")
    return {
        "bundle": {"createUpdaterArtifacts": False},
        "plugins": {"updater": {"endpoints": [base + "/latest.json", *endpoints]}},
    }


def note_problems(version, entry):
    """Why the release-notes entry for version cannot ship; empty when it can."""
    if not isinstance(entry, dict):
        return ["%s has no entry" % version]
    problems = []
    for lang in ("en", "es"):
        line = entry.get(lang)
        if not isinstance(line, str) or not line.strip():
            problems.append("%s has no %s line" % (version, lang))
            continue
        if len(line) > NOTES_MAX:
            problems.append("%s %s is over %d characters" % (version, lang, NOTES_MAX))
        problems += ["%s %s says %r" % (version, lang, w) for w in BANNED if w in line.lower()]
    return problems


def load_notes(path):
    try:
        with open(path, encoding="utf-8") as f:
            entries = json.load(f)
    except (OSError, ValueError) as e:
        raise FeedError("the release notes cannot be read: %s" % e)
    if not isinstance(entries, dict):
        raise FeedError("the release notes are not an object of versions")
    return entries


def notes_for(version, path):
    """The (English, Spanish) release lines of version; refused when its entry cannot ship."""
    entry = load_notes(path).get(version)
    problems = note_problems(version, entry)
    if problems:
        raise FeedError("release notes: " + "; ".join(problems))
    return entry["en"], entry["es"]


def feed_json(version, installer_name, signature, base_url, pub_date, notes):
    notes_en, notes_es = notes
    return {
        "version": version,
        "notes": notes_en,
        "notes_es": notes_es,
        "pub_date": pub_date,
        "platforms": {PLATFORM: {
            "signature": signature,
            "url": base_url + "/" + installer_name,
        }},
    }


def _write(path, text):
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


def build_site(conf, tester_url, from_dir, out_dir, now, live, notes_path=None):
    version = conf["version"]
    base = check_tester_url(version, tester_url)
    notes = notes_for(version, notes_path or NOTES_PATH)
    exes = sorted(n for n in os.listdir(from_dir) if n.endswith("-setup.exe"))
    if len(exes) != 1:
        raise FeedError("expected exactly one installer, found %d" % len(exes))
    exe = exes[0]
    if exe != "JournalKO_%s_x64-setup.exe" % version:
        raise FeedError("the installer %s is not version %s" % (exe, version))
    sig_path = os.path.join(from_dir, exe + ".sig")
    if not os.path.isfile(sig_path):
        raise FeedError("the installer has no signature file")
    with open(sig_path, encoding="utf-8") as f:
        signature = f.read().strip()
    if not signature:
        raise FeedError("the signature is empty")
    if os.path.exists(out_dir):
        raise FeedError("the output folder already exists")
    if live:
        try:
            live_version = json.loads(live).get("version")
            newer = isinstance(live_version, str) and is_newer(live_version, version)
        except (ValueError, AttributeError, FeedError):
            newer = False
            live_version = None
        if newer:
            raise FeedError("the live feed holds " + live_version)
    pub_date = now.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    os.makedirs(out_dir)
    shutil.copyfile(os.path.join(from_dir, exe), os.path.join(out_dir, exe))
    _write(os.path.join(out_dir, exe + ".sig"), signature + "\n")
    feed = feed_json(version, exe, signature, base, pub_date, notes)
    _write(os.path.join(out_dir, "latest.json"), json.dumps(feed, indent=2) + "\n")
    _write(os.path.join(out_dir, "_headers"), HEADERS)
    _write(os.path.join(out_dir, "_redirects"), "/download /%s 302\n" % exe)
    _write(os.path.join(out_dir, "robots.txt"), ROBOTS)
    return version


def _load_conf(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build-config")
    b.add_argument("--conf", required=True)
    b.add_argument("--out", required=True)
    s = sub.add_parser("site")
    s.add_argument("--conf", required=True)
    s.add_argument("--from", dest="from_dir", required=True)
    s.add_argument("--out", required=True)
    s.add_argument("--live")
    a = p.parse_args(argv)
    try:
        url = os.environ.get(ENV_NAME, "")
        if not url:
            raise FeedError(ENV_NAME + " is not set")
        conf = _load_conf(a.conf)
        if a.cmd == "build-config":
            _write(a.out, json.dumps(build_config(conf, url), indent=2) + "\n")
        else:
            live = None
            if a.live and os.path.isfile(a.live):
                with open(a.live, encoding="utf-8", errors="replace") as f:
                    live = f.read()
            version = build_site(conf, url, a.from_dir, a.out, datetime.now(timezone.utc), live)
            print("version=" + version)
    except FeedError as e:
        print("REFUSED: " + str(e), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
