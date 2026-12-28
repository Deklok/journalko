#!/usr/bin/env python3
"""The site helper for CI.

The site's address is the one update address in tauri.conf.json, without /latest.json:
site-url prints it. build-config writes the Tauri config overlay of every release build.
site builds the whole static site in one folder, because a Pages deploy replaces everything:
the page and 404.html, latest.json, the installer and its .sig (and from 1.0 the same bytes as
JournalKO-setup.exe for the page's button), SHA256SUMS.txt, _headers and robots.txt by version.
site --from-live rebuilds that folder around the live release, so a page-only deploy carries the
release byte for byte. verify refuses a folder that would stop updates. Every answer from the
live site that is not a 200, or is an HTML page, is a failure.
live-installer keeps the live version's installer, for the install test to update from.
page writes only the page and its pictures, for the web version's own site. login prints how that site signs
people in (LOGIN in crates/web/wrangler.toml); pick keeps, in another page of it, the words of that way only, as
the page itself does.

The feed's "notes" (English) and "notes_es" come from release-notes.json next to this file,
one entry per version: {"<version>": {"en": "...", "es": "..."}}. A version without a
complete entry gets no feed.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import sys
import urllib.error
import urllib.request
from datetime import datetime, timezone

PLATFORM = "windows-x86_64"
URL_RE = re.compile(r"^https://[a-z0-9-]+\.pages\.dev/?$")
VERSION_RE = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")

HERE = os.path.dirname(os.path.abspath(__file__))
NOTES_PATH = os.path.join(HERE, "release-notes.json")
PAGE_DIR = os.path.join(HERE, "..", "site")
STABLE_NAME = "JournalKO-setup.exe"
SUMS_NAME = "SHA256SUMS.txt"
# Pages refuses a file over 25 MiB, and the deploy would fail with the release half out.
MAX_INSTALLER_BYTES = 25 * 1024 * 1024
SHOT_LANGS = ("en", "es")
# The app's screens, then the web version's two, on a phone.
SHOT_NAMES = ("home", "live", "history", "characters", "training", "rivals", "web-home", "web-history")
# The link-preview card, beside en/ and es/ in the shots folder; served at /og.png.
CARD_NAME = "og.png"
SITE_FILES = ("index.html", "404.html", "latest.json", SUMS_NAME, "_headers", "robots.txt")
LOGINS = ("access", "riot")
PAGE_BLOCK_RE = re.compile(r"<!--if:(\w+)-->\n?(.*?)<!--end:\1-->\n?", re.S)
# A release line shows in one strip of the app's window.
NOTES_MAX = 140
# A release line describes the app, never vouches for it: no word claiming endorsement or safety.
BANNED = ("official", "approved", "allowed by riot", "safe", "riot api", "oficial", "aprobad", "permitid", "segur")
# Riot's own sentence from its notice, in English and in the Spanish translation. It says "officially"
# itself, so a text is checked for banned words with it taken out.
RIOT_WORDING = (
    "doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties",
    "no refleja las opiniones de Riot Games ni de nadie involucrado oficialmente en producir o gestionar",
)

# The page loads nothing from elsewhere; the header makes a browser hold it to that.
CSP = ("default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; "
       "base-uri 'none'; form-action 'none'")


class FeedError(Exception):
    pass


def _parse(version):
    m = VERSION_RE.match(version)
    if not m:
        raise FeedError("not an x.y.z version: " + repr(version))
    return tuple(int(g) for g in m.groups())


def is_newer(a, b):
    return _parse(a) > _parse(b)


def is_release(version):
    """1.0 and later: the page offers the download and search engines may index it."""
    return _parse(version)[0] >= 1


# Every version is open to search engines and to the link-preview fetchers (Discord's follows robots.txt).
HEADERS = "/*\n  Content-Security-Policy: " + CSP + "\n/latest.json\n  Cache-Control: no-store\n"
ROBOTS = "User-agent: *\nAllow: /\n"


def read_login(start=HERE):
    """LOGIN in the web version's crates/web/wrangler.toml, found from start up: access (an invite) or riot
    (Riot sign-in). The pages say how to sign in by it."""
    here = start
    while True:
        conf = os.path.join(here, "crates", "web", "wrangler.toml")
        if os.path.isfile(conf):
            with open(conf, encoding="utf-8") as f:
                m = re.search(r'^LOGIN = "(\w+)"$', f.read(), re.M)
            if not m or m.group(1) not in LOGINS:
                raise FeedError(conf + " has no LOGIN of " + " or ".join(LOGINS))
            return m.group(1)
        up = os.path.dirname(here)
        if up == here:
            raise FeedError("no crates/web/wrangler.toml above " + start)
        here = up


def fill_blocks(template, keep):
    """Each block kept or taken out as keep says; refused with a block keep does not name, or one left open."""
    def block(m):
        if m.group(1) not in keep:
            raise FeedError("the page has an unknown block " + m.group(1))
        return m.group(2) if keep[m.group(1)] else ""
    page = PAGE_BLOCK_RE.sub(block, template)
    if "<!--if:" in page or "<!--end:" in page or "{{" in page:
        raise FeedError("the page has an unclosed block or an unknown field")
    return page


def login_blocks(login):
    if login not in LOGINS:
        raise FeedError("LOGIN " + str(login) + " is not " + " or ".join(LOGINS))
    return {name: name == login for name in LOGINS}


def fill_page(template, released, with_shots, login=None):
    """The page before 1.0 (the testing line) or, released, from 1.0 on (the download button), with the
    words of how the web version signs people in. It names journalko.com as its own address, and its links are
    whole: it is served there and at the update site."""
    keep = {"testing": not released, "release": released, "shots": with_shots}
    keep.update(login_blocks(login or read_login()))
    return fill_blocks(template, keep)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def sums_text(files):
    """SHA256SUMS.txt for {name: bytes}, in sha256sum's format."""
    return "".join("%s  %s\n" % (sha256(files[n]), n) for n in sorted(files))


