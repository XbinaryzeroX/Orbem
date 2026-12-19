"""Self-training data ("rejection sampling"): Granite answers real coding problems, the sandbox runs each
answer against the problem's tests, and only answers that PASS become training data. Failing answers are
kept as pairs (pass vs fail) for later preference training (DPO).

Why this instead of the pilot-v1 data: pilot-short made the model worse because it imitated a weaker
model's answers (docs/reports/pilot-short.md). Here every training answer is Granite's own, and verified.

Problems + tests come from bigcode/self-oss-instruct-sc2-exec-filter-50k (ODC-By, approved in the data
registry): each row's reference response ends with assert-based tests that the dataset authors executed.
We only reuse the INSTRUCTION and the TESTS; the reference answer is used just to check the tests are valid.
Benchmark contamination is filtered with the same 13-gram index as the data pipeline.

Stages (each writes a file under data/selftrain/<name>/ and can resume):
  prepare   -> problems.jsonl   (instruction, entry point, tests; tests validated against the reference)
  generate  -> samples.jsonl    (k answers per problem from Granite via llama.cpp; stops at a deadline)
  verify    -> verified.jsonl   (each answer run against the tests in the sandbox)
  build     -> data/processed/<name>/{train,val}.jsonl + pairs.jsonl + manifest.json
"""

from __future__ import annotations

import hashlib
import json
import random
import re
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

from aicoder import PROJECT_ROOT
from aicoder.data.filters import extract_code_blocks
from aicoder.eval.codegen import extract_solution
from aicoder.sandbox import run_python

RISKY = re.compile(r"\b(open\(|requests\.|urllib|socket|subprocess|os\.system|input\(|threading|multiprocessing|asyncio|tkinter|time\.sleep)")
NAMED = re.compile(r"(?:function|method)\s+(?:named|called)\s+`(\w+)`")


