#!/usr/bin/env python3
"""Delete GitHub Actions cache entries that no run can use any more (#237).

    scripts/cache_hygiene.py [--dry-run] [--repo OWNER/NAME] [--min-idle-hours H]

The repository's Actions caches share 10 GB, and GitHub evicts the least
recently used entries when they pass it. psanim's sat at about 10.5 GB on
2026-12-10, half of it entries nothing would restore again
(docs/benchmarks.md, "Actions cache"). This deletes, and lists, three kinds:

  * an entry saved by a pull request's run (refs/pull/N/merge) once that
    pull request is closed or merged: only runs on the same ref restore it;
  * an entry saved on a branch that no longer exists (main and release-*
    always exist);
  * on a branch that exists, an entry superseded in its family by a newer
    one: Swatinem/rust-cache's entries per job (the key without its last
    hash), the gallery's films (every `gallery-` key: the plan restores the
    newest), the Playwright browsers (every `playwright-` key). The newest
    entry of each family is always kept.

Nothing is deleted that a run restored in the last --min-idle-hours (12 by
default), so a run that restored an entry a moment ago, a Pages shard that
restores the plan's exact key, or a superseded rust-cache key that main's
Pages build still restores, keeps it. A superseded gallery entry is kept for
three days (GALLERY_IDLE_HOURS): the plan restores by the engine id first,
so a release tag whose engine is an older main's reuses that main's films
for as long as its entry is there. Needs `gh` with a token that may
write to Actions (the workflow `cache-hygiene.yml` gives it `actions: write`).
"""
import argparse
import json
import subprocess
import sys
from datetime import datetime, timedelta, timezone


def gh_json(args):
    out = subprocess.run(["gh", *args], check=True, capture_output=True, text=True).stdout
    return json.loads(out) if out.strip() else None


def caches(repo):
    entries, page = [], 1
    while True:
        got = gh_json(["api", f"repos/{repo}/actions/caches?per_page=100&page={page}"])
        entries += got["actions_caches"]
        if len(got["actions_caches"]) < 100:
            return entries
        page += 1


def family(key):
    """Entries of one family replace each other; the newest is the live one."""
    if key.startswith("gallery-"):
        return "gallery"
    if key.startswith("playwright-"):
        return "playwright"
    if key.startswith("v0-rust-"):
        return key.rsplit("-", 1)[0]
    return key


GALLERY_IDLE_HOURS = 72


