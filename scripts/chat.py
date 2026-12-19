"""Use the model: one-shot prompt or interactive chat, base model or a trained adapter.

    python scripts/chat.py --prompt "Write a Rust function that reverses a linked list"
    python scripts/chat.py --adapter experiments/runs/<run>/adapter          # interactive
"""

import argparse

import aicoder  # noqa: F401
import torch
from transformers import TextStreamer

from aicoder.config import load_config
from aicoder.modeling import load_model, load_tokenizer

if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", default="configs/model/granite-4.2-8b.yaml")
    ap.add_argument("--adapter", default=None)
    ap.add_argument("--prompt", default=None)
    ap.add_argument("--max-new-tokens", type=int, default=1024)
    ap.add_argument("--think", action="store_true", help="enable Granite's thinking mode")
    a = ap.parse_args()

    mcfg = load_config(a.config)["model"]
    tok = load_tokenizer(mcfg["id"], mcfg.get("revision"))
    model = load_model(mcfg, adapter=a.adapter)
    streamer = TextStreamer(tok, skip_prompt=True, skip_special_tokens=True)
    history = []

    def reply(user: str) -> str:
        history.append({"role": "user", "content": user})
        ids = tok.apply_chat_template(history, add_generation_prompt=True, return_tensors="pt",
                                      return_dict=True, enable_thinking=a.think).to(model.device)
        with torch.inference_mode():
            out = model.generate(**ids, max_new_tokens=a.max_new_tokens, do_sample=False, streamer=streamer,
                                 pad_token_id=tok.pad_token_id)
        text = tok.decode(out[0, ids["input_ids"].shape[1]:], skip_special_tokens=True)
        history.append({"role": "assistant", "content": text})
        return text

    if a.prompt:
        reply(a.prompt)
    else:
        print("Interactive chat. Empty line or Ctrl+C to quit.")
        while True:
            try:
                u = input("\n>>> ").strip()
            except (EOFError, KeyboardInterrupt):
                break
            if not u:
                break
            reply(u)