def parse_sums(text):
    sums = {}
    for line in text.splitlines():
        parts = line.split("  ", 1)
        if len(parts) != 2 or not re.fullmatch(r"[0-9a-f]{64}", parts[0]):
            raise FeedError("SHA256SUMS.txt has a line that is not <sha256>  <name>")
        sums[parts[1]] = parts[0]
    return sums


def site_url(conf):
    """The site's address: the config's one update address without /latest.json."""
    endpoints = conf.get("plugins", {}).get("updater", {}).get("endpoints", [])
    if len(endpoints) != 1 or not isinstance(endpoints[0], str) or not endpoints[0].endswith("/latest.json"):
        raise FeedError("the config must hold exactly one update address ending in /latest.json")
    base = endpoints[0][:-len("/latest.json")]
    if not URL_RE.match(base):
        raise FeedError("the update address must be on an https pages.dev site")
    return base.rstrip("/")


def build_config(conf):
    """The overlay of every release build: the signature is made in its own step, so the build makes none."""
    site_url(conf)
    return {"bundle": {"createUpdaterArtifacts": False}}


def banned_words(text):
    """The banned words in text, Riot's own notice wording left out."""
    for riot in RIOT_WORDING:
        text = text.replace(riot, " ")
    text = text.lower()
    return [w for w in BANNED if w in text]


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
        problems += ["%s %s says %r" % (version, lang, w) for w in banned_words(line)]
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


def _read_bytes(path):
    with open(path, "rb") as f:
        return f.read()


def read_page(released, shots_dir, page_dir=PAGE_DIR):
    """The page, filled in; refused when a picture it shows is missing."""
    if shots_dir:
        missing = [os.path.join(l, n + ".png") for l in SHOT_LANGS for n in SHOT_NAMES
                   if not os.path.isfile(os.path.join(shots_dir, l, n + ".png"))]
        missing += [] if os.path.isfile(os.path.join(shots_dir, CARD_NAME)) else [CARD_NAME]
        if missing:
            raise FeedError("the screenshots folder has no " + ", ".join(missing))
    with open(os.path.join(page_dir, "index.html"), encoding="utf-8") as f:
        return fill_page(f.read(), released, bool(shots_dir))


