"""Diffusion language models (Dream 7B, Apple's DiffuCoder 7B) for the chat app's inference process.

These don't write one token after another: the reply starts as a block of [mask] tokens and every
step fills in the tokens the model is most sure of, so the whole answer sharpens at once. The app is
sent the full draft after each step ("replace" events) and shows it refining live.

The models' own code (modeling_dream.py, generation_utils.py, tokenizer) is loaded from the local
snapshot with trust_remote_code. It was read before first use on 2026-12-09: it imports only torch and
transformers, makes no network or process calls, and only writes files in the tokenizer's standard
save method, which is never called here. HF_HUB_OFFLINE keeps those pinned files from changing.
Weights are quantized to 4-bit NF4 at load, like Granite, so a 7B model fits in ~5.5 GB of VRAM.
"""

from __future__ import annotations

import sys
import time
from pathlib import Path

SYSTEM = "You are a helpful assistant."
PLACEHOLDER = "░"  # light shade block: a token the model hasn't decided yet
END_TOKENS = ("<|endoftext|>", "<|im_end|>", "<|dlm_pad|>")
# At temperature 0 (greedy) these models fill the reply with end tokens first and return nothing
# (checked 2026-12-09); their model cards sample at 0.2-0.4, so never go below this.
MIN_TEMPERATURE = 0.2


class Cancelled(Exception):
    pass


class Finished(Exception):
    """The reply is complete before the last step (see generate)."""


def chatml(messages: list[dict]) -> str:
    """The ChatML prompt both models were trained on (DiffuCoder's tokenizer ships no chat template)."""
    msgs = list(messages)
    if not msgs or msgs[0].get("role") != "system":
        msgs = [{"role": "system", "content": SYSTEM}] + msgs
    body = "".join(f"<|im_start|>{m['role']}\n{m['content'].strip()}<|im_end|>\n" for m in msgs)
    return body + "<|im_start|>assistant\n"


def _compat_transformers_5() -> None:
    """The Dream code was written for Transformers 4.4x. Transformers 5 dropped the plain ("default")
    rotary-embedding initializer it looks up; put back the same computation Transformers 4 used
    (inv_freq = 1 / base^(2i/dim), no attention scaling) without touching the model's files."""
    from transformers.modeling_rope_utils import ROPE_INIT_FUNCTIONS

    if "default" in ROPE_INIT_FUNCTIONS:
        return

    def default_rope(config=None, device=None, seq_len=None, **kw):
        import torch

        if config is not None:
            base = getattr(config, "rope_theta", None) or (getattr(config, "rope_parameters", None) or {}).get("rope_theta", 10000.0)
            head_dim = getattr(config, "head_dim", None) or config.hidden_size // config.num_attention_heads
            dim = int(head_dim * getattr(config, "partial_rotary_factor", 1.0))
        else:
            base, dim = kw["base"], kw["dim"]
        inv_freq = 1.0 / (base ** (torch.arange(0, dim, 2, dtype=torch.int64).to(device=device, dtype=torch.float) / dim))
        return inv_freq, 1.0

    ROPE_INIT_FUNCTIONS["default"] = default_rope


def load(model_path: str):
    import torch
    from transformers import AutoTokenizer, BitsAndBytesConfig
    from transformers.dynamic_module_utils import get_class_from_dynamic_module

    _compat_transformers_5()
    if not (Path(model_path) / "modeling_dream.py").exists():
        raise FileNotFoundError(f"{model_path} is not a Dream-architecture diffusion model (no modeling_dream.py)")
    q = BitsAndBytesConfig(load_in_4bit=True, bnb_4bit_quant_type="nf4", bnb_4bit_use_double_quant=True,
                           bnb_4bit_compute_dtype=torch.bfloat16)
    tok = AutoTokenizer.from_pretrained(model_path, trust_remote_code=True)
    model_cls = get_class_from_dynamic_module("modeling_dream.DreamModel", model_path)
    # Transformers 5 calls GenerationConfig.validate(user_set_attributes=...); Dream's override predates
    # that. Patch the class this very module uses (loading through model_cls keeps it the same copy).
    gen_cfg = sys.modules[model_cls.__module__].DreamGenerationConfig
    if not getattr(gen_cfg.validate, "_aicoder_compat", False):
        original = gen_cfg.validate

        def validate(self, is_init=False, **_ignored):
            return original(self, is_init=is_init)

        validate._aicoder_compat = True
        gen_cfg.validate = validate
    model = model_cls.from_pretrained(model_path, dtype=torch.bfloat16, quantization_config=q,
                                      device_map={"": 0}).eval()
    # Transformers 5 builds the model on the "meta" device and then fills in what the checkpoint holds.
    # The rotary-embedding frequency table is computed, not stored, so it was left as uninitialized
    # memory (the model then writes nonsense). Recompute it.
    for mod in model.modules():
        if hasattr(mod, "rope_init_fn") and hasattr(mod, "inv_freq"):
            inv_freq, scaling = mod.rope_init_fn(mod.config, mod.inv_freq.device, **getattr(mod, "rope_kwargs", {}))
            mod.register_buffer("inv_freq", inv_freq, persistent=False)
            mod.original_inv_freq = inv_freq
            mod.attention_scaling = scaling
    return model, tok