def _jsonl_write(path: Path, rows) -> int:
    path.parent.mkdir(parents=True, exist_ok=True)
    n = 0
    with open(path, "w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=True) + "\n")
            n += 1
    return n


def _jsonl_read(path: Path):
    if not path.exists():
        return []
    with open(path, encoding="utf-8") as f:
        return [json.loads(l) for l in f if l.strip()]


def parse_problem(row: dict) -> dict | None:
    """Turn a dataset row into {instruction, entry, tests, reference} or None if unusable."""
    instr = (row.get("instruction") or "").strip()
    resp = row.get("response") or ""
    if not instr or len(instr) > 2500:
        return None
    blocks = [c for lang, c in extract_code_blocks(resp) if lang in ("python", "")]
    named = NAMED.search(instr)
    entry = named.group(1) if named else None
    # reference = first block that defines the function; tests = the last other block with asserts
    ref_i = None
    for i, c in enumerate(blocks):
        m = re.search(r"def\s+(\w+)\s*\(", c)
        if m and (entry is None or re.search(rf"def\s+{re.escape(entry)}\s*\(", c)):
            ref_i, entry = i, entry or m.group(1)
            break
    if ref_i is None or not entry:
        return None
    ref = blocks[ref_i]
    tests = [c for i, c in enumerate(blocks) if i != ref_i and "assert" in c and not re.search(rf"def\s+{re.escape(entry)}\s*\(", c)]
    if not tests:
        return None
    test = tests[-1].strip()
    if entry not in test:
        return None
    if RISKY.search(test) or RISKY.search(ref):
        return None
    if test.count("assert") < 2:
        return None  # too weak a check: one assert passes too many wrong answers
    return {"instruction": instr, "entry": entry, "tests": test, "reference": ref}


def parse_oci(row: dict) -> dict | None:
    """nvidia/OpenCodeInstruct row -> problem. Only rows whose reference passed all 10 unit tests."""
    import ast

    if row.get("average_test_score") not in (1, 1.0, "1", "1.0"):
        return None
    instr = (row.get("input") or "").strip()
    if not instr or len(instr) > 3000:
        return None
    try:
        tests = [t.strip() for t in ast.literal_eval(row["unit_tests"]) if t.strip().startswith("assert")]
    except (ValueError, SyntaxError, TypeError):
        return None
    if len(tests) < 5:
        return None
    m = re.match(r"assert\s+(?:not\s+)?\(?\s*(\w+)\s*\(", tests[0])
    if not m:
        return None
    entry = m.group(1)
    blocks = [c for lang, c in extract_code_blocks(row.get("output") or "") if lang in ("python", "")]
    ref = next((c for c in blocks if re.search(rf"def\s+{re.escape(entry)}\s*\(", c)), None)
    test = "\n".join(tests)
    if not ref or RISKY.search(test) or RISKY.search(ref):
        return None
    return {"instruction": instr, "entry": entry, "tests": test, "reference": ref}


def prompt_for(p: dict) -> str:
    """The instruction, plus the function name the tests call when the instruction doesn't say it
    (otherwise Granite picks its own name and a correct answer fails the tests)."""
    instr = p["instruction"]
    if re.search(rf"\b{re.escape(p['entry'])}\b", instr):
        return instr
    return f"{instr}\n\nName the function `{p['entry']}`."


def alias_single_function(solution: str, entry: str) -> str:
    """Answers generated before prompt_for existed: if the answer defines exactly one top-level function
    under another name, test it under the expected name too."""
    if re.search(rf"^def\s+{re.escape(entry)}\s*\(", solution, re.M):
        return solution
    names = re.findall(r"^def\s+(\w+)\s*\(", solution, re.M)
    if len(set(names)) == 1:
        return f"{solution}\n\n{entry} = {names[0]}\n"
    return solution


def program(solution: str, tests: str) -> str:
    return f"{solution}\n\n# ---- tests ----\n{tests}\n"


def prepare(out_dir: Path, n_problems: int, seed: int = 7, workers: int = 8, log=print) -> Path:
    """Sample rows, parse, decontaminate, and keep problems whose reference answer passes its tests."""
    from datasets import load_dataset

    from aicoder.data.contamination import ContaminationIndex

    path = out_dir / "problems.jsonl"
    if path.exists():
        log(f"prepare: reusing {path} ({len(_jsonl_read(path))} problems)")
        return path
    cidx = ContaminationIndex.load(PROJECT_ROOT / ".cache" / "contamination_13.json")
    # streamed; a shuffle buffer mixes rows from across the first shards
    ds = load_dataset("nvidia/OpenCodeInstruct", split="train", streaming=True).shuffle(seed=seed, buffer_size=20000)
    cands, seen, scanned = [], set(), 0
    for row in ds:
        scanned += 1
        p = parse_oci(row)
        if p:
            key = hashlib.sha1(p["instruction"].lower().encode()).hexdigest()
            if key not in seen and not cidx.is_contaminated(p["instruction"] + "\n" + p["tests"]):
                seen.add(key)
                p["id"] = f"oci-{row['id']}"
                cands.append(p)
        if len(cands) >= int(n_problems * 1.25) or scanned >= n_problems * 12:
            break
    log(f"prepare: scanned {scanned} rows")
    log(f"prepare: {len(cands)} candidates parsed; validating tests against the reference answers")
    keep = []
    with ThreadPoolExecutor(workers) as ex:
        futs = {ex.submit(run_python, program(p["reference"], p["tests"]), 10, 1024): p for p in cands}
        for f in as_completed(futs):
            try:
                if f.result().passed:
                    keep.append(futs[f])
            except Exception:  # noqa: BLE001  (one bad row must not stop the run)
                pass
    keep.sort(key=lambda p: p["id"])
    keep = keep[:n_problems]
    _jsonl_write(path, keep)
    log(f"prepare: {len(keep)} problems with valid tests -> {path}")
    return path


def generate(out_dir: Path, gguf: Path, k: int, deadline: float, *, parallel: int = 8, max_tokens: int = 768,
             temperature: float = 0.8, log=print) -> Path:
    """k answers per problem from Granite (llama.cpp, non-thinking chat), until done or the deadline."""
    from aicoder.llamacpp import LlamaServer

    probs = _jsonl_read(out_dir / "problems.jsonl")
    path = out_dir / "samples.jsonl"
    done = {(r["id"], r["sample"]) for r in _jsonl_read(path)}
    todo = [(p, j) for p in probs for j in range(k) if (p["id"], j) not in done]
    log(f"generate: {len(done)} samples already done, {len(todo)} to go (k={k})")
    if not todo:
        return path
    t0, ntok, nsamp = time.time(), 0, 0
    with LlamaServer(gguf, ctx=parallel * (max_tokens + 1024), parallel=parallel,
                     log_path=out_dir / "llama-server.log") as srv, open(path, "a", encoding="utf-8") as f:
        def one(p, j):
            prompt = prompt_for(p)
            r = srv.chat([{"role": "user", "content": prompt}], max_tokens=max_tokens, temperature=temperature,
                         seed=1000 * j + 17, template_kwargs={"enable_thinking": False})
            return {"id": p["id"], "sample": j, "prompt": prompt, "text": r["text"], "finish": r["finish"], "tokens": r["tokens"]}

        with ThreadPoolExecutor(parallel) as ex:
            it = iter(todo)
            running = {ex.submit(one, p, j) for p, j in [next(it) for _ in range(min(parallel * 2, len(todo)))]}
            while running:
                fin = next(as_completed(running))
                running.remove(fin)
                try:
                    row = fin.result()
                    f.write(json.dumps(row, ensure_ascii=True) + "\n")
                    f.flush()
                    ntok += row["tokens"]
                    nsamp += 1
                except Exception as e:  # noqa: BLE001
                    log(f"generate: request failed: {e}")
                if nsamp and nsamp % 200 == 0:
                    el = time.time() - t0
                    log(f"generate: {nsamp} samples, {ntok / el:.0f} tok/s, {el / 60:.0f} min")
                if time.time() < deadline:
                    nxt = next(it, None)
                    if nxt:
                        running.add(ex.submit(one, *nxt))
    el = time.time() - t0
    log(f"generate: wrote {nsamp} samples in {el / 60:.1f} min ({ntok / max(el, 1):.0f} tok/s)")
    return path


def verify(out_dir: Path, workers: int = 8, log=print) -> Path:
    probs = {p["id"]: p for p in _jsonl_read(out_dir / "problems.jsonl")}
    samples = _jsonl_read(out_dir / "samples.jsonl")
    path = out_dir / "verified.jsonl"
    done = {(r["id"], r["sample"]) for r in _jsonl_read(path)}
    todo = [s for s in samples if (s["id"], s["sample"]) not in done]
    log(f"verify: {len(todo)} samples to run")

    def check(s):
        p = probs[s["id"]]
        sol = alias_single_function(extract_solution(s["text"], p["entry"]), p["entry"])
        if s["finish"] == "length" or not re.search(rf"\b{re.escape(p['entry'])}\b", sol):
            return {**s, "passed": False, "why": "truncated" if s["finish"] == "length" else "no-function"}
        res = run_python(program(sol, p["tests"]), 10, 1024)
        return {**s, "passed": res.passed, "why": res.status}

    def safe(s):
        try:
            return check(s)
        except Exception as e:  # noqa: BLE001  (one bad sample must not stop the run)
            return {**s, "passed": False, "why": f"error: {e}"[:200]}

    with ThreadPoolExecutor(workers) as ex, open(path, "a", encoding="utf-8") as f:
        for r in ex.map(safe, todo):
            f.write(json.dumps(r, ensure_ascii=True) + "\n")
    return path


def build(out_dir: Path, data_dir: Path, *, keep_all_pass: float = 0.35, val_frac: float = 0.03, seed: int = 0,
          log=print) -> dict:
    """One verified answer per problem (all problems with mixed results, a share of always-solved ones),
    plus pass/fail pairs for later DPO. Returns stats."""
    probs = {p["id"]: p for p in _jsonl_read(out_dir / "problems.jsonl")}
    by = {}
    for r in _jsonl_read(out_dir / "verified.jsonl"):
        by.setdefault(r["id"], []).append(r)
    rng = random.Random(seed)
    train, val, pairs = [], [], []
    stats = {"problems": len(by), "all_pass": 0, "mixed": 0, "all_fail": 0, "samples": 0, "passed": 0}
    for pid, rs in sorted(by.items()):
        ok = [r for r in rs if r["passed"]]
        bad = [r for r in rs if not r["passed"] and r.get("why") not in ("truncated",)]
        stats["samples"] += len(rs)
        stats["passed"] += len(ok)
        if not ok:
            stats["all_fail"] += 1
            continue
        if not bad and len(ok) == len(rs):
            stats["all_pass"] += 1
            if rng.random() > keep_all_pass:
                continue
        else:
            stats["mixed"] += 1
        ok.sort(key=lambda r: len(r["text"]))
        pick = ok[len(ok) // 2]  # median length: neither the terse nor the rambling one
        p = probs[pid]
        prompt = pick.get("prompt") or p["instruction"]  # the exact prompt the answer was generated from
        row = {"prompt": [{"role": "user", "content": prompt}],
               "completion": [{"role": "assistant", "content": pick["text"].strip()}],
               "id": pid, "source": "selftrain", "lang": "python"}
        (val if rng.random() < val_frac else train).append(row)
        for b in bad:
            if (b.get("prompt") or p["instruction"]) == prompt:  # only pair answers to the same prompt
                pairs.append({"prompt": prompt, "chosen": pick["text"].strip(), "rejected": b["text"].strip(), "id": pid})
    data_dir.mkdir(parents=True, exist_ok=True)
    stats["train"] = _jsonl_write(data_dir / "train.jsonl", train)
    stats["val"] = _jsonl_write(data_dir / "val.jsonl", val)
    stats["pairs"] = _jsonl_write(data_dir / "pairs.jsonl", pairs)
    stats["pass_rate"] = round(stats["passed"] / max(stats["samples"], 1), 3)
    (data_dir / "manifest.json").write_text(json.dumps({
        "source": "bigcode/self-oss-instruct-sc2-exec-filter-50k (instructions + tests only; ODC-By)",
        "answers": "Granite-4.2-8B (IBM GGUF Q6_K via llama.cpp), verified by running the tests",
        "built": time.strftime("%Y-%m-%d %H:%M:%S"), **stats}, indent=2))
    log(f"build: {stats}")
    return stats
