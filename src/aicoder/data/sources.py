"""Source adapters: each turns one upstream dataset into unified records.

Unified record:
    {"id": str, "source": str, "lang": str, "prompt": str, "response": str,
     "tests": str | None, "meta": {...}}

Adding a dataset = registering it in data/registry/datasets.yaml + one adapter here.
"""

from __future__ import annotations

from typing import Callable, Iterator

from datasets import load_dataset

ADAPTERS: dict[str, Callable[..., Iterator[dict]]] = {}


def adapter(name: str):
    def deco(fn):
        ADAPTERS[name] = fn
        return fn

    return deco


@adapter("self_oss_instruct_sc2")
def self_oss_instruct(hf_id: str, revision: str | None = None, **_) -> Iterator[dict]:
    ds = load_dataset(hf_id, split="train", revision=revision, streaming=True)
    for row in ds:
        yield {
            "id": f"sc2oss-{row['id']}",
            "source": "self_oss_instruct_sc2",
            "lang": "python",
            "prompt": row["instruction"].strip(),
            "response": row["response"].strip(),
            "tests": None,  # already execution-filtered upstream
            "meta": {"concepts": row.get("concepts")},
        }


_COMMIT_LANG_FENCE = {"c++": "cpp", "shell": "bash", "powershell": "powershell"}


@adapter("commitpackft")
def commitpackft(hf_id: str, revision: str | None = None, languages: list[str] | None = None,
                 max_file_chars: int = 6000, max_per_language: int | None = None, **_) -> Iterator[dict]:
    """Turn a commit into an edit task: (file, commit message) -> updated file."""
    for lang in languages or ["python"]:
        n_lang = 0
        files = f"hf://datasets/{hf_id}@{revision or 'main'}/data/{lang}/data.jsonl"
        ds = load_dataset("json", data_files=files, split="train", streaming=True)
        fence = _COMMIT_LANG_FENCE.get(lang, lang)
        for row in ds:
            old, new = row.get("old_contents") or "", row.get("new_contents") or ""
            if not old or old == new or len(old) > max_file_chars or len(new) > max_file_chars:
                continue
            msg = (row.get("message") or row.get("subject") or "").strip()
            if len(msg) < 12:  # "fix", "wip" etc. carry no instruction
                continue
            if max_per_language is not None and n_lang >= max_per_language:
                break
            n_lang += 1
            prompt = (
                f"Here is the file `{row['new_file']}`:\n\n```{fence}\n{old}\n```\n\n"
                f"Make the following change: {msg}\n\nReturn the complete updated file."
            )
            yield {
                "id": f"commitpackft-{row['commit']}-{row['new_file']}",
                "source": "commitpackft",
                "lang": lang,
                "prompt": prompt,
                "response": f"```{fence}\n{new}\n```",
                "tests": None,
                "meta": {"repos": row.get("repos"), "license": row.get("license"), "commit": row["commit"]},
            }


@adapter("opencodeinstruct")
def opencodeinstruct(hf_id: str, revision: str | None = None, min_test_score: float = 1.0, **_) -> Iterator[dict]:
    ds = load_dataset(hf_id, split="train", revision=revision, streaming=True)
    for row in ds:
        try:
            score = float(row.get("average_test_score") or 0)
        except ValueError:
            score = 0.0
        if score < min_test_score:
            continue
        yield {
            "id": f"oci-{row['id']}",
            "source": "opencodeinstruct",
            "lang": "python",
            "prompt": row["input"].strip(),
            "response": row["output"].strip(),
            "tests": row.get("unit_tests"),
            "meta": {"domain": row.get("domain"), "avg_test_score": score},
        }
