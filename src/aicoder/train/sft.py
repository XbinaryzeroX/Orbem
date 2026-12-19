"""Supervised fine-tuning with QLoRA (Transformers + PEFT + TRL + bitsandbytes).

Single-GPU today. The same entry point runs under `accelerate launch` for multi-GPU /
multi-node DDP or FSDP later: nothing here assumes one device except the default
device_map, which is switched off automatically when launched distributed.
"""

from __future__ import annotations

import os
import time
import traceback
from pathlib import Path

import torch
from datasets import load_dataset
from peft import LoraConfig, prepare_model_for_kbit_training
from transformers import EarlyStoppingCallback
from transformers.trainer_utils import get_last_checkpoint
from trl import SFTConfig, SFTTrainer

from aicoder import PROJECT_ROOT
from aicoder.config import freeze_run, set_seed
from aicoder.modeling import cap_vram, load_model, load_tokenizer
from aicoder.monitor import BackgroundSampler, ThermalGuard
from aicoder.train.callbacks import ControlCallback, MetricsCallback, ThermalCallback, write_status

RUNS_ROOT = PROJECT_ROOT / "experiments" / "runs"


def _load_data(dcfg: dict):
    root = PROJECT_ROOT / dcfg["path"]
    ds = load_dataset("json", data_files={"train": str(root / "train.jsonl"), "validation": str(root / "val.jsonl")})
    keep = {"prompt", "completion"}
    ds = ds.remove_columns([c for c in ds["train"].column_names if c not in keep])
    # Per-example chat-template arguments (read by TRL's tokenizer step). For Granite we train in
    # non-thinking mode: our data has no reasoning traces, and only then is the rendered prompt an
    # exact prefix of prompt+completion, which completion-only loss masking relies on.
    tkw = dcfg.get("chat_template_kwargs")
    if tkw:
        ds = ds.map(lambda _: {"chat_template_kwargs": tkw})
    if dcfg.get("max_train_samples"):
        ds["train"] = ds["train"].shuffle(seed=dcfg.get("seed", 0)).select(range(min(dcfg["max_train_samples"], len(ds["train"]))))
    if dcfg.get("max_eval_samples"):
        ds["validation"] = ds["validation"].select(range(min(dcfg["max_eval_samples"], len(ds["validation"]))))
    return ds


