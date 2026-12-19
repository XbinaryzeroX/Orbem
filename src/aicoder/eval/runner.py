"""Evaluation runner: generate -> execute in sandbox -> score -> record.

Writes experiments/evals/<run>/{summary.json, samples.jsonl, system.jsonl} and appends
the summary to experiments/evals/index.jsonl (read by the dashboard and compare tool).
"""

from __future__ import annotations

import json
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import torch

from aicoder import PROJECT_ROOT
from aicoder.config import environment_info, set_seed
from aicoder.eval import codegen
from aicoder.modeling import cap_vram, load_model, load_tokenizer, model_tag
from aicoder.monitor import BackgroundSampler, ThermalGuard
from aicoder.sandbox import run_python

EVAL_ROOT = PROJECT_ROOT / "experiments" / "evals"


def _chat_inputs(tok, prompts: list[str], gen_cfg: dict):
    texts = [
        tok.apply_chat_template(
            [{"role": "user", "content": p}], tokenize=False, add_generation_prompt=True,
            **gen_cfg.get("chat_template_kwargs", {}),
        )
        for p in prompts
    ]
    tok.padding_side = "left"
    return tok(texts, return_tensors="pt", padding=True, add_special_tokens=False)


@torch.inference_mode()
def generate(model, tok, prompts: list[str], gen_cfg: dict, log=print) -> tuple[list[str], int]:
    """Greedy batch generation. On CUDA OOM the batch is split in half and retried, so a
    long-output batch degrades speed instead of crashing or spilling into system RAM."""
    try:
        enc = _chat_inputs(tok, prompts, gen_cfg).to(model.device)
        out = model.generate(
            **enc,
            max_new_tokens=gen_cfg.get("max_new_tokens", 768),
            do_sample=False,
            pad_token_id=tok.pad_token_id,
        )
    except torch.OutOfMemoryError:
        if len(prompts) == 1:
            raise
        torch.cuda.empty_cache()
        half = len(prompts) // 2
        log(f"  OOM at batch {len(prompts)}; splitting")
        a, na = generate(model, tok, prompts[:half], gen_cfg, log)
        b, nb = generate(model, tok, prompts[half:], gen_cfg, log)
        return a + b, na + nb
    new = out[:, enc["input_ids"].shape[1]:]
    n_tokens = int((new != tok.pad_token_id).sum())
    texts = tok.batch_decode(new, skip_special_tokens=True)
    del enc, out, new
    return texts, n_tokens


@torch.inference_mode()
def measure_latency(model, tok, gen_cfg: dict, n_new: int = 256) -> dict:
    """Single-stream time-to-first-token and decode speed on a fixed prompt."""
    prompt = "Write a Python function that returns the n-th Fibonacci number iteratively, with a docstring and tests."
    enc = _chat_inputs(tok, [prompt], gen_cfg).to(model.device)
    common = dict(do_sample=False, pad_token_id=tok.pad_token_id)
    model.generate(**enc, max_new_tokens=8, **common)  # warm-up
    torch.cuda.synchronize()
    t0 = time.perf_counter()
    model.generate(**enc, max_new_tokens=1, **common)
    torch.cuda.synchronize()
    ttft = time.perf_counter() - t0
    t0 = time.perf_counter()
    model.generate(**enc, max_new_tokens=n_new, min_new_tokens=n_new, **common)
    torch.cuda.synchronize()
    total = time.perf_counter() - t0
    return {
        "ttft_s": round(ttft, 3),
        "decode_tokens_per_s": round((n_new - 1) / max(total - ttft, 1e-6), 2),
        "prompt_tokens": int(enc["input_ids"].shape[1]),
    }