def write_page(out_dir, page, shots_dir):
    _write(os.path.join(out_dir, "index.html"), page)
    if shots_dir:
        shutil.copyfile(os.path.join(shots_dir, CARD_NAME), os.path.join(out_dir, CARD_NAME))
        for lang in SHOT_LANGS:
            os.makedirs(os.path.join(out_dir, "shots", lang))
            for name in SHOT_NAMES:
                shutil.copyfile(os.path.join(shots_dir, lang, name + ".png"),
                                os.path.join(out_dir, "shots", lang, name + ".png"))


def write_site(out_dir, version, latest, exe, installer, signature, shots_dir=None, page_dir=PAGE_DIR):
    """Writes the whole site; latest is latest.json's exact bytes, installer the installer's."""
    if os.path.exists(out_dir):
        raise FeedError("the output folder already exists")
    page = read_page(is_release(version), shots_dir, page_dir)
    os.makedirs(out_dir)
    installers = {exe: installer}
    if is_release(version):
        installers[STABLE_NAME] = installer
    for name, data in installers.items():
        with open(os.path.join(out_dir, name), "wb") as f:
            f.write(data)
    _write(os.path.join(out_dir, exe + ".sig"), signature + "\n")
    with open(os.path.join(out_dir, "latest.json"), "wb") as f:
        f.write(latest)
    _write(os.path.join(out_dir, SUMS_NAME), sums_text(installers))
    write_page(out_dir, page, shots_dir)
    shutil.copyfile(os.path.join(page_dir, "404.html"), os.path.join(out_dir, "404.html"))
    _write(os.path.join(out_dir, "_headers"), HEADERS)
    _write(os.path.join(out_dir, "robots.txt"), ROBOTS)
    return version


def build_site(conf, from_dir, out_dir, now, live, notes_path=None, shots_dir=None, page_dir=PAGE_DIR):
    version = conf["version"]
    base = site_url(conf)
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
    if live is not None:
        live_version = _feed_version(live.encode("utf-8") if isinstance(live, str) else live)
        if is_newer(live_version, version):
            raise FeedError("the live feed holds " + live_version)
    pub_date = now.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    feed = feed_json(version, exe, signature, base, pub_date, notes)
    latest = (json.dumps(feed, indent=2) + "\n").encode("utf-8")
    return write_site(out_dir, version, latest, exe, _read_bytes(os.path.join(from_dir, exe)), signature,
                      shots_dir, page_dir)


def _feed_version(latest):
    """The version a latest.json names; refused when it is not a feed (an HTML page, say)."""
    try:
        feed = json.loads(latest.decode("utf-8"))
        version = feed["version"]
        _parse(version)
    except (ValueError, KeyError, TypeError, AttributeError, FeedError):
        raise FeedError("latest.json is not a feed")
    return version


# pages.dev answers 403 to urllib's default User-Agent.
USER_AGENT = "journalko-site-check/1"


def fetch(url):
    """(status, content type, body) of a GET; a non-2xx answer is returned, not raised."""
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": USER_AGENT}), timeout=60) as r:
            return r.status, r.headers.get("Content-Type", ""), r.read()
    except urllib.error.HTTPError as e:
        return e.code, e.headers.get("Content-Type", "") if e.headers else "", b""
    except (urllib.error.URLError, OSError) as e:
        raise FeedError("the site could not be reached: %s" % e)


def _get(get, url, what):
    status, ctype, body = get(url)
    if status != 200:
        raise FeedError("%s answered with status %s" % (what, status))
    if "html" in (ctype or "").lower() or body.lstrip()[:1] == b"<":
        raise FeedError("%s answered with a page, not the file" % what)
    return body


