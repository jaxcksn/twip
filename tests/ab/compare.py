"""Base against head: what two builds of the engine produce from the same inputs, compared byte for byte.

    geometry   every fixture's laid-out pages (`twip-tools dump`), glyph positions included
    saves      every fixture saved unedited and after each edit family (`twip-tools roundtrip --edits all --keep`)
    fidelity   the round-trip gate's saved packages (`TWIP_FIDELITY_OUT`)
    scenarios  what each editor scenario saves (`TWIP_SCENARIO_OUT`)
    reuse      layout reuse counts over a fixed edit script (`TWIP_REUSE_OUT`)
    alloc      allocations and model heap per load and per keystroke (`TWIP_ALLOC_OUT`); printed, not a gate
    stripped   what saving with every source anchor dropped loses (`TWIP_STRIPPED_OUT`); printed, not a gate
    generated  what generating with no source package loses (`TWIP_GENERATED_OUT`); printed, not a gate

Saved packages are compared byte for byte; a package that differs is compared again part by part with the two
things no build controls masked: wall-clock times (revision, comment and property dates), content controls'
process-local ids (tests on several threads allocate them in any order), protection's random salt and the hash
made with it, and the order of the parts (the writer writes some in hash-map order). One that still differs is
compared as XML: each XML part in canonical form (C14N 2.0: attribute order, namespace declarations and empty
element forms aside; prefixes and text as written), other parts byte for byte. The report says how many matched
only each way.

Both builds read the head's fixtures; they are copied into the base's worktree for its tests. The base is built in
its own worktree (target/ab/base) with its own target folder, so the two builds never share one. A comparison the
base cannot produce (its sources name no such hook) is reported and skipped; a base that has the hook and produces
nothing fails the run.

Run: python3 -I tests/ab/compare.py <base revision> [--only geometry,saves,...] [--compare-only] [--head-only]
(`--compare-only` compares what target/ab already holds, without building or running anything; `--head-only` builds
and runs the head alone against the base target/ab/base already holds, which may be a link to another checkout's.)
Exits 1 when any output differs.
"""

import filecmp
import io
import xml.etree.ElementTree as ET
import os
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
WORK = REPO / "target" / "ab"
FIXTURES = REPO / "crates" / "twip" / "tests" / "fixtures"
ALL = ["geometry", "saves", "fidelity", "scenarios", "reuse", "alloc", "stripped", "generated"]
TESTS = {
    "fidelity": "tests::fidelity",
    "scenarios": "editing::tests::scenarios",
    "reuse": "editing::tests::reuse",
    "alloc": "tests::allocations::allocations_per_load_and_per_keystroke",
    "stripped": "editing::tests::stripped",
    "generated": "editing::tests::stripped",
}
REPORTS = {"alloc", "stripped", "generated"}
HOOKS = {
    "fidelity": "TWIP_FIDELITY_OUT",
    "scenarios": "TWIP_SCENARIO_OUT",
    "reuse": "TWIP_REUSE_OUT",
    "alloc": "TWIP_ALLOC_OUT",
    "stripped": "TWIP_STRIPPED_OUT",
    "generated": "TWIP_GENERATED_OUT",
}


def sh(args, cwd, env=None, check=True, out=None):
    print("+", " ".join(str(a) for a in args), flush=True)
    with open(out, "w") if out else open(os.devnull, "w") as sink:
        r = subprocess.run(args, cwd=cwd, env=env, stdout=sink if out else None)
    if check and r.returncode != 0:
        sys.exit(f"failed ({r.returncode}): {' '.join(str(a) for a in args)}")
    return r.returncode


def worktree(rev):
    """The base checked out in its own worktree, reading the head's fixtures like the head does."""
    path = WORK / "base"
    if not (path / ".git").exists():
        sh(["git", "worktree", "add", "--detach", "--force", str(path), rev], REPO)
    else:
        sh(["git", "checkout", "--detach", "--force", rev], path)
    staged = path / FIXTURES.relative_to(REPO)
    shutil.rmtree(staged, ignore_errors=True)
    shutil.copytree(FIXTURES, staged)
    return path


