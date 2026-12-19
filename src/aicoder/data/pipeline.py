"""Dataset preparation pipeline.

    registry check -> load -> quality -> secrets -> PII redaction -> syntax ->
    contamination -> dedup -> difficulty -> deterministic split -> write + manifest

Every drop is counted per reason, and the manifest records exact upstream revisions,
licenses and counts, so each processed dataset has full provenance.
"""

from __future__ import annotations

import hashlib
import itertools
import json
import time
from collections import Counter
from pathlib import Path

import yaml

from aicoder import PROJECT_ROOT
from aicoder.config import config_hash
from aicoder.data import filters
from aicoder.data.contamination import ContaminationIndex, build_benchmark_index
from aicoder.data.dedup import Deduplicator
from aicoder.data.sources import ADAPTERS

REGISTRY = PROJECT_ROOT / "data" / "registry" / "datasets.yaml"


def load_registry() -> dict:
    with open(REGISTRY, encoding="utf-8") as f:
        return yaml.safe_load(f)


def split_of(record_id: str, val_frac: float, test_frac: float) -> str:
    """Deterministic split from a hash of the id: stable across runs and machines."""
    h = int(hashlib.sha256(record_id.encode()).hexdigest()[:8], 16) / 0xFFFFFFFF
    return "test" if h < test_frac else "val" if h < test_frac + val_frac else "train"


def to_chat(rec: dict) -> dict:
    """TRL prompt/completion conversational format: loss is computed on the completion only."""
    return {
        "prompt": [{"role": "user", "content": rec["prompt"]}],
        "completion": [{"role": "assistant", "content": rec["response"]}],
        "id": rec["id"],
        "source": rec["source"],
        "lang": rec["lang"],
        "difficulty": rec["difficulty"],
    }


def _resolve_revision(hf_id: str) -> str | None:
    try:
        from huggingface_hub import HfApi

        return HfApi().dataset_info(hf_id).sha
    except Exception:
        return None


def get_contamination_index(registry: dict, n: int, cache: Path, log=print) -> ContaminationIndex:
    if cache.exists():
        return ContaminationIndex.load(cache)
    benches = [
        {"hf_id": b["hf_id"], "split": b["split"], "fields": b["contamination_fields"]}
        for b in registry["benchmarks"].values()
        if b.get("contamination_fields")
    ]
    log(f"building contamination index from {[b['hf_id'] for b in benches]}")
    idx = build_benchmark_index(benches, n=n)
    idx.save(cache)
    return idx


def run(cfg: dict, log=print) -> dict:
    registry = load_registry()
    out_dir = PROJECT_ROOT / cfg["output_dir"]
    out_dir.mkdir(parents=True, exist_ok=True)
    f_cfg = cfg.get("filters", {})
    split_cfg = cfg.get("split", {"val_frac": 0.02, "test_frac": 0.02})

    contam = None
    if f_cfg.get("contamination", True):
        contam = get_contamination_index(
            registry, f_cfg.get("contamination_ngram", 13),
            PROJECT_ROOT / ".cache" / f"contamination_{f_cfg.get('contamination_ngram', 13)}.json", log,
        )
        log(f"contamination index: {len(contam.grams):,} n-grams from {contam.sources}")

    dedup = Deduplicator(near_threshold=f_cfg.get("near_dup_threshold", 0.85))
    drops: Counter = Counter()
    kept: Counter = Counter()
    by_split: Counter = Counter()
    by_difficulty: Counter = Counter()
    pii_redactions = 0
    sources_manifest = []
    writers = {s: open(out_dir / f"{s}.jsonl", "w", encoding="utf-8") for s in ("train", "val", "test")}
    t0 = time.time()
    try:
        for src in cfg["sources"]:
            name = src["name"]
            entry = registry["sources"].get(name)
            if entry is None:
                raise ValueError(f"source {name!r} not in registry")
            if entry["status"] != "approved" and not src.get("allow_review_status"):
                raise PermissionError(
                    f"source {name!r} has status {entry['status']!r}; only 'approved' sources may be used "
                    "(license filter). Update data/registry/datasets.yaml after verifying provenance."
                )
            revision = src.get("revision") or _resolve_revision(entry["hf_id"])
            sources_manifest.append({
                "name": name, "hf_id": entry["hf_id"], "revision": revision, "license": entry["license"],
                "attribution_required": entry.get("attribution_required"), "options": src,
            })
            log(f"[{name}] {entry['hf_id']}@{(revision or 'main')[:10]} license={entry['license']}")
            stream = ADAPTERS[name](entry["hf_id"], revision=revision, **src.get("options", {}))
            n_seen = 0
            for rec in itertools.islice(stream, src.get("max_records")):
                n_seen += 1
                issues = filters.quality_issues(rec["prompt"], rec["response"], **f_cfg.get("quality", {}))
                if issues:
                    drops[f"quality:{issues[0]}"] += 1
                    continue
                secrets = filters.find_secrets(rec["prompt"] + "\n" + rec["response"])
                if secrets:
                    drops[f"secret:{secrets[0]}"] += 1
                    continue
                if f_cfg.get("redact_pii", True):
                    rec["prompt"], n1 = filters.redact_pii(rec["prompt"])
                    rec["response"], n2 = filters.redact_pii(rec["response"])
                    pii_redactions += n1 + n2
                ok, why = filters.check_syntax(rec["response"])
                if not ok:
                    drops[f"syntax:{why}"] += 1
                    continue
                if contam is not None and contam.is_contaminated(rec["prompt"] + "\n" + rec["response"]):
                    drops["contamination"] += 1
                    continue
                if dedup.is_duplicate(rec["id"], rec["prompt"], rec["response"]):
                    drops["duplicate"] += 1
                    continue
                rec["difficulty"] = filters.difficulty(rec["prompt"], rec["response"])
                split = split_of(rec["id"], split_cfg["val_frac"], split_cfg["test_frac"])
                writers[split].write(json.dumps(to_chat(rec), ensure_ascii=False) + "\n")
                kept[name] += 1
                by_split[split] += 1
                by_difficulty[rec["difficulty"]] += 1
                if (sum(kept.values()) % 2000) == 0:
                    log(f"  kept {sum(kept.values()):,} (seen {n_seen:,} from {name}) drops={dict(drops)}")
            log(f"[{name}] seen={n_seen:,} kept={kept[name]:,}")
    finally:
        for w in writers.values():
            w.close()

    manifest = {
        "name": cfg["name"],
        "created_unix": int(t0),
        "seconds": round(time.time() - t0, 1),
        "config": cfg,
        "config_hash": config_hash(cfg),
        "sources": sources_manifest,
        "kept_by_source": dict(kept),
        "kept_by_split": dict(by_split),
        "kept_by_difficulty": dict(by_difficulty),
        "dropped": dict(drops),
        "dedup": {"exact": dedup.exact_hits, "near": dedup.near_hits},
        "pii_redactions": pii_redactions,
        "contamination_index": None if contam is None else {"n": contam.n, "sources": contam.sources},
    }
    with open(out_dir / "manifest.json", "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)
    log(f"done: {dict(by_split)} -> {out_dir}")
    return manifest
