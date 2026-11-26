"""Build THIRD-PARTY-NOTICES.txt for rvt offline, from cargo metadata and the local registry.

Usage (from the repository root): python scripts/third_party_notices.py . THIRD-PARTY-NOTICES.txt
Reads `cargo metadata` and `cargo tree` with --offline, so the crates must already be
in the local registry (any earlier build puts them there). Run it again after Cargo.lock
changes.
"""
import hashlib
import json
import os
import re
import subprocess
import sys

TARGET = "x86_64-pc-windows-msvc"
LICENSE_RE = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense|ofl|ufl)", re.I)


def run(args, cwd):
    return subprocess.run(args, cwd=cwd, check=True, capture_output=True, text=True, encoding="utf-8").stdout


def main():
    root, out = sys.argv[1], sys.argv[2]
    meta = json.loads(run(["cargo", "metadata", "--offline", "--format-version", "1",
                           "--filter-platform", TARGET], root))
    tree = run(["cargo", "tree", "--offline", "-p", "rvt-gui", "-e", "normal", "--target", TARGET,
                "--prefix", "none", "-f", "{p}"], root)
    wanted = set()
    for line in tree.splitlines():
        line = line.replace("(*)", "").strip()
        if not line:
            continue
        parts = line.split()
        name, ver = parts[0], parts[1].lstrip("v")
        wanted.add((name, ver))
    members = set(meta["workspace_members"])
    pkgs = []
    for p in meta["packages"]:
        if (p["name"], p["version"]) not in wanted or p["id"] in members:
            continue
        if any("proc-macro" in t["kind"] for t in p["targets"]):
            continue  # runs at build time only, not part of the executables
        pkgs.append(p)
    pkgs.sort(key=lambda p: (p["name"].lower(), p["version"]))

    texts = {}  # hash -> (title, text, [crates])
    per_crate = []
    for p in pkgs:
        d = os.path.dirname(p["manifest_path"])
        files = []
        for base in (d, os.path.join(d, "fonts")):
            if not os.path.isdir(base):
                continue
            for f in sorted(os.listdir(base)):
                full = os.path.join(base, f)
                if not os.path.isfile(full):
                    continue
                is_font_txt = base.endswith("fonts") and f.lower().endswith(".txt")
                if LICENSE_RE.match(f) or is_font_txt:
                    files.append(full)
        label = f'{p["name"]} {p["version"]}'
        keys = []
        for full in files:
            with open(full, "r", encoding="utf-8", errors="replace") as fh:
                text = fh.read().replace("\r\n", "\n").strip("\n")
            norm = re.sub(r"\s+", " ", text).strip()
            h = hashlib.sha256(norm.encode()).hexdigest()
            rel = os.path.relpath(full, d).replace("\\", "/")
            if h not in texts:
                texts[h] = [rel, text, []]
            texts[h][2].append(label)
            keys.append((rel, h))
        per_crate.append((p, keys))

    missing = [f'{p["name"]} {p["version"]}' for p, k in per_crate if not k]
    order = []
    for _, keys in per_crate:
        for _, h in keys:
            if h not in order:
                order.append(h)
    ids = {h: i + 1 for i, h in enumerate(order)}

    lines = []
    w = lines.append
    w("THIRD-PARTY NOTICES")
    w("===================")
    w("")
    w("rvt itself is under the MIT licence (LICENSE). The executables rvt.exe and rvt-gui.exe")
    w("also contain the third-party works listed here, each under its own licence. This file")
    w("reproduces their copyright notices and licence texts, as those licences require.")
    w("")
    w("rvt.exe contains no third-party crate; like rvt-gui.exe it includes the Rust standard")
    w("library (section 1). rvt-gui.exe also contains the Inter font (section 2) and the Rust")
    w("crates of section 3, among them the egui default fonts (epaint_default_fonts: Ubuntu")
    w("Light, Hack, Noto Emoji and the emoji icon fonts). Where a crate offers a choice of")
    w("licences, rvt uses it under any of the permissive ones listed (for self_cell:")
    w("Apache-2.0). Build-time-only crates (procedural macros) are not part of the")
    w("executables and are not listed. Identical licence texts are printed once, in")
    w("section 4, and referred to by number.")
    w("")
    w("Generated offline from Cargo.lock and the crates' own licence files.")
    w("")
    w("1. Rust standard library")
    w("------------------------")
    w("")
    w("The Rust standard library (std, core, alloc) is Copyright The Rust Project Developers")
    w("and is licensed under the MIT licence or the Apache License 2.0, at your option.")
    w("See https://github.com/rust-lang/rust/blob/master/COPYRIGHT. The MIT text and the")
    w("Apache License 2.0 text appear in section 4.")
    w("")
    w("2. Inter font (gui/assets/Inter-opsz-wght.ttf)")
    w("-----------------------------------------------")
    w("")
    with open(os.path.join(root, "gui", "assets", "Inter-OFL.txt"), encoding="utf-8") as fh:
        w(fh.read().replace("\r\n", "\n").strip("\n"))
    w("")
    w("3. Rust crates in rvt-gui.exe")
    w("-----------------------------")
    w("")
    def most_used(word):
        best = max((h for h in order if word in texts[h][0].upper()), key=lambda h: len(texts[h][2]))
        return ids[best]

    apache_id = most_used("APACHE")
    # A plain MIT text without anyone's copyright line (the form of the Rust project's
    # LICENSE-MIT), for the standard library and for crates that ship no licence file.
    with open(os.path.join(root, "LICENSE"), encoding="utf-8") as fh:
        body = [l for l in fh.read().replace("\r\n", "\n").split("\n") if not l.startswith("Copyright")]
    generic = re.sub(r"\n{3,}", "\n\n", "\n".join(body)).strip("\n")
    gh = "generic-mit"
    texts[gh] = ["MIT licence (text without a copyright line)", generic,
                 ["Rust standard library"] + [f'{p["name"]} {p["version"]}' for p, k in per_crate
                                              if not k and "MIT" in (p.get("license") or "")]]
    order.append(gh)
    ids[gh] = len(order)
    mit_id = ids[gh]
    for p, keys in per_crate:
        lic = p.get("license") or "(see licence file)"
        refs = ", ".join(f"[{ids[h]}] {rel}" for rel, h in keys)
        if not refs:
            named = [f"the Apache License 2.0 text [{apache_id}]"] if "Apache" in lic else []
            if "MIT" in lic:
                named.append(f"the MIT text [{mit_id}]")
            refs = ("the package ships no licence file; for its declared licence see "
                    + " and ".join(named) + "; copyright is held by the authors listed above")
        w(f'{p["name"]} {p["version"]}')
        w(f"  Licence: {lic}")
        if p.get("repository"):
            w(f'  Source: {p["repository"]}')
        if p.get("authors"):
            w(f'  Authors: {", ".join(p["authors"])}')
        w(f"  Texts: {refs}")
        w("")
    w("4. Licence texts")
    w("----------------")
    w("")
    for h in order:
        rel, text, crates = texts[h]
        w("=" * 78)
        w(f"[{ids[h]}] {rel}")
        w(f"Used by: {', '.join(crates)}")
        w("=" * 78)
        w("")
        w(text)
        w("")
    with open(out, "w", encoding="utf-8", newline="\n") as fh:
        fh.write("\n".join(lines).rstrip("\n") + "\n")
    print(f"crates={len(pkgs)} texts={len(order)} missing={missing}")


if __name__ == "__main__":
    main()