def run_eval(cfg: dict, adapter: str | None = None, limit: int | None = None, log=print) -> dict:
    set_seed(cfg.get("seed", 0))
    mcfg, gcfg, scfg = cfg["model"], cfg.get("generation", {}), cfg.get("sandbox", {})
    tag = model_tag(mcfg, adapter)
    run_dir = EVAL_ROOT / f"{time.strftime('%Y%m%d-%H%M%S')}_{tag.replace('/', '_').replace('+', '_')}"
    run_dir.mkdir(parents=True, exist_ok=True)
    guard = ThermalGuard(**cfg.get("thermal", {}))

    cap_vram(cfg.get("max_vram_fraction", 0.88))
    torch.cuda.reset_peak_memory_stats()
    t_load = time.perf_counter()
    tok = load_tokenizer(mcfg["id"], mcfg.get("revision"))
    model = load_model(mcfg, adapter=adapter)
    load_s = time.perf_counter() - t_load
    log(f"loaded {tag} in {load_s:.0f}s; VRAM allocated {torch.cuda.memory_allocated() / 2**30:.2f} GiB")

    summary: dict = {
        "run": run_dir.name, "model": tag, "base_model": mcfg["id"], "adapter": adapter,
        "config": cfg, "environment": environment_info(), "load_seconds": round(load_s, 1),
        "benchmarks": {}, "limit": limit,
    }
    with BackgroundSampler(run_dir / "system.jsonl", interval_s=2) as sampler, \
            open(run_dir / "samples.jsonl", "w", encoding="utf-8") as samples_f, \
            ThreadPoolExecutor(max_workers=scfg.get("workers", 4)) as pool:
        summary["latency"] = measure_latency(model, tok, gcfg)
        log(f"latency: {summary['latency']}")
        for bench in cfg["benchmarks"]:
            tasks = codegen.BENCHMARKS[bench]()
            if limit:
                tasks = tasks[:limit]
            bs = gcfg.get("batch_size", 8)
            passed = errors = timeouts = syntax_ok = gen_tokens = 0
            gen_s = 0.0
            futures = []
            for i in range(0, len(tasks), bs):
                guard.check(log)
                batch = tasks[i : i + bs]
                t0 = time.perf_counter()
                outs, ntok = generate(model, tok, [t.instruction for t in batch], gcfg, log)
                gen_s += time.perf_counter() - t0
                gen_tokens += ntok
                for t, o in zip(batch, outs):
                    sol = codegen.extract_solution(o, t.entry_point)
                    prog = codegen.build_program(t, sol)
                    futures.append((t, o, sol, pool.submit(
                        run_python, prog, scfg.get("timeout_s", 20), scfg.get("mem_mb", 2048))))
                log(f"  {bench}: generated {min(i + bs, len(tasks))}/{len(tasks)}  ({gen_tokens / max(gen_s, 1e-6):.1f} tok/s batched)")
            for t, o, sol, fut in futures:
                r = fut.result()
                passed += r.passed
                timeouts += r.status == "timeout"
                errors += r.status == "error"
                try:
                    compile(sol, "<solution>", "exec")
                    syntax_ok += 1
                except (SyntaxError, ValueError):
                    pass
                samples_f.write(json.dumps({
                    "benchmark": bench, "task_id": t.task_id, "status": r.status, "passed": r.passed,
                    "raw_output": o, "solution": sol, "stderr_tail": r.stderr[-800:], "exec_seconds": round(r.seconds, 2),
                }) + "\n")
            n = len(tasks)
            summary["benchmarks"][bench] = {
                "n_tasks": n,
                "pass@1": round(passed / n, 4),
                "passed": passed,
                "syntax_valid_rate": round(syntax_ok / n, 4),
                "timeouts": timeouts,
                "sandbox_errors": errors,
                "generated_tokens": gen_tokens,
                "batched_tokens_per_s": round(gen_tokens / max(gen_s, 1e-6), 1),
                "generation_seconds": round(gen_s, 1),
            }
            log(f"{bench}: pass@1 = {passed}/{n} = {passed / n:.1%}")
        summary["peak"] = {
            "torch_max_allocated_gb": round(torch.cuda.max_memory_allocated() / 2**30, 2),
            "torch_max_reserved_gb": round(torch.cuda.max_memory_reserved() / 2**30, 2),
            **{f"nvml_{k}": v for k, v in sampler.peak.items()},
        }
    summary["thermal_cooldowns"] = guard.cooldowns
    with open(run_dir / "summary.json", "w", encoding="utf-8") as f:
        json.dump(summary, f, indent=2)
    with open(EVAL_ROOT / "index.jsonl", "a", encoding="utf-8") as f:
        f.write(json.dumps({k: summary[k] for k in ("run", "model", "adapter", "limit", "benchmarks", "latency", "peak")}) + "\n")
    log(f"results -> {run_dir}")
    return summary
