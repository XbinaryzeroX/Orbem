"""One self-training round for Granite within a time budget:
prepare problems -> generate k answers each (llama.cpp) -> verify with tests -> build data ->
QLoRA SFT on verified answers -> evaluate on HumanEval+/MBPP+ -> compare with the baseline.

    python scripts/self_train.py --name rft-v1 --hours 8
Re-running with the same --name resumes from the last finished stage.
"""

import argparse
import json
import time
from pathlib import Path

import aicoder  # noqa: F401
from aicoder import PROJECT_ROOT
from aicoder import selftrain as st

EVAL_MIN = 70        # full HumanEval+ / MBPP+ eval, measured ~61 min + model load
TRAIN_TOK_S = 195    # measured QLoRA throughput on the RTX 3060 (pilot-short: 199 tok/s)

ap = argparse.ArgumentParser()
ap.add_argument("--name", default="rft-v1")
ap.add_argument("--hours", type=float, default=8.0)
ap.add_argument("--gen-hours", type=float, default=5.25, help="time for generating answers")
ap.add_argument("--max-tokens", type=int, default=1280, help="answer length limit while generating")
ap.add_argument("--problems", type=int, default=6000)
ap.add_argument("--k", type=int, default=4, help="answers per problem")
ap.add_argument("--gguf", default=str(PROJECT_ROOT / ".cache" / "gguf" / "granite-4.2-8b-Q6_K.gguf"))
ap.add_argument("--config", default="configs/train/rft_v1.yaml")
ap.add_argument("--skip-eval", action="store_true")
a = ap.parse_args()

t_start = time.time()
end = t_start + a.hours * 3600
work = PROJECT_ROOT / "data" / "selftrain" / a.name
data_dir = PROJECT_ROOT / "data" / "processed" / a.name
work.mkdir(parents=True, exist_ok=True)
logf = open(PROJECT_ROOT / "experiments" / f"selftrain-{a.name}.log", "a", encoding="utf-8")


def log(msg):
    line = f"[{time.strftime('%H:%M:%S')}] {msg}"
    print(line, flush=True)
    logf.write(line + "\n")
    logf.flush()


log(f"=== self-training round {a.name}: budget {a.hours} h, until {time.strftime('%H:%M', time.localtime(end))} ===")
st.prepare(work, a.problems, log=log)
st.generate(work, Path(a.gguf), a.k, deadline=t_start + a.gen_hours * 3600, max_tokens=a.max_tokens, log=log)
st.verify(work, log=log)
stats = st.build(work, data_dir, log=log)

# fit training into what's left of the budget (minus the evaluation)
from aicoder.config import load_config  # noqa: E402

rows = [json.loads(l) for l in open(data_dir / "train.jsonl", encoding="utf-8")]
avg_tok = sum(len(r["prompt"][0]["content"]) + len(r["completion"][0]["content"]) for r in rows) / max(len(rows), 1) / 3.3 + 40
left_s = end - time.time() - (0 if a.skip_eval else EVAL_MIN * 60) - 10 * 60
max_samples = int(max(0, left_s) * TRAIN_TOK_S / avg_tok)
cfg = load_config(a.config)
cfg["data"]["path"] = str(data_dir.relative_to(PROJECT_ROOT)).replace("\\", "/")
if max_samples < len(rows):
    cfg["data"]["max_train_samples"] = max_samples
log(f"train: {len(rows)} verified examples (~{avg_tok:.0f} tokens each); time left allows {max_samples}; "
    f"training on {min(max_samples, len(rows))}")
if min(max_samples, len(rows)) < 200:
    log("train: too little time or data left for a meaningful run; stopping here")
    raise SystemExit(1)

from aicoder.train.sft import train  # noqa: E402

run_dir = train(cfg, run_name=f"{a.name}", resume=True, log=log)
log(f"train: adapter at {run_dir / 'adapter'}")

if not a.skip_eval:
    # Score in a fresh process: the trained model still holds GPU memory in this one,
    # and loading a second copy here ran out of VRAM (rft-v1, 2026-12-09).
    import subprocess
    import sys

    log("eval: scoring the adapter in a separate process")
    rc = subprocess.call([sys.executable, str(PROJECT_ROOT / "scripts" / "evaluate.py"),
                          str(PROJECT_ROOT / "configs" / "eval" / "baseline.yaml"),
                          "--adapter", str(run_dir / "adapter")], cwd=PROJECT_ROOT)
    log(f"eval: finished with exit code {rc}; results are in experiments/evals")
log(f"=== done in {(time.time() - t_start) / 3600:.2f} h ===")