def when(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00"))


def select(entries, open_prs, branches, now, idle):
    """The entries to delete, each with the reason, by the rules above."""
    newest = {}
    for e in entries:
        k = (e["ref"], family(e["key"]))
        if k not in newest or when(e["created_at"]) > when(newest[k]["created_at"]):
            newest[k] = e
    doomed = []
    for e in entries:
        ref, fam, unused = e["ref"], family(e["key"]), now - when(e["last_accessed_at"])
        if unused < idle:
            continue
        if ref.startswith("refs/pull/"):
            num = int(ref.split("/")[2])
            if num not in open_prs:
                doomed.append((e, f"pull request #{num} is closed"))
            continue
        if ref.startswith("refs/heads/") and ref[len("refs/heads/"):] not in branches:
            doomed.append((e, f"branch {ref[len('refs/heads/'):]} is gone"))
            continue
        if fam == "gallery" and unused < timedelta(hours=GALLERY_IDLE_HOURS):
            continue
        if newest[(ref, fam)]["id"] != e["id"]:
            doomed.append((e, "superseded by " + newest[(ref, fam)]["key"]))
    return doomed


def self_test():
    now = datetime(2026, 12, 10, 12, tzinfo=timezone.utc)

    def entry(i, ref, key, created_h, used_h):
        return {"id": i, "ref": ref, "key": key, "size_in_bytes": 1,
                "created_at": (now - timedelta(hours=created_h)).isoformat(),
                "last_accessed_at": (now - timedelta(hours=used_h)).isoformat()}

    main_ = "refs/heads/main"
    entries = [
        entry(1, main_, "v0-rust-test-Linux-x64-55590f80-aaaa", 100, 50),   # superseded, idle
        entry(2, main_, "v0-rust-test-Linux-x64-55590f80-bbbb", 10, 1),     # newest
        entry(3, main_, "v0-rust-build-Linux-x64-55590f80-aaaa", 200, 1),   # superseded, in use
        entry(4, main_, "v0-rust-build-Linux-x64-55590f80-cccc", 20, 20),   # newest, idle
        entry(5, main_, "gallery-e1-s1-1-1", 48, 30),                       # superseded, < 3 days
        entry(6, main_, "gallery-e0-s0-1-1", 120, 80),                      # superseded, > 3 days
        entry(7, main_, "gallery-e2-s2-2-1", 5, 1),                         # newest
        entry(8, main_, "playwright-chromium-1.65.2", 30, 20),              # replaced
        entry(9, main_, "playwright-chromium-webkit-1.65.2", 6, 1),         # newest
        entry(10, "refs/pull/5/merge", "v0-rust-test-Linux-x64-55590f80-dddd", 30, 20),  # closed
        entry(11, "refs/pull/6/merge", "v0-rust-test-Linux-x64-55590f80-dddd", 30, 20),  # open
        entry(12, "refs/pull/5/merge", "v0-rust-test-macos-x-dddd", 3, 2),  # closed, used lately
        entry(13, "refs/heads/gone", "v0-rust-test-Linux-x64-55590f80-eeee", 30, 20),
        entry(14, "refs/heads/release-0.3", "v0-rust-test-Linux-x64-55590f80-ffff", 30, 20),
    ]
    got = {e["id"] for e, _ in select(entries, {6}, {"main", "release-0.3"}, now, timedelta(hours=12))}
    want = {1, 6, 8, 10, 13}
    assert got == want, f"deleted {sorted(got)}, want {sorted(want)}"
    print("cache_hygiene self-test: ok")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--repo", default=None, help="OWNER/NAME (default: this checkout's)")
    ap.add_argument("--dry-run", action="store_true", help="list what would go, delete nothing")
    ap.add_argument("--min-idle-hours", type=float, default=12.0)
    ap.add_argument("--self-test", action="store_true", help="check the rules on made-up entries")
    a = ap.parse_args()
    if a.self_test:
        self_test()
        return 0
    repo = a.repo or gh_json(["repo", "view", "--json", "nameWithOwner"])["nameWithOwner"]
    now = datetime.now(timezone.utc)

    entries = caches(repo)
    open_prs = {p["number"] for p in gh_json(
        ["pr", "list", "-R", repo, "--state", "open", "--limit", "1000", "--json", "number"])}
    names = subprocess.run(["gh", "api", "--paginate", f"repos/{repo}/branches?per_page=100",
                            "--jq", ".[].name"], check=True, capture_output=True, text=True).stdout
    branches = set(names.split())
    if "main" not in branches:
        sys.exit("cache_hygiene: the branch list has no main; deleting nothing")
    doomed = select(entries, open_prs, branches, now, timedelta(hours=a.min_idle_hours))

    total = sum(e["size_in_bytes"] for e in entries)
    freed = 0
    for e, why in sorted(doomed, key=lambda d: (d[0]["ref"], d[0]["key"])):
        print(f"{e['size_in_bytes'] / 1e6:8.1f} MB  {e['ref']}  {e['key']}  ({why})")
        if a.dry_run:
            freed += e["size_in_bytes"]
            continue
        # An entry GitHub evicted meanwhile is already gone: say so, go on.
        r = subprocess.run(["gh", "api", "-X", "DELETE", f"repos/{repo}/actions/caches/{e['id']}"],
                           capture_output=True, text=True)
        if r.returncode == 0:
            freed += e["size_in_bytes"]
        else:
            print(f"          not deleted: {(r.stderr or r.stdout).strip()[:200]}")
    verb = "would delete" if a.dry_run else "deleted"
    print(f"{len(entries)} entries, {total / 1e9:.2f} GB; {verb} {len(doomed)}, "
          f"{freed / 1e9:.2f} GB; {(total - freed) / 1e9:.2f} GB left")
    return 0


if __name__ == "__main__":
    sys.exit(main())
