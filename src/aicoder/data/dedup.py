"""Exact and near-duplicate removal (MinHash LSH)."""

from __future__ import annotations

import hashlib
import re

from datasketch import MinHash, MinHashLSH

_WS = re.compile(r"\s+")
_TOK = re.compile(r"\w+")


def normalize(text: str) -> str:
    return _WS.sub(" ", text).strip().lower()


def exact_key(*parts: str) -> str:
    return hashlib.sha1("\x00".join(normalize(p) for p in parts).encode("utf-8")).hexdigest()


def _shingles(text: str, k: int = 5) -> set[str]:
    toks = _TOK.findall(text.lower())
    if len(toks) < k:
        return {" ".join(toks)}
    return {" ".join(toks[i : i + k]) for i in range(len(toks) - k + 1)}


class Deduplicator:
    """Streaming dedup: call ``is_duplicate`` once per record in order; first copy wins."""

    def __init__(self, near_threshold: float = 0.85, num_perm: int = 64):
        self.num_perm = num_perm
        self.seen: set[str] = set()
        self.lsh = MinHashLSH(threshold=near_threshold, num_perm=num_perm) if near_threshold < 1 else None
        self.exact_hits = 0
        self.near_hits = 0

    def is_duplicate(self, key: str, prompt: str, response: str) -> bool:
        ek = exact_key(prompt, response)
        if ek in self.seen:
            self.exact_hits += 1
            return True
        self.seen.add(ek)
        if self.lsh is None:
            return False
        mh = MinHash(num_perm=self.num_perm)
        for s in _shingles(prompt + "\n" + response):
            mh.update(s.encode("utf-8"))
        if self.lsh.query(mh):
            self.near_hits += 1
            return True
        self.lsh.insert(key, mh)
        return False