def read_live(base, get=fetch):
    """The live release: latest.json's bytes, the installer it names and its signature, checked
    against the live SHA256SUMS.txt. Returns (version, latest, installer name, installer, signature)."""
    latest = _get(get, base + "/latest.json", "latest.json")
    version = _feed_version(latest)
    entry = json.loads(latest.decode("utf-8")).get("platforms", {}).get(PLATFORM, {})
    exe = "JournalKO_%s_x64-setup.exe" % version
    if entry.get("url") != base + "/" + exe or not isinstance(entry.get("signature"), str):
        raise FeedError("latest.json does not name this site's installer of " + version)
    installer = _get(get, base + "/" + exe, "the installer")
    signature = _get(get, base + "/" + exe + ".sig", "the signature").decode("utf-8").strip()
    if signature != entry["signature"]:
        raise FeedError("the live signature is not the one latest.json names")
    sums = parse_sums(_get(get, base + "/" + SUMS_NAME, SUMS_NAME).decode("utf-8"))
    if sums.get(exe) != sha256(installer):
        raise FeedError("the live checksums do not match the live installer")
    return version, latest, exe, installer, signature


def build_from_live(base, out_dir, get=fetch, shots_dir=None, page_dir=PAGE_DIR):
    version, latest, exe, installer, signature = read_live(base, get)
    return write_site(out_dir, version, latest, exe, installer, signature, shots_dir, page_dir)


def live_installer(conf, out_dir, get=fetch):
    """Writes the live version's installer under its own name in out_dir; returns that version."""
    version, _, exe, installer, _ = read_live(site_url(conf), get)
    # The installer refuses to put an older version over a newer one, on a message box nobody would close.
    if is_newer(version, conf["version"]):
        raise FeedError("the live version %s is newer than %s" % (version, conf["version"]))
    os.makedirs(out_dir, exist_ok=True)
    with open(os.path.join(out_dir, exe), "wb") as f:
        f.write(installer)
    return version


def verify(out_dir):
    """Refuses a folder that would stop updates or show the wrong page; returns its version."""
    missing = [n for n in SITE_FILES if not os.path.isfile(os.path.join(out_dir, n))]
    if missing:
        raise FeedError("the site has no " + ", ".join(missing))
    if os.path.exists(os.path.join(out_dir, "_redirects")):
        raise FeedError("the site has a _redirects file")
    version = _feed_version(_read_bytes(os.path.join(out_dir, "latest.json")))
    exe = "JournalKO_%s_x64-setup.exe" % version
    names = [exe] + ([STABLE_NAME] if is_release(version) else [])
    for name in names + [exe + ".sig"]:
        if not os.path.isfile(os.path.join(out_dir, name)):
            raise FeedError("the site has no " + name)
    with open(os.path.join(out_dir, SUMS_NAME), encoding="utf-8") as f:
        sums = parse_sums(f.read())
    for name in names:
        path = os.path.join(out_dir, name)
        if os.path.getsize(path) > MAX_INSTALLER_BYTES:
            raise FeedError("%s is over 25 MiB" % name)
        if sums.get(name) != sha256(_read_bytes(path)):
            raise FeedError("SHA256SUMS.txt does not match " + name)
    with open(os.path.join(out_dir, "index.html"), encoding="utf-8") as f:
        offers = "/" + STABLE_NAME in f.read()
    if offers != is_release(version):
        raise FeedError("the page is not in the state of " + version)
    with open(os.path.join(out_dir, "_headers"), encoding="utf-8") as f:
        if f.read() != HEADERS:
            raise FeedError("_headers is not the site's")
    return version


def live_unchanged(base, out_dir, get=fetch):
    """Refuses when the live latest.json is not the one in out_dir, byte for byte."""
    live = _get(get, base + "/latest.json", "latest.json")
    if live != _read_bytes(os.path.join(out_dir, "latest.json")):
        raise FeedError("the live latest.json changed: a release went out meanwhile")


def check_live(base, version, get=fetch):
    """After a deploy: the live site answers with version, its installer and matching checksums."""
    live_version = read_live(base, get)[0]
    if live_version != version:
        raise FeedError("the site answers with %s, not %s" % (live_version, version))


