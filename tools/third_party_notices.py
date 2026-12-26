"""Write the notices of the Rust crates compiled into the Python wheels and the R package.

Each compiled package contains the Rust engine, and with it the crates it links (pyo3 or
extendr-api, serde, rayon and others). Every one of them may be used under the MIT licence, which
asks that its copyright notice and permission notice travel with copies. For each package this
script lists the crates its extension links on any system the packages are built for (`cargo tree`,
normal dependencies, procedural macros excluded: those run only at compile time), takes each one's copyright lines from its licence file,
and writes them with the MIT licence text:

- `python/THIRD-PARTY-NOTICES`, for the wheels (the crate `ava-python`);
- `r/inst/THIRD-PARTY-NOTICES`, for the R package (the crate `ava-r`).

Run it after any change to a Cargo.lock (CI checks that the files are current):

    ~/.venvs/ava-python/bin/python tools/third_party_notices.py          # write the files
    ~/.venvs/ava-python/bin/python tools/third_party_notices.py --check  # fail if one is stale
"""

from __future__ import annotations

import json
import pathlib
import re
import subprocess
import sys
import textwrap

ROOT = pathlib.Path(__file__).resolve().parent.parent
OURS = {"applyverbalautopsy", "ava-python", "ava-r"}

# Each compiled package: the file to write, the folder cargo runs in (the R glue is a workspace
# of its own, and takes the engine beside it through `r/.cargo/config.toml`), its crate,
# what the notices call it, and where its own licence is stated.
PACKAGES = [
    (
        ROOT / "python" / "THIRD-PARTY-NOTICES",
        ROOT,
        "ava-python",
        "wheels",
        "The wheels contain",
        "LICENSE, NOTICE",
    ),
    (
        ROOT / "r" / "inst" / "THIRD-PARTY-NOTICES",
        ROOT / "r" / "src" / "rust",
        "ava-r",
        "R package",
        "The compiled R package contains",
        "NOTICE",
    ),
]

# The systems the packages are built for. The crates are listed for all of them, so the files are the
# same wherever this script runs (libc, for example, is linked on macOS and not on Windows).
TARGETS = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-unknown-linux-gnu",
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-gnu",
    "x86_64-pc-windows-msvc",
]

MIT = """\
Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction,
including without limitation the rights to use, copy, modify, merge, publish, distribute,
sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT
OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
"""


def run(cwd: pathlib.Path, *args: str) -> str:
    return subprocess.run(args, cwd=cwd, check=True, capture_output=True, text=True).stdout


def linked(cwd: pathlib.Path, crate: str) -> list[tuple[str, str]]:
    """(name, version) of every crate linked into the extension, ours excluded."""
    tree = run(
        cwd,
        "cargo",
        "tree",
        "--locked",
        "-p",
        crate,
        "-e",
        "normal,no-proc-macro",
        "--prefix",
        "none",
        "-f",
        "{p}",
        *(arg for target in TARGETS for arg in ("--target", target)),
    )
    found = set()
    for line in tree.splitlines():
        parts = line.split()
        if len(parts) >= 2 and parts[0] not in OURS:
            found.add((parts[0], parts[1].lstrip("v")))
    return sorted(found)


# Crates published without a licence file: the copyright line of their source repository's
# licence (extendr: LICENSE.md at https://github.com/extendr/extendr, read 2026-12-13).
UPSTREAM = {
    "extendr-api": ["Copyright (c) 2020 extendr authors"],
    "extendr-ffi": ["Copyright (c) 2020 extendr authors"],
}

# A licence file that credits works the crate derives from (libm: musl, Sun and others) is quoted
# from this line to its end, so those notices travel too.
DERIVED = "contains the following copyrights"


def copyright_lines(manifest: pathlib.Path) -> list[str]:
    folder = manifest.parent
    names = ["LICENSE-MIT", "LICENSE-MIT.md", "LICENSE", "LICENSE.txt", "LICENSE.md", "COPYING"]
    for name in names:
        path = folder / name
        if path.is_file():
            text = path.read_text(encoding="utf-8", errors="replace")
            at = text.find(DERIVED)
            if at >= 0:
                return text[text.rfind("\n", 0, at) + 1 :].rstrip().splitlines()
            lines = [
                line.strip()
                for line in text.splitlines()
                if re.match(r"\s*copyright\s*(\(c\)|©|\d)", line, re.IGNORECASE)
            ]
            if lines:
                return lines
    return []


def notices(cwd: pathlib.Path, crate: str, what: str, contains: str, ours: str) -> str:
    meta = json.loads(run(cwd, "cargo", "metadata", "--locked", "--format-version", "1"))
    packages = {(p["name"], p["version"]): p for p in meta["packages"]}
    blocks = []
    for name, version in linked(cwd, crate):
        p = packages[(name, version)]
        licence = p["license"] or "(see the crate)"
        if "MIT" not in licence:
            sys.exit(f"{name} {version}: licence {licence!r} does not offer MIT; review it")
        lines = copyright_lines(pathlib.Path(p["manifest_path"])) or UPSTREAM.get(name, [])
        if not lines:
            authors = ", ".join(a.split(" <")[0] for a in p["authors"]) or f"the {name} authors"
            lines = [f"Copyright (c) {authors}"]
        source = p.get("repository") or f"https://crates.io/crates/{name}"
        blocks.append(
            f"{name} {version} ({licence}; used under MIT)\n{source}\n" + "\n".join(lines)
        )
    title = f"Third-party notices for the applyverbalautopsy {what}"
    lines = textwrap.wrap(
        f"{contains} AVA's Rust engine, compiled with the crates below. AVA's own code is "
        f"licensed under GPL-3.0-or-later ({ours}). Each crate below is used under the "
        "MIT licence, one of the licences it offers; its copyright notice is given with it, and "
        "the MIT licence text follows the list. This file is written by "
        "tools/third_party_notices.py.",
        width=89,
    )
    head = f"{title}\n{'=' * len(title)}\n\n" + "\n".join(lines) + "\n"
    return head + "\n\n" + "\n\n".join(blocks) + "\n\n\nThe MIT licence\n---------------\n\n" + MIT


def main() -> None:
    stale = []
    for out, *package in PACKAGES:
        text = notices(*package)
        name = out.relative_to(ROOT)
        if "--check" in sys.argv:
            if not out.is_file() or out.read_text(encoding="utf-8") != text:
                stale.append(str(name))
            else:
                print(f"{name} is current")
        else:
            out.write_text(text, encoding="utf-8")
            print(f"wrote {name}")
    if stale:
        sys.exit(f"{', '.join(stale)}: stale; run tools/third_party_notices.py")


if __name__ == "__main__":
    main()
