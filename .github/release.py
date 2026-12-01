#!/usr/bin/env python3
"""The release helper for CI.

check refuses a run that must not release: one not on main, a commit that is not the release
commit "JournalKO <version>" of the config's version, and a 1.x while the repository is private
(a 1.x binary is public, so its source must be too; the value comes from the event, "true" or
"false", and anything but the literal "false" is refused).

publish keeps the GitHub Release "JournalKO <version>" of a 1.x as an archive: the installer, its
.sig and SHA256SUMS.txt, with the release lines in English and Spanish and the checksums as its
text. Installed copies update from the site, never from here, so publish runs after the site
deploy, and running it again edits the same Release and replaces its files. On a 0.x it does
nothing. It waits for the version tag, which is pushed right after the release commit.
"""
import argparse
import importlib.util
import json
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
# Loaded by path: "site" is also the name of a module Python itself imports at start.
_spec = importlib.util.spec_from_file_location("site_script", os.path.join(HERE, "site.py"))
site = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(site)

FeedError = site.FeedError
TAG_WAIT_S = 600
TAG_POLL_S = 15


def check(ref, version, subject, private):
    if ref != "refs/heads/main":
        raise FeedError("releases run from main only, not %s" % ref)
    if subject != "JournalKO " + version:
        raise FeedError("the commit %r is not the release commit 'JournalKO %s'" % (subject, version))
    if site.is_release(version) and private != "false":
        raise FeedError("a 1.x is released only from a public repository (private is %r)" % private)
    return version


def notes_text(notes, sums):
    en, es = notes
    return "%s\n\n%s\n\nSHA-256:\n\n```\n%s```\n" % (en, es, sums)


def _run(args):
    done = subprocess.run(args, capture_output=True, text=True)
    return done.returncode, done.stdout, done.stderr


def wait_for_tag(repo, tag, sha, run, sleep, clock, wait_s=TAG_WAIT_S):
    """Returns once the tag names this commit. A tag that names another commit, or an answer other than 404, is
    refused at once: tags do not move, and a refused token stays refused."""
    deadline = clock() + wait_s
    while True:
        code, out, err = run(["gh", "api", "repos/%s/git/ref/tags/%s" % (repo, tag), "--jq", ".object.sha"])
        if code == 0:
            if out.strip() != sha:
                raise FeedError("the tag %s names %s, not this commit %s" % (tag, out.strip(), sha))
            return
        if "HTTP 404" not in err:
            raise FeedError("the tag %s could not be looked up: %s" % (tag, err.strip()))
        if clock() >= deadline:
            raise FeedError("the tag %s did not appear within %d s" % (tag, wait_s))
        sleep(TAG_POLL_S)


def publish(conf, from_dir, repo, sha, out_dir, run=_run, sleep=time.sleep, clock=time.monotonic,
            notes_path=None):
    """The GitHub archive of the config's version; returns what it did."""
    version = conf["version"]
    if not site.is_release(version):
        return "skipped: 0.x"
    exe = "JournalKO_%s_x64-setup.exe" % version
    installer = os.path.join(from_dir, exe)
    signature = installer + ".sig"
    for path in (installer, signature):
        if not os.path.isfile(path):
            raise FeedError("the build has no " + os.path.basename(path))
    notes = site.notes_for(version, notes_path or site.NOTES_PATH)
    with open(installer, "rb") as f:
        sums = site.sums_text({exe: f.read()})
    if os.path.exists(out_dir):
        raise FeedError("the output folder already exists")
    os.makedirs(out_dir)
    sums_path = os.path.join(out_dir, site.SUMS_NAME)
    notes_file = os.path.join(out_dir, "notes.md")
    site._write(sums_path, sums)
    site._write(notes_file, notes_text(notes, sums))

    tag = "v" + version
    wait_for_tag(repo, tag, sha, run, sleep, clock)
    title = "JournalKO " + version
    code, _, err = run(["gh", "release", "view", tag, "--repo", repo, "--json", "tagName"])
    if code == 0:
        made = ["gh", "release", "edit", tag, "--repo", repo, "--title", title, "--notes-file", notes_file]
    elif "release not found" in err:
        made = ["gh", "release", "create", tag, "--repo", repo, "--verify-tag", "--title", title,
                "--notes-file", notes_file]
    else:
        raise FeedError("gh release view failed: " + err.strip())
    for args in (made, ["gh", "release", "upload", tag, "--repo", repo, "--clobber", installer, signature,
                        sums_path]):
        code, _, err = run(args)
        if code != 0:
            raise FeedError("%s failed: %s" % (" ".join(args[:3]), err.strip()))
    return ("created " if made[2] == "create" else "edited ") + tag


def _load_conf(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("check")
    c.add_argument("--conf", required=True)
    c.add_argument("--ref", required=True)
    c.add_argument("--subject", required=True)
    c.add_argument("--private", required=True)
    pb = sub.add_parser("publish")
    pb.add_argument("--conf", required=True)
    pb.add_argument("--from", dest="from_dir", required=True)
    pb.add_argument("--repo", required=True)
    pb.add_argument("--sha", required=True)
    pb.add_argument("--out", required=True)
    a = p.parse_args(argv)
    try:
        conf = _load_conf(a.conf)
        if a.cmd == "check":
            print("version=" + check(a.ref, conf["version"], a.subject, a.private))
        else:
            print(publish(conf, a.from_dir, a.repo, a.sha, a.out))
    except FeedError as e:
        print("REFUSED: " + str(e), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