def preview(conf, version, out_dir, shots_dir=None, page_dir=PAGE_DIR):
    """The site as a deploy of version would be, with a stand-in installer: for looking at the page."""
    exe = "JournalKO_%s_x64-setup.exe" % version
    feed = feed_json(version, exe, "preview", site_url(conf), "2026-01-01T00:00:00Z", ("Preview.", "Vista previa."))
    latest = (json.dumps(feed, indent=2) + "\n").encode("utf-8")
    return write_site(out_dir, version, latest, exe, b"preview installer", "preview", shots_dir, page_dir)


def _load_conf(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build-config")
    b.add_argument("--conf", required=True)
    b.add_argument("--out", required=True)
    u = sub.add_parser("site-url")
    u.add_argument("--conf", required=True)
    s = sub.add_parser("site")
    s.add_argument("--conf")
    src = s.add_mutually_exclusive_group(required=True)
    src.add_argument("--from", dest="from_dir")
    src.add_argument("--from-live", dest="from_live")
    s.add_argument("--out", required=True)
    s.add_argument("--live")
    s.add_argument("--shots")
    v = sub.add_parser("verify")
    v.add_argument("dir")
    lu = sub.add_parser("live-unchanged")
    lu.add_argument("--url", required=True)
    lu.add_argument("--dir", required=True)
    cl = sub.add_parser("check-live")
    cl.add_argument("--conf", required=True)
    cl.add_argument("--version", required=True)
    li = sub.add_parser("live-installer")
    li.add_argument("--conf", required=True)
    li.add_argument("--out", required=True)
    pv = sub.add_parser("preview")
    pv.add_argument("--conf", required=True)
    pv.add_argument("--version", required=True)
    pv.add_argument("--out", required=True)
    pv.add_argument("--shots")
    sub.add_parser("login")
    pk = sub.add_parser("pick")
    pk.add_argument("file")
    pg = sub.add_parser("page")
    pg.add_argument("--out", required=True)
    pg.add_argument("--shots", required=True)
    a = p.parse_args(argv)
    try:
        if a.cmd == "build-config":
            _write(a.out, json.dumps(build_config(_load_conf(a.conf)), indent=2) + "\n")
        elif a.cmd == "site-url":
            print(site_url(_load_conf(a.conf)))
        elif a.cmd == "site" and a.from_live:
            print("version=" + build_from_live(a.from_live.rstrip("/"), a.out, shots_dir=a.shots))
        elif a.cmd == "site":
            if not a.conf:
                raise FeedError("site --from needs --conf")
            live = None
            if a.live and os.path.isfile(a.live):
                live = _read_bytes(a.live)
            version = build_site(_load_conf(a.conf), a.from_dir, a.out, datetime.now(timezone.utc), live,
                                 shots_dir=a.shots)
            print("version=" + version)
        elif a.cmd == "verify":
            print("version=" + verify(a.dir))
        elif a.cmd == "live-unchanged":
            live_unchanged(a.url.rstrip("/"), a.dir)
        elif a.cmd == "check-live":
            check_live(site_url(_load_conf(a.conf)), a.version)
        elif a.cmd == "live-installer":
            print("version=" + live_installer(_load_conf(a.conf), a.out))
        elif a.cmd == "login":
            print(read_login())
        elif a.cmd == "pick":
            # A page of the web version's own: only the words of how it signs people in stay.
            with open(a.file, encoding="utf-8") as f:
                picked = fill_blocks(f.read(), login_blocks(read_login()))
            _write(a.file, picked)
        elif a.cmd == "page":
            # The web version's site has no release of its own, and the download it links is live.
            page = read_page(True, a.shots)
            os.makedirs(a.out, exist_ok=True)
            write_page(a.out, page, a.shots)
        else:
            preview(_load_conf(a.conf), a.version, a.out, a.shots)
    except FeedError as e:
        print("REFUSED: " + str(e), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