def has_hook(src, w):
    """Whether the tree at `src` writes the output `w` reads, so a missing output is a failure and not a gap."""
    if w not in HOOKS:
        return True
    hook = HOOKS[w].encode()
    return any(hook in p.read_bytes() for p in (src / "crates" / "twip" / "src").rglob("*.rs"))


def had_hook(side, src, w):
    """`has_hook` as `produce` recorded it beside the side's outputs, else as the tree at `src` has it now."""
    recorded = WORK / side / "hooks.txt"
    if recorded.exists():
        return w not in HOOKS or HOOKS[w] in recorded.read_text(encoding="utf-8").split()
    return has_hook(src, w)


def produce(side, src, what):
    out = WORK / side
    env = dict(os.environ, CARGO_TARGET_DIR=str(WORK / f"{side}-target"))
    tools = WORK / f"{side}-target" / "release" / "twip-tools"
    if {"geometry", "saves"} & set(what):
        sh(["cargo", "build", "-p", "twip-tools", "--profile", "bench"], src, env)
    if "geometry" in what:
        sh([tools, "dump", out / "geometry", FIXTURES], src, env)
    if "saves" in what:
        # Edits that fail are part of the output: both builds must fail them the same way.
        sh([tools, "roundtrip", "--edits", "all", "--keep", out / "saves", FIXTURES], src, env, check=False, out=out / "roundtrip.txt")
    hooks = [HOOKS[w] for w in HOOKS if has_hook(src, w)]
    (out / "hooks.txt").write_text("\n".join(hooks) + "\n", encoding="utf-8")
    tests = [TESTS[w] for w in what if w in TESTS]
    if tests:
        env.update(
            TWIP_FIDELITY_OUT=str(out / "fidelity"),
            TWIP_SCENARIO_OUT=str(out / "scenarios"),
            TWIP_REUSE_OUT=str(out / "reuse.txt"),
            TWIP_ALLOC_OUT=str(out / "alloc.txt"),
            TWIP_STRIPPED_OUT=str(out / "stripped.txt"),
            TWIP_GENERATED_OUT=str(out / "generated.txt"),
        )
        code = sh(["cargo", "nextest", "run", "-p", "twip", "--lib", "--no-fail-fast", *tests], src, env, check=False)
        (out / "tests.status").write_text(str(code), encoding="utf-8")


# Revision and comment dates (`w:date`, `w16cex:dateUtc`) and the core properties' times; no other text.
CLOCK = re.compile(rb'(\b(?:\w+:)?date(?:Utc)?="|<(?:\w+:)?(?:created|modified|lastPrinted)\b[^>]*>)\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ')
SALTED = re.compile(rb'((?:\w+:)?(?:hashValue|saltValue)=")[^"]*')
CONTROL_ID = re.compile(rb"(<(?:\w+:)?sdtPr>(?:(?!</(?:\w+:)?sdtPr>).)*?<(?:\w+:)?id (?:\w+:)?val=\")-?\d+", re.S)
MASKED = [0]
EQUIVALENT = [0]


def same_package(x, y):
    """Whether two packages hold the same parts once clock times and control ids are masked."""
    try:
        a, b = zipfile.ZipFile(io.BytesIO(x.read_bytes())), zipfile.ZipFile(io.BytesIO(y.read_bytes()))
    except zipfile.BadZipFile:
        return False
    if sorted(a.namelist()) != sorted(b.namelist()):
        return False
    return all(mask(a.read(n)) == mask(b.read(n)) for n in a.namelist())


def mask(d):
    return SALTED.sub(rb"\g<1>", CONTROL_ID.sub(rb"\g<1>0", CLOCK.sub(rb"\g<1>T", d)))


def canonical(d):
    """An XML part in canonical form, or None when it doesn't parse."""
    try:
        return ET.canonicalize(mask(d).decode("utf-8"))
    except (ET.ParseError, UnicodeDecodeError):
        return None


