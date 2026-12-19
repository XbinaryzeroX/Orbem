"""Benchmark contamination detection by n-gram overlap.

Any training record that shares a 13-token sequence with a benchmark prompt,
reference solution or test is dropped (the same window size used in GPT-3 / Llama
decontamination). The index is built from the exact benchmark copies we evaluate on.
"""

from __future__ import annotations

import json
import re
from pathlib import Path

# Word tokens only (identifiers, keywords, numbers). Counting punctuation as tokens makes a
# 13-gram span just ~5 words of code and flags generic idioms like `for i in range(len(x))`.
_TOK = re.compile(r"\w+")


def tokens(text: str) -> list[str]:
    return _TOK.findall(text.lower())


def informative(gram: tuple[str, ...], min_distinct_words: int = 6) -> bool:
    """Reject n-grams that cannot identify a specific benchmark task: number runs
    (`1 2 3 4 ...`) and textbook idioms (`dp i j max dp i 1 j ...`). Verified by spot-checking
    flagged records (docs/reports/data-pilot-v1.md)."""
    words = {w for w in gram if len(w) >= 2 and not w.isdigit()}
    return len(words) >= min_distinct_words


def ngrams(text: str, n: int) -> set[tuple[str, ...]]:
    t = tokens(text)
    return {g for g in (tuple(t[i : i + n]) for i in range(len(t) - n + 1)) if informative(g)}


class ContaminationIndex:
    def __init__(self, n: int = 13):
        self.n = n
        self.grams: set[tuple[str, ...]] = set()
        self.sources: dict[str, int] = {}

    def add(self, text: str, source: str) -> None:
        g = ngrams(text, self.n)
        self.grams |= g
        self.sources[source] = self.sources.get(source, 0) + 1

    def hits(self, text: str) -> int:
        t = tokens(text)
        n = self.n
        return sum(1 for i in range(len(t) - n + 1) if tuple(t[i : i + n]) in self.grams)

    def is_contaminated(self, text: str) -> bool:
        return self.hits(text) > 0

    def save(self, path: Path) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            json.dump({"n": self.n, "sources": self.sources, "grams": [" ".join(g) for g in self.grams]}, f)

    @classmethod
    def load(cls, path: Path) -> "ContaminationIndex":
        with open(path, encoding="utf-8") as f:
            d = json.load(f)
        idx = cls(d["n"])
        idx.sources = d["sources"]
        idx.grams = {tuple(g.split(" ")) for g in d["grams"]}
        return idx


def build_benchmark_index(benchmarks: list[dict], n: int = 13) -> ContaminationIndex:
    """benchmarks: [{"hf_id", "split", "fields": [...]}] -> index over those text fields."""
    from datasets import load_dataset

    idx = ContaminationIndex(n)
    for b in benchmarks:
        ds = load_dataset(b["hf_id"], b.get("config"), split=b["split"], revision=b.get("revision"))
        for row in ds:
            for field in b["fields"]:
                val = row.get(field)
                if isinstance(val, list):
                    val = "\n".join(map(str, val))
                if val:
                    idx.add(str(val), b["hf_id"])
    return idx
