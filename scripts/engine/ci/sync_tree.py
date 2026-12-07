#!/usr/bin/env python3
"""Brings a built Chromium tree (macOS or Linux) to this checkout's series without touching any path whose type, mode,
symlink target and bytes already match, so siso rebuilds only what the change touched.

  sync_tree.py --src <chromium src> --base <series base> --platform mac|linux [--cpu arm64|x64]

1. Refuses a series with a patch series.py can't inventory (one that deletes, renames, copies or only changes a mode:
   series.py reads only +++ lines, so capture-base and check can't cover it either).
2. Adds to the base each file the series now changes that the base lacks and the series never touched on this tree
   (not in the ledger; a seed captures every file its series touched), copied from the tree, where it is still as step
   3 left it. A warm tree's base was captured for the series it was seeded with, so a newer patch's file would
   otherwise come from chromium's git HEAD, which lacks step 3's patches and substitutions.
3. Materializes the whole series from the base into a scratch dir (series.py materialize --until <last step>): every
   touched file, and every file under the layers' own directories, as the series leaves them.
4. Reconciles the tree over the union of what the series touches now, what it touched last time (the ledger,
   .ardia-ci-touched.json beside src) and what sits under the layers' directories: writes a path only when it differs,
   removes what the series no longer makes there, and puts a path the series stopped touching back to the base (or
   chromium's git HEAD), or removes it when neither has it.
5. Runs series.py check (the tree must equal the series from the base, byte for byte), then writes the ledger.
"""

import argparse
import filecmp
import json
import os
import pathlib
import re
import shutil
import stat
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[2]
SERIES = REPO / "engine" / "patches" / "series.py"
UNSUPPORTED = re.compile(r"^(?:\+\+\+ /dev/null(?:\s|$)|(?:rename|copy) (?:from|to) |(?:old|new) mode )", re.M)

sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "engine" / "patches" / "build"))
import series_inventory  # noqa: E402
from target_config import configuration  # noqa: E402


def files_under(root, rel_dirs):
    found = set()
    for rel in rel_dirs:
        top = pathlib.Path(root, rel)
        if not top.is_dir() or top.is_symlink():
            continue
        for dirpath, dirnames, names in os.walk(top):
            for name in names + [d for d in dirnames if os.path.islink(os.path.join(dirpath, d))]:
                found.add(str(pathlib.Path(dirpath, name).relative_to(root)))
    return found


def same(a, b):
    if not os.path.lexists(a) or not os.path.lexists(b):
        return os.path.lexists(a) == os.path.lexists(b)
    sa, sb = os.lstat(a), os.lstat(b)
    if stat.S_IFMT(sa.st_mode) != stat.S_IFMT(sb.st_mode):
        return False
    if stat.S_ISLNK(sa.st_mode):
        return os.readlink(a) == os.readlink(b)
    if not stat.S_ISREG(sa.st_mode):
        return False
    return (sa.st_mode & 0o7777) == (sb.st_mode & 0o7777) and sa.st_size == sb.st_size and filecmp.cmp(a, b, shallow=False)


def place(source, target):
    target = pathlib.Path(target)
    if target.is_dir() and not target.is_symlink():
        sys.exit(f"sync: {target} is a directory where the series puts a file; reseed the tree")
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_name(f".{target.name}.ci-sync")
    if os.path.lexists(tmp):
        os.unlink(tmp)
    if os.path.islink(source):
        os.symlink(os.readlink(source), tmp)
    else:
        shutil.copyfile(source, tmp)
        os.chmod(tmp, os.stat(source).st_mode & 0o7777)
    os.replace(tmp, target)


def remove(target):
    if os.path.lexists(target):
        if os.path.isdir(target) and not os.path.islink(target):
            sys.exit(f"sync: {target} is a directory where the series expects none; reseed the tree")
        os.unlink(target)


def reconcile(tree, want, inventory, previous, original_of):
    desired = set(inventory["files"]) | files_under(want, inventory["dirs"])
    owned_now = files_under(tree, inventory["dirs"])
    earlier = set(previous["paths"]) if previous else set()
    changed, removed, restored = [], [], []
    for rel in sorted(desired | owned_now | earlier):
        target, wanted = pathlib.Path(tree, rel), pathlib.Path(want, rel)
        if rel in desired or rel in owned_now:
            if rel in desired and os.path.lexists(wanted):
                if not same(wanted, target):
                    place(wanted, target)
                    changed.append(rel)
            elif os.path.lexists(target):
                remove(target)
                removed.append(rel)
            continue
        original = original_of(rel)
        if original is None:
            if os.path.lexists(target):
                remove(target)
                removed.append(rel)
        elif not same(original, target):
            place(original, target)
            restored.append(rel)
    return {"paths": sorted(desired), "changed": changed, "removed": removed, "restored": restored}


def check_base_target(base, platform, cpu):
    marker = pathlib.Path(base, ".ardia-series-target")
    if not marker.exists():
        return
    try:
        recorded = json.loads(marker.read_text())
    except (ValueError, OSError) as error:
        sys.exit(f"sync: {marker}: invalid base identity: {error}")
    if recorded != {"platform": platform, "cpu": cpu}:
        sys.exit(f"sync: {base} belongs to {recorded}; use a separate base for {platform}/{cpu}")