def train(cfg: dict, run_name: str | None = None, resume: bool = True, log=print) -> Path:
    run_name = run_name or f"{time.strftime('%Y%m%d-%H%M%S')}_{cfg.get('name', 'sft')}"
    run_dir = RUNS_ROOT / run_name
    is_resume = run_dir.exists() and resume
    status_file = run_dir / "status.json"
    if is_resume and status_file.exists():
        import json

        prev = json.loads(status_file.read_text(encoding="utf-8"))
        if prev.get("state") == "finished" and (run_dir / "adapter").exists():
            log(f"run {run_name} already finished; nothing to resume (use a new --run-name to train again)")
            return run_dir
    freeze_run(run_dir, cfg)
    write_status(run_dir, state="starting", pid=os.getpid(), name=run_name, config_name=cfg.get("name"))
    set_seed(cfg.get("seed", 42))
    if cfg.get("tf32", True):
        torch.backends.cuda.matmul.allow_tf32 = True
        torch.backends.cudnn.allow_tf32 = True

    try:
        mcfg = cfg["model"]
        cap_vram(cfg.get("max_vram_fraction", 0.92))
        tok = load_tokenizer(mcfg["id"], mcfg.get("revision"))
        model = load_model(mcfg, for_training=True)
        targs = dict(cfg["train_args"])
        if mcfg.get("quantization", {}).get("load_in_4bit"):
            model = prepare_model_for_kbit_training(
                model,
                use_gradient_checkpointing=targs.get("gradient_checkpointing", True),
                gradient_checkpointing_kwargs={"use_reentrant": False},
            )
        lcfg = cfg["lora"]
        peft_config = LoraConfig(
            r=lcfg["r"], lora_alpha=lcfg["alpha"], lora_dropout=lcfg.get("dropout", 0.0),
            target_modules=lcfg.get("target_modules", "all-linear"), bias="none", task_type="CAUSAL_LM",
            use_rslora=lcfg.get("use_rslora", False),
        )
        ds = _load_data(cfg["data"])
        log(f"train={len(ds['train']):,} val={len(ds['validation']):,}")

        targs.setdefault("gradient_checkpointing_kwargs", {"use_reentrant": False})
        sft_args = SFTConfig(output_dir=str(run_dir / "checkpoints"), run_name=run_name, seed=cfg.get("seed", 42),
                             report_to="none", **targs)

        guard = ThermalGuard(**cfg.get("thermal", {}))
        callbacks = [MetricsCallback(run_dir), ControlCallback(run_dir), ThermalCallback(guard, run_dir)]
        es = cfg.get("early_stopping")
        if es:
            callbacks.append(EarlyStoppingCallback(early_stopping_patience=es["patience"],
                                                   early_stopping_threshold=es.get("threshold", 0.0)))

        trainer = SFTTrainer(model=model, args=sft_args, train_dataset=ds["train"], eval_dataset=ds["validation"],
                             processing_class=tok, peft_config=peft_config, callbacks=callbacks)
        ex = trainer.train_dataset[0]
        mask = ex.get("completion_mask")
        if mask is None and "labels" in ex:  # TRL 1.19 stores -100 labels for masked tokens
            mask = [int(lbl != -100) for lbl in ex["labels"]]
        if mask is None:
            log("loss-mask check: no mask/labels column found; NOT verified")
        else:
            ids = [t for t, m in zip(ex["input_ids"], mask) if m]
            n_masked = len(ex["input_ids"]) - len(ids)
            log(f"loss-mask check: {n_masked} prompt tokens masked, {len(ids)} trained; "
                f"trained text starts {tok.decode(ids[:24])!r}")
            if not ids or n_masked == 0:
                raise RuntimeError("completion-only masking failed: check chat template / chat_template_kwargs")
        trainable, total = trainer.model.get_nb_trainable_parameters()
        log(f"trainable params: {trainable:,} / {total:,} ({100 * trainable / total:.2f}%)")
        write_status(run_dir, trainable_params=trainable, total_params=total)

        last_ckpt = get_last_checkpoint(str(run_dir / "checkpoints")) if is_resume and (run_dir / "checkpoints").exists() else None
        if last_ckpt:
            log(f"resuming from {last_ckpt}")
        torch.cuda.reset_peak_memory_stats()
        with BackgroundSampler(run_dir / "system.jsonl", interval_s=5) as sampler:
            t0 = time.time()
            result = trainer.train(resume_from_checkpoint=last_ckpt)
            wall = time.time() - t0
        metrics = dict(result.metrics)
        if trainer.eval_dataset is not None:
            metrics.update(trainer.evaluate())
        final_dir = run_dir / "adapter"
        trainer.save_model(str(final_dir))
        tok.save_pretrained(str(final_dir))
        metrics.update(
            wall_seconds=round(wall, 1),
            peak_torch_allocated_gb=round(torch.cuda.max_memory_allocated() / 2**30, 2),
            peak_torch_reserved_gb=round(torch.cuda.max_memory_reserved() / 2**30, 2),
            **{f"peak_nvml_{k}": v for k, v in sampler.peak.items()},
            tokens_seen=trainer.state.num_input_tokens_seen,
            tokens_per_s=round((trainer.state.num_input_tokens_seen or 0) / wall, 1),
            thermal_cooldowns=guard.cooldowns,
        )
        trainer.save_metrics("final", metrics)
        stopped = trainer.state.global_step < trainer.state.max_steps
        write_status(run_dir, state="stopped" if stopped else "finished", final_metrics=metrics, adapter=str(final_dir))
        log(f"done: {metrics}")
        return run_dir
    except BaseException as e:
        write_status(run_dir, state="failed", error=f"{type(e).__name__}: {e}", traceback=traceback.format_exc()[-4000:])
        raise
