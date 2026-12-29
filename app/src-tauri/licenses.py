"""Collects the licence texts of every library that is built into Orbem, for Windows and Ubuntu, into licenses.txt.

Run it after changing dependencies:  python licenses.py   (needs cargo; reads the sources cargo already has)
It stops when a library has no licence that is known here, so that nobody ships one unread."""
import json, re, subprocess, sys
from pathlib import Path

HERE = Path(__file__).parent
TARGETS = ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"]
# all of these allow use in a closed or open program when their text is included
OK = {"MIT", "MIT-0", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD", "Unlicense",
      "CC0-1.0", "BSL-1.0", "Unicode-3.0", "Unicode-DFS-2016", "MPL-2.0", "OpenSSL", "CDLA-Permissive-2.0", "NCSA", "bzip2-1.0.6"}

def allowed(expr):
    """An SPDX expression can be met with the licences above ("A OR B": one is enough, "A AND B": all)."""
    s = expr.replace("/", " OR ")
    names = sorted(set(re.findall(r"[A-Za-z0-9.\-]+(?: WITH [A-Za-z0-9.\-]+)?", s)) - {"OR", "AND"}, key=len, reverse=True)
    for i, n in enumerate(names):
        s = re.sub(r"(?<![\w.\-])" + re.escape(n) + r"(?![\w.\-])", f"@{i}@", s)
    s = re.sub(r"@(\d+)@", lambda m: str(names[int(m[1])] in OK), s).replace(" OR ", " or ").replace(" AND ", " and ")
    return re.fullmatch(r"[TrueFalsndo() ]+", s) is not None and eval(s, {"__builtins__": {}})

def linked(target):
    """Packages that end up in the program: normal dependencies only, not build tools or tests."""
    m = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target], cwd=HERE, check=True, capture_output=True).stdout)
    nodes, seen, todo = {n["id"]: n for n in m["resolve"]["nodes"]}, set(), [m["resolve"]["root"]]
    while todo:
        i = todo.pop()
        if i not in seen:
            seen.add(i)
            todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    return {p["id"]: p for p in m["packages"] if p["id"] in seen and p["id"] != m["resolve"]["root"]}

def main():
    pk = {}
    for t in TARGETS:
        pk.update(linked(t))
    pk = sorted(pk.values(), key=lambda p: (p["name"].lower(), p["version"]))
    bad = [f'{p["name"]} {p["version"]}: {p["license"]}' for p in pk if not p["license"] or not allowed(p["license"])]
    texts, by_text, none = {}, {}, []
    for p in pk:
        d = Path(p["manifest_path"]).parent
        f = [x for x in sorted(d.iterdir()) if x.is_file() and re.match(r"(?i)(licen[cs]e|copying|notice|unlicense|copyright)", x.name)]
        if (d / "LICENSES").is_dir():
            f += sorted(x for x in (d / "LICENSES").iterdir() if x.is_file())
        if not f:
            none.append(p)
        for x in f:
            t = "\n".join(l.rstrip() for l in x.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip().split("\n"))
            key = re.sub(r"\s+", " ", t)
            texts.setdefault(key, t)
            by_text.setdefault(key, []).append(f'{p["name"]} {p["version"]}')
    if bad:
        sys.exit("Not allowed or unknown:\n" + "\n".join(bad))
    out = ["LICENCES OF THE LIBRARIES BUILT INTO ORBEM", "",
           f"Orbem is built with {len(pk)} open-source libraries. This is the list, followed by their licence texts.",
           "Where a library offers a choice of licences, any of them may be used. The source of each one is at the address beside it.", ""]
    out += [f'- {p["name"]} {p["version"]} ({p["license"].replace("/", " OR ")})' + (f' by {", ".join(re.sub(r" *<[^>]*>", "", a) for a in p["authors"][:4])}' if p in none and p["authors"] else "") + (f'  {p["repository"]}' if p["repository"] else "") for p in pk]
    out += ["", "The user interface also contains ascii-reveal (MIT, Quan Hoang).", ""]
    out += [(HERE.parent / "ui" / "vendor" / "ascii-reveal" / "LICENSE").read_text(encoding="utf-8").strip(), ""]
    if none:
        kinds = sorted({n for p in none for n in re.findall(r"[A-Za-z0-9.\-]+", p["license"]) if n not in ("OR", "AND", "WITH")})
        out += ["These libraries come without a licence file of their own: " + ", ".join(p["name"] for p in none) + ".",
                "They are used under the licences named in the list, whose standard texts are below: " + ", ".join(kinds) + ".", ""]
    for k, names in sorted(by_text.items(), key=lambda x: (-len(x[1]), x[1][0].lower())):
        out += ["=" * 100, "For: " + ", ".join(dict.fromkeys(names)), "=" * 100, "", texts[k], ""]
    f = HERE / "licenses.txt"
    f.write_text("\n".join(out), encoding="utf-8", newline="\n")
    print(f"{len(pk)} libraries, {len(texts)} different texts, {f.stat().st_size // 1024} KB; without a file: {len(none)}")
    for p in none:
        print("  ", p["name"], p["version"], p["license"])
    from collections import Counter
    print(Counter(p["license"] for p in pk).most_common())

main()