def tracked_in_git(tree, rel):
    return subprocess.run(
        ["git", "-C", str(tree), "cat-file", "-e", f"HEAD:{rel}"],
        capture_output=True,
    ).returncode == 0


def write_ledger(ledger, paths, complete=True):
    record = {"paths": sorted(paths)}
    if not complete:
        record["complete"] = False
    tmp_ledger = ledger.with_name(ledger.name + ".tmp")
    tmp_ledger.write_text(json.dumps(record) + "\n")
    os.replace(tmp_ledger, ledger)


def hydrate_base(tree, base, inventory, previous, is_tracked=None):
    earlier = set(previous["paths"]) if previous else set()
    created = set(inventory["created"])
    hydrated = []
    for rel in inventory["files"]:
        if rel in created or rel in earlier or os.path.lexists(pathlib.Path(base, rel)):
            continue
        if is_tracked is not None and not is_tracked(rel):
            continue
        source = pathlib.Path(tree, rel)
        if not os.path.lexists(source) or (source.is_dir() and not source.is_symlink()):
            continue
        place(source, pathlib.Path(base, rel))
        hydrated.append(rel)
    return hydrated


def run_series(env, *args):
    p = subprocess.run([sys.executable, "-B", str(SERIES), *args], env=env, capture_output=True, text=True)
    if p.returncode:
        sys.exit(f"series.py {' '.join(args)} failed:\n{p.stdout}{p.stderr}")
    return p.stdout


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--src", required=True)
    p.add_argument("--base", required=True)
    p.add_argument("--platform", choices=["mac", "linux"], required=True)
    p.add_argument("--cpu", choices=["arm64", "x64"])
    a = p.parse_args()
    try:
        target = configuration(a.platform, a.cpu)
    except ValueError as error:
        sys.exit(f"sync: {error}")
    target_os, target_cpu = target["AC_TARGET_OS"], target["AC_TARGET_CPU"]
    src, base = pathlib.Path(a.src).resolve(), pathlib.Path(a.base).resolve()
    ledger = src.parent / ".ardia-ci-touched.json"
    env = dict(os.environ, CHROMIUM_SRC=str(src), AC_SERIES_BASE=str(base), AC_TARGET_OS=target_os,
               AC_TARGET_CPU=target_cpu, AC_CHROMIUM_BUILD=str(src.parents[2]))
    platform_args = ["--platform", target_os, "--cpu", target_cpu]
    inventory = series_inventory.inventory(target_os, target_cpu)
    for patch in inventory["patches"]:
        text = (REPO / "engine" / "patches" / patch).read_text(encoding="utf-8", errors="surrogateescape")
        if UNSUPPORTED.search(text):
            sys.exit(f"sync: {patch} deletes, renames, copies or changes a mode, which series.py can't inventory")
    check_base_target(base, target_os, target_cpu)
    previous = json.loads(ledger.read_text()) if ledger.exists() else None
    had_complete_ledger = previous is not None and previous.get("complete", True)
    hydrated = hydrate_base(
        src,
        base,
        inventory,
        previous,
        is_tracked=None if had_complete_ledger else (lambda rel: tracked_in_git(src, rel)),
    )
    with tempfile.TemporaryDirectory(prefix="ci-sync-") as tmp:
        scratch = pathlib.Path(tmp)
        want = scratch / "want"

        def original_of(rel):
            from_base = base / rel
            if os.path.lexists(from_base):
                return from_base
            shown = subprocess.run(["git", "-C", str(src), "show", f"HEAD:{rel}"], capture_output=True)
            if shown.returncode:
                return None
            out = scratch / "git-head" / rel
            out.parent.mkdir(parents=True, exist_ok=True)
            out.write_bytes(shown.stdout)
            listed = subprocess.run(["git", "-C", str(src), "ls-tree", "HEAD", "--", rel], capture_output=True, text=True).stdout.split()
            os.chmod(out, 0o755 if listed and listed[0] == "100755" else 0o644)
            return out

        run_series(env, "materialize", "--until", inventory["last"], str(want), *platform_args)
        earlier = set(previous["paths"]) if previous else set()
        desired = set(inventory["files"]) | files_under(want, inventory["dirs"])
        write_ledger(ledger, earlier | desired, complete=had_complete_ledger)
        result = reconcile(src, want, inventory, previous, original_of)
    run_series(env, "check", *platform_args)
    write_ledger(ledger, result["paths"])
    print(f"sync: {len(hydrated)} added to the base, {len(result['changed'])} written, "
          f"{len(result['restored'])} put back to the base, {len(result['removed'])} removed")
    for rel in hydrated[:100]:
        print(f"  based {rel}")
    for kind in ("changed", "restored", "removed"):
        for rel in result[kind][:100]:
            print(f"  {kind} {rel}")


if __name__ == "__main__":
    main()