def end_ids(tok) -> set[int]:
    ids = set()
    for t in END_TOKENS:
        i = tok.convert_tokens_to_ids(t)
        if isinstance(i, int) and i != tok.unk_token_id:
            ids.add(i)
    if tok.eos_token_id is not None:
        ids.add(tok.eos_token_id)
    return ids


def render(tok, ids: list[int], mask_id: int, ends: set[int], final: bool) -> str:
    """Text of a (partial) answer. Undecided tokens show as PLACEHOLDER (long runs shortened), and
    the answer ends at the first end token. The final text has no placeholders."""
    out, run, i = [], [], 0
    while i < len(ids):
        t = ids[i]
        if t in ends:
            break
        if t == mask_id:
            j = i
            while j < len(ids) and ids[j] == mask_id:
                j += 1
            if run:
                out.append(tok.decode(run, skip_special_tokens=True))
                run = []
            if not final:
                n = j - i
                out.append(PLACEHOLDER * n if n <= 24 else PLACEHOLDER * 12 + " … " + PLACEHOLDER * 12)
            i = j
            continue
        run.append(t)
        i += 1
    if run:
        out.append(tok.decode(run, skip_special_tokens=True))
    return "".join(out)


def generate(model, tok, messages: list[dict], *, max_new_tokens: int, temperature: float, top_p: float,
             cancelled, on_draft, draft_every_s: float = 0.25, steps: int | None = None) -> dict:
    """Run one reply. on_draft(text) gets the current draft a few times a second.
    Returns {"text", "tokens", "prompt_tokens", "steps", "reason"}."""
    import torch

    prompt = chatml(messages)
    enc = tok(prompt, return_tensors="pt")
    input_ids = enc.input_ids.to(model.device)
    attn = enc.attention_mask.to(model.device)
    n_prompt = int(input_ids.shape[1])
    # the [mask] token: in the model config (generation_config.json has null and the old code filled it
    # in from the model config on a path Transformers 5 broke), so it's passed explicitly below
    mask_id = getattr(model.config, "mask_token_id", None) or model.generation_config.mask_token_id or tok.mask_token_id
    ends = end_ids(tok)
    steps = steps or max_new_tokens  # default: one token decided per step, the quality setting both model cards use
    last = [0.0]

    ends_t = torch.tensor(sorted(ends), device=model.device)

    def hook(step, x, logits):
        hook.x = x
        if cancelled():
            raise Cancelled()
        # Tokens, once decided, never change. So when every token before the first end token is
        # decided, the reply is final: the remaining steps would only fill positions after the end.
        gen = x[0, n_prompt:]
        is_end = torch.isin(gen, ends_t)
        if step is not None and bool(is_end.any()):
            k = int(is_end.nonzero()[0, 0])
            if not bool((gen[:k] == mask_id).any()):
                raise Finished()
        if step is not None and time.time() - last[0] >= draft_every_s:
            last[0] = time.time()
            on_draft(render(tok, x[0, n_prompt:].tolist(), mask_id, ends, final=False))
        return x

    hook.x = None
    reason = "eos"
    with torch.inference_mode():
        try:
            out = model.diffusion_generate(
                input_ids, generation_config=model.generation_config,  # (the None path breaks on Transformers 5)
                attention_mask=attn, max_new_tokens=max_new_tokens, steps=steps, mask_token_id=mask_id,
                temperature=max(float(temperature), MIN_TEMPERATURE), top_p=top_p, alg="entropy", alg_temp=0.0,
                output_history=False, return_dict_in_generate=True, generation_tokens_hook_func=hook)
            seq = out.sequences[0, n_prompt:].tolist()
        except Finished:
            seq = hook.x[0, n_prompt:].tolist()
        except Cancelled:
            reason = "cancelled"
            seq = hook.x[0, n_prompt:].tolist() if hook.x is not None else []
    text = render(tok, seq, mask_id, ends, final=True).strip()
    n = 0
    for t in seq:
        if t in ends:
            break
        n += 1
    if reason == "eos" and n >= max_new_tokens:
        reason = "length"
    return {"text": text, "tokens": n, "prompt_tokens": n_prompt, "steps": steps, "reason": reason}