def equivalent_package(x, y):
    """Whether two packages hold the same parts, the XML ones equal in canonical form once masked."""
    try:
        a, b = zipfile.ZipFile(io.BytesIO(x.read_bytes())), zipfile.ZipFile(io.BytesIO(y.read_bytes()))
    except zipfile.BadZipFile:
        return False
    if sorted(a.namelist()) != sorted(b.namelist()):
        return False
    for n in a.namelist():
        p, q = a.read(n), b.read(n)
        if p == q:
            continue
        if not n.endswith((".xml", ".rels")):
            return False
        c = canonical(p)
        if c is None or c != canonical(q):
            return False
    return True


def same(x, y):
    if filecmp.cmp(x, y, shallow=False):
        return True
    if x.suffix == ".docx" and same_package(x, y):
        MASKED[0] += 1
        return True
    if x.suffix == ".docx" and equivalent_package(x, y):
        EQUIVALENT[0] += 1
        return True
    return False


def differences(a, b):
    """Files that differ or exist on one side only, relative to the two folders (or the two files)."""
    if a.is_file() or b.is_file():
        return [] if a.is_file() and b.is_file() and same(a, b) else [a.name]
    out = []
    names = {p.relative_to(a) for p in a.rglob("*") if p.is_file()} | {p.relative_to(b) for p in b.rglob("*") if p.is_file()}
    for n in sorted(names):
        x, y = a / n, b / n
        if not (x.is_file() and y.is_file() and same(x, y)):
            out.append(str(n))
    return out


def report(what, base_src):
    """Compares what target/ab/base and target/ab/head hold; true when any gated output differs or is missing."""
    failed = False
    paths = {"geometry": "geometry", "saves": "saves", "fidelity": "fidelity", "scenarios": "scenarios", "reuse": "reuse.txt", "alloc": "alloc.txt", "stripped": "stripped.txt", "generated": "generated.txt"}
    for w in what:
        a, b = WORK / "base" / paths[w], WORK / "head" / paths[w]
        if not a.exists():
            if had_hook("base", base_src, w):
                status = WORK / "base" / "tests.status"
                code = status.read_text(encoding="utf-8") if status.exists() else "not run"
                print(f"{w}: the base has the hook but produced nothing (tests exited {code})")
                failed = True
            else:
                print(f"{w}: the base has no such hook; skipped")
            continue
        if not b.exists():
            print(f"{w}: the head produced nothing")
            failed = True
            continue
        if w in REPORTS:
            print(f"{w} (base, then head):")
            for side in (a, b):
                print("".join(f"  {line}" for line in side.read_text(encoding="utf-8").splitlines(keepends=True)[-12:]))
            continue
        MASKED[0] = EQUIVALENT[0] = 0
        diff = differences(a, b)
        if w == "saves" and not differences(WORK / "base" / "roundtrip.txt", WORK / "head" / "roundtrip.txt") == []:
            diff.append("roundtrip.txt")
        masked = f" ({MASKED[0]} only with the uncontrolled values masked)" if MASKED[0] else ""
        if EQUIVALENT[0]:
            masked += f" ({EQUIVALENT[0]} only as equivalent XML)"
        print(f"{w}: {'identical' if not diff else f'{len(diff)} differ'}{masked}")
        for n in diff[:40]:
            print(f"  {n}")
        failed |= bool(diff)
    return failed


def main():
    args = sys.argv[1:]
    if not args or args[0].startswith("-"):
        sys.exit(__doc__)
    rev = args[0]
    what = args[args.index("--only") + 1].split(",") if "--only" in args else ALL
    if "--compare-only" in args:
        sys.exit(1 if report(what, WORK / "base") else 0)
    if "--head-only" in args:
        sh(["rm", "-rf", str(WORK / "head")], REPO)
        (WORK / "head").mkdir(parents=True)
        produce("head", REPO, what)
        sys.exit(1 if report(what, WORK / "base") else 0)
    for side in ("base", "head"):
        sh(["rm", "-rf", str(WORK / side)], REPO)
        (WORK / side).mkdir(parents=True)
    base = worktree(rev)
    produce("base", base, what)
    produce("head", REPO, what)
    sys.exit(1 if report(what, base) else 0)



if __name__ == "__main__":
    main()
