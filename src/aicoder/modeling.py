"""Model / tokenizer loading shared by training, evaluation and inference."""

from __future__ import annotations

from pathlib import Path

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer, BitsAndBytesConfig


def bnb_config(q: dict) -> BitsAndBytesConfig | None:
    if not q or not q.get("load_in_4bit", False):
        return None
    return BitsAndBytesConfig(
        load_in_4bit=True,
        bnb_4bit_quant_type=q.get("quant_type", "nf4"),
        bnb_4bit_use_double_quant=q.get("double_quant", True),
        bnb_4bit_compute_dtype=getattr(torch, q.get("compute_dtype", "bfloat16")),
        bnb_4bit_quant_storage=getattr(torch, q.get("quant_storage", "uint8")),
    )


def cap_vram(fraction: float | None) -> None:
    """Cap PyTorch's share of VRAM. On Windows the NVIDIA driver otherwise silently spills
    over-allocations into shared system RAM ("sysmem fallback"), which is 10x+ slower.
    With a cap we get a clean OutOfMemoryError we can handle instead."""
    if fraction and torch.cuda.is_available():
        torch.cuda.set_per_process_memory_fraction(fraction, 0)


def load_tokenizer(model_id: str, revision: str | None = None):
    tok = AutoTokenizer.from_pretrained(model_id, revision=revision)
    if tok.pad_token is None:
        tok.pad_token = tok.eos_token
    return tok


def load_model(model_cfg: dict, adapter: str | Path | None = None, for_training: bool = False):
    """model_cfg keys: id, revision, quantization{...}, attn_implementation, dtype."""
    kwargs = dict(
        revision=model_cfg.get("revision"),
        dtype=getattr(torch, model_cfg.get("dtype", "bfloat16")),
        attn_implementation=model_cfg.get("attn_implementation", "sdpa"),
        device_map={"": 0} if torch.cuda.is_available() else None,
        use_kernels=False,  # never fetch/execute kernel code from the Hub at load time (ADR-0003)
    )
    q = bnb_config(model_cfg.get("quantization", {}))
    if q is not None:
        kwargs["quantization_config"] = q
    model = AutoModelForCausalLM.from_pretrained(model_cfg["id"], **kwargs)
    if adapter:
        from peft import PeftModel

        model = PeftModel.from_pretrained(model, str(adapter), is_trainable=for_training)
    if not for_training:
        model.eval()
    return model


def model_tag(model_cfg: dict, adapter: str | Path | None) -> str:
    base = model_cfg["id"].split("/")[-1]
    q = "4bit" if model_cfg.get("quantization", {}).get("load_in_4bit") else model_cfg.get("dtype", "bf16")
    return f"{base}-{q}" + (f"+{Path(adapter).parent.name}/{Path(adapter).name}" if adapter else "")
