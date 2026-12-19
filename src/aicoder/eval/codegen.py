"""Functional-correctness benchmarks (HumanEval+, MBPP+) with sandboxed execution.

Scoring is pass@1 with greedy decoding: one sample per task, a task passes only if
its program (model code + the benchmark's official base+plus tests) exits cleanly.
Nothing here is estimated or extrapolated: if a task is not run it is not counted.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

from datasets import load_dataset

from aicoder.data.filters import extract_code_blocks


@dataclass
class Task:
    task_id: str
    benchmark: str
    instruction: str
    entry_point: str
    harness: str  # code appended after the model's solution
    preamble: str = ""  # imports from the original prompt


def _imports_header(prompt: str) -> str:
    lines = []
    for ln in prompt.splitlines():
        if ln.startswith(("def ", "class ", "@")):
            break
        if ln.startswith(("import ", "from ")):
            lines.append(ln)
    return "\n".join(lines)


def load_humaneval_plus(revision: str | None = None) -> list[Task]:
    ds = load_dataset("evalplus/humanevalplus", split="test", revision=revision)
    tasks = []
    for r in ds:
        instr = (
            "Complete the following Python function. Return the complete function, including its signature "
            "and any imports it needs, in a single ```python code block.\n\n"
            f"```python\n{r['prompt'].strip()}\n```"
        )
        tasks.append(Task(r["task_id"], "humaneval+", instr, r["entry_point"],
                          f"\n\n{r['test']}\n\ncheck({r['entry_point']})\n", _imports_header(r["prompt"])))
    return tasks


def load_mbpp_plus(revision: str | None = None) -> list[Task]:
    ds = load_dataset("evalplus/mbppplus", split="test", revision=revision)
    tasks = []
    for r in ds:
        m = re.search(r"def\s+(\w+)\s*\(", r["code"])
        entry = m.group(1) if m else ""
        instr = (
            f"{r['prompt'].strip()}\nYour code should pass this test:\n{r['test_list'][0]}\n"
            "Write the solution in Python in a single ```python code block."
        )
        imports = "\n".join(r.get("test_imports") or [])
        tasks.append(Task(f"Mbpp/{r['task_id']}", "mbpp+", instr, entry, f"\n\n{r['test']}\n", imports))
    return tasks


BENCHMARKS = {"humaneval+": load_humaneval_plus, "mbpp+": load_mbpp_plus}


def extract_solution(text: str, entry_point: str) -> str:
    """Pick the code block that defines the entry point; fall back to the first python block / raw text."""
    text = re.sub(r"<think>.*?</think>", "", text, flags=re.S)
    blocks = [c for lang, c in extract_code_blocks(text) if lang in ("python", "")]
    for c in blocks:
        if re.search(rf"def\s+{re.escape(entry_point)}\s*\(", c):
            return c
    if blocks:
        return blocks[0]
    return text


def build_program(task: Task, solution: str) -> str:
    return f"{task.preamble}\n{solution}\n{task.harness}"
