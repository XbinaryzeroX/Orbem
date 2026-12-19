"""Inference sidecar for the desktop chat app (app/).

Runs the model exactly the way training/eval/chat.py do (aicoder.modeling.load_model: Granite-4.2-8B
bf16 weights quantized to 4-bit NF4 at load time, optional PEFT adapter, Granite chat template with
enable_thinking=False). It never downloads anything (HF_HUB_OFFLINE=1) and never writes model files.

Protocol: one JSON object per line.
  stdin  (requests):  {"op":"load", "model_path":..., "adapter_path":null|..., "max_vram_fraction":0.92}
                      {"op":"generate", "id":..., "messages":[{"role","content"}...], "max_new_tokens":1024,
                       "temperature":0.0, "top_p":0.95, "context_tokens":8192}
                      {"op":"cancel", "id":...}        handled immediately, even mid-generation
                      {"op":"shutdown"}                 (EOF on stdin also shuts down)
  stdout (events):    ready | loading | loaded | load_error | start | token | replace | done | error
                      ("replace" carries a diffusion model's whole current draft; load with "kind":"diffusion")
Everything else the libraries print goes to stderr, so stdout stays a clean protocol channel.

    python -m aicoder.serve        (started by the Rust app; cwd = project root)
"""

from __future__ import annotations

import os

os.environ.setdefault("HF_HUB_OFFLINE", "1")  # use only files already on disk
os.environ.setdefault("TRANSFORMERS_OFFLINE", "1")

import json
import queue
import sys
import threading
import time
from pathlib import Path

for _s in (sys.stdout, sys.stderr):  # Windows pipes default to cp1252; the model emits any Unicode
    _s.reconfigure(encoding="utf-8", errors="replace")
PROTO = sys.stdout  # the real stdout is reserved for protocol events
sys.stdout = sys.stderr  # stray prints (progress bars, warnings) go to stderr
_write_lock = threading.Lock()


def emit(ev: str, **fields) -> None:
    line = json.dumps({"ev": ev, "t": round(time.time(), 3), **fields}, ensure_ascii=True)  # ASCII-safe on any pipe encoding
    with _write_lock:
        PROTO.write(line + "\n")
        PROTO.flush()


def fit_messages(count_tokens, messages: list[dict], budget: int) -> tuple[list[dict], int]:
    """Drop the oldest turns until the prompt fits in `budget` tokens.
    Always keeps a leading system message and the final message. Returns (messages, n_dropped)."""
    system = [m for m in messages[:1] if m.get("role") == "system"]
    rest = messages[len(system):]
    dropped = 0
    while len(rest) > 1 and count_tokens(system + rest) > budget:
        rest = rest[1:]
        dropped += 1
        # don't start the history with an orphaned assistant turn
        while len(rest) > 1 and rest[0].get("role") == "assistant":
            rest = rest[1:]
            dropped += 1
    return system + rest, dropped


class ThinkSplitter:
    """Separates Granite's reasoning from its answer while streaming.

    With enable_thinking=True the chat template already opens `<think>\\n` in the prompt, so the
    output is `reasoning </think> answer`. `<think>`/`</think>` are ordinary tokens (they survive
    skip_special_tokens). A tag split across stream chunks is held back until it's complete.
    Yields ("think", text) and ("answer", text) pieces."""

    END = "</think>"

    def __init__(self, thinking: bool) -> None:
        self.in_think = thinking
        self.pending = ""
        self.answer_started = False
        self.lead = ""  # start of the answer, held back while it could still be an empty <think></think>

    def _answer(self, text: str):
        if not self.answer_started:
            # With thinking off Granite sometimes writes an empty "<think></think>" itself before the
            # answer; drop it (otherwise it shows in the chat and breaks a code fence right after it).
            self.lead += text
            s = self.lead.lstrip()
            if "<think>".startswith(s) or (s.startswith("<think>") and "</think>" not in s and len(s) < 64):
                return []
            if s.startswith("<think>") and "</think>" in s and not s[7:s.index("</think>")].strip():
                s = s[s.index("</think>") + len("</think>"):]
            text, self.lead = s.lstrip("\n"), ""  # the template puts newlines after </think>
            if not text:
                return []
            self.answer_started = True
        return [("answer", text)]

    def feed(self, text: str):
        if not self.in_think:
            return self._answer(text)
        self.pending += text
        out = []
        i = self.pending.find(self.END)
        if i >= 0:
            if self.pending[:i]:
                out.append(("think", self.pending[:i]))
            rest = self.pending[i + len(self.END):]
            self.pending = ""
            self.in_think = False
            out += self._answer(rest)
            return out
        # keep back a possible partial "</think>" at the end
        keep = 0
        for k in range(1, len(self.END)):
            if self.pending.endswith(self.END[:k]):
                keep = k
        emit_part, self.pending = self.pending[: len(self.pending) - keep], self.pending[len(self.pending) - keep:]
        if emit_part:
            out.append(("think", emit_part))
        return out

    def flush(self):
        out = [("think", self.pending)] if self.pending else []
        if self.lead.strip():
            out.append(("answer", self.lead.lstrip()))
        self.pending = self.lead = ""
        return out


class Server:
    def __init__(self) -> None:
        self.model = None
        self.tok = None
        self.info: dict = {}
        self.kind = "autoregressive"  # or "diffusion"
        self.cancel_flags: dict[str, threading.Event] = {}
        self.jobs: "queue.Queue[dict]" = queue.Queue()

    # ---- stdin reader (own thread, so cancel works while generating) ----
    def read_stdin(self) -> None:
        # raw byte lines: a reconfigured/iterated text stdin on Windows can hold lines back until more input
        # arrives, which delays requests (and Stop) indefinitely
        stdin = sys.stdin.buffer
        while True:
            b = stdin.readline()
            if not b:
                break
            raw = b.decode("utf-8", errors="replace").strip()
            if not raw:
                continue
            try:
                req = json.loads(raw)
            except json.JSONDecodeError as e:
                emit("error", id=None, error=f"bad request JSON: {e}")
                continue
            if req.get("op") == "cancel":
                flag = self.cancel_flags.get(req.get("id"))
                if flag is not None:
                    flag.set()
                continue
            if req.get("op") == "generate":
                # registered before queueing, so a Stop that arrives before generation starts still counts
                self.cancel_flags.setdefault(req.get("id"), threading.Event())
            self.jobs.put(req)
        # stdin closed: the app exited or crashed. Stop any running generation so we release the GPU now.
        for flag in list(self.cancel_flags.values()):
            flag.set()
        self.jobs.put({"op": "shutdown"})

    # ---- model ----
    def load(self, req: dict) -> None:
        import torch

        import aicoder  # noqa: F401  (env: caches inside the project, hub kernels disabled)
        from aicoder.modeling import cap_vram, load_model, load_tokenizer

        model_path = req.get("model_path")
        adapter = req.get("adapter_path") or None
        emit("loading", model_path=model_path, adapter_path=adapter)
        t0 = time.time()
        self.model = self.tok = None
        try:
            if not model_path or not Path(model_path).is_dir():
                raise FileNotFoundError(f"model folder not found: {model_path}")
            if not (Path(model_path) / "config.json").exists():
                raise FileNotFoundError(f"no config.json in {model_path}: not a model folder")
            if adapter and not (Path(adapter) / "adapter_config.json").exists():
                raise FileNotFoundError(f"no adapter_config.json in {adapter}")
            if not torch.cuda.is_available():
                raise RuntimeError("CUDA is not available to PyTorch. The 4-bit (bitsandbytes NF4) path "
                                   "this model uses needs an NVIDIA GPU.")
            cap_vram(req.get("max_vram_fraction", 0.92))
            self.kind = req.get("kind") or "autoregressive"
            if self.kind == "diffusion":  # Dream 7B / DiffuCoder 7B (see aicoder.diffusion)
                from aicoder import diffusion

                self.model, self.tok = diffusion.load(model_path)
            else:
                cfg = {
                    "id": model_path,
                    "dtype": "bfloat16",
                    "attn_implementation": "sdpa",
                    "quantization": {"load_in_4bit": True, "quant_type": "nf4", "double_quant": True,
                                     "compute_dtype": "bfloat16"},
                }
                self.tok = load_tokenizer(model_path)
                self.model = load_model(cfg, adapter=adapter)
        except Exception as e:  # report clearly; the app shows it in the status indicator
            self.model = self.tok = None
            emit("load_error", error=f"{type(e).__name__}: {e}")
            return

        devmap = getattr(self.model, "hf_device_map", None) or {}
        places = sorted({str(v) for v in devmap.values()}) or [str(self.model.device)]
        on_gpu = all(p not in ("cpu", "disk") for p in places)
        self.info = {
            "model": Path(model_path).name if "snapshots" not in model_path else
            Path(model_path).parents[1].name.replace("models--", "").replace("--", "/"),
            "model_path": model_path,
            "adapter_path": adapter,
            "device": f"cuda:0 ({torch.cuda.get_device_name(0)})" if on_gpu else "mixed: " + ", ".join(places),
            "placement": places,
            "quantization": "4-bit NF4 (bitsandbytes), bf16 compute",
            "vram_allocated_gb": round(torch.cuda.memory_allocated(0) / 2**30, 2),
            "vram_total_gb": round(torch.cuda.get_device_properties(0).total_memory / 2**30, 2),
            "load_seconds": round(time.time() - t0, 1),
            "torch": torch.__version__,
            "chat_template": "ChatML (diffusion: whole reply refined in steps)" if self.kind == "diffusion"
            else "model's own (tokenizer.chat_template), enable_thinking=False",
            "eos_token": self.tok.eos_token,
        }
        emit("loaded", **self.info)

    def generate(self, req: dict) -> None:
        import torch
        from transformers import StoppingCriteria, StoppingCriteriaList, TextIteratorStreamer

        gid = req.get("id")
        if self.model is None:
            emit("error", id=gid, error="model is not loaded")
            return
        if self.kind == "diffusion":
            return self.generate_diffusion(req)
        flag = self.cancel_flags.setdefault(gid, threading.Event())
        try:
            max_new = int(req.get("max_new_tokens", 1024))
            ctx = int(req.get("context_tokens", 8192))
            temp = float(req.get("temperature", 0.0))
            thinking = bool(req.get("enable_thinking", False))
            tmpl = dict(add_generation_prompt=True, enable_thinking=thinking)

            def count(msgs):
                return len(self.tok.apply_chat_template(msgs, tokenize=True, return_dict=True, **tmpl)["input_ids"])

            budget = max(256, ctx - max_new)
            msgs, dropped = fit_messages(count, req["messages"], budget)
            enc = self.tok.apply_chat_template(msgs, return_tensors="pt", return_dict=True, **tmpl).to(self.model.device)
            n_prompt = int(enc["input_ids"].shape[1])
            if n_prompt > budget:
                emit("error", id=gid, error=f"message is too long: {n_prompt} tokens, context budget is {budget} "
                                            f"(context {ctx} − max output {max_new})")
                return

            class Cancel(StoppingCriteria):
                def __call__(self, input_ids, scores, **kw):
                    return flag.is_set()

            streamer = TextIteratorStreamer(self.tok, skip_prompt=True, skip_special_tokens=True)
            gen_kwargs = dict(**enc, max_new_tokens=max_new, streamer=streamer,
                              stopping_criteria=StoppingCriteriaList([Cancel()]),
                              pad_token_id=self.tok.pad_token_id, eos_token_id=self.model.generation_config.eos_token_id)
            if temp > 0:
                gen_kwargs.update(do_sample=True, temperature=temp, top_p=float(req.get("top_p", 0.95)))
            else:
                gen_kwargs.update(do_sample=False, temperature=None, top_p=None)

            result: dict = {}

            def run():
                try:
                    with torch.inference_mode():
                        result["out"] = self.model.generate(**gen_kwargs)
                except Exception as e:  # noqa: BLE001
                    result["err"] = e
                    streamer.end()

            emit("start", id=gid, prompt_tokens=n_prompt, dropped_messages=dropped, device=self.info.get("device"),
                 thinking=thinking)
            t0 = time.time()
            th = threading.Thread(target=run, daemon=True)
            th.start()
            first = None
            split = ThinkSplitter(thinking)
            for piece in streamer:
                if piece:
                    first = first or time.time()
                    for kind, text in split.feed(piece):
                        emit("think" if kind == "think" else "token", id=gid, text=text)
            for kind, text in split.flush():
                emit("think" if kind == "think" else "token", id=gid, text=text)
            th.join()
            if "err" in result:
                e = result["err"]
                hint = " (out of GPU memory: lower context size or max output tokens)" if "out of memory" in str(e).lower() else ""
                emit("error", id=gid, error=f"{type(e).__name__}: {e}{hint}")
                return
            n_new = int(result["out"].shape[1]) - n_prompt
            secs = time.time() - t0
            if flag.is_set():
                reason = "cancelled"
            elif n_new >= max_new:
                reason = "length"
            else:
                reason = "eos"
            emit("done", id=gid, reason=reason, tokens=n_new, seconds=round(secs, 2),
                 ttft_s=round((first or time.time()) - t0, 3),
                 tok_s=round(n_new / max(secs, 1e-6), 1), prompt_tokens=n_prompt, dropped_messages=dropped)
        except Exception as e:  # noqa: BLE001
            emit("error", id=gid, error=f"{type(e).__name__}: {e}")
        finally:
            flag.set()  # if we left early (error while streaming), make sure the GPU thread stops too
            self.cancel_flags.pop(gid, None)

    # longest reply for a diffusion model: every step re-reads the whole reply, so time grows with length²
    DIFFUSION_MAX_TOKENS = 384  # one step per token is needed for good answers; ~0.3 s a step on a 3060

    def generate_diffusion(self, req: dict) -> None:
        """A diffusion reply: the whole draft is sent ("replace" events) as it sharpens, then "done"."""
        from aicoder import diffusion

        gid = req.get("id")
        flag = self.cancel_flags.setdefault(gid, threading.Event())
        try:
            max_new = max(16, min(int(req.get("max_new_tokens", 512)), self.DIFFUSION_MAX_TOKENS))
            ctx = int(req.get("context_tokens", 8192))
            budget = max(256, ctx - max_new)

            def count(msgs):
                return len(self.tok(diffusion.chatml(msgs)).input_ids)

            msgs, dropped = fit_messages(count, req["messages"], budget)
            emit("start", id=gid, prompt_tokens=count(msgs), dropped_messages=dropped, device=self.info.get("device"),
                 thinking=False)
            t0 = time.time()
            first: list = [None]

            def on_draft(text: str) -> None:
                first[0] = first[0] or time.time()
                emit("replace", id=gid, text=text)

            r = diffusion.generate(self.model, self.tok, msgs, max_new_tokens=max_new,
                                   temperature=float(req.get("temperature", 0.0)), top_p=float(req.get("top_p", 0.95)),
                                   cancelled=flag.is_set, on_draft=on_draft)
            emit("replace", id=gid, text=r["text"])
            secs = time.time() - t0
            emit("done", id=gid, reason=r["reason"], tokens=r["tokens"], seconds=round(secs, 2),
                 ttft_s=round((first[0] or time.time()) - t0, 3), tok_s=round(r["tokens"] / max(secs, 1e-6), 1),
                 prompt_tokens=r["prompt_tokens"], dropped_messages=dropped)
        except Exception as e:  # noqa: BLE001
            hint = " (out of GPU memory: lower context size or max output tokens)" if "out of memory" in str(e).lower() else ""
            emit("error", id=gid, error=f"{type(e).__name__}: {e}{hint}")
        finally:
            flag.set()
            self.cancel_flags.pop(gid, None)

    def serve(self) -> None:
        # Import the heavy libraries BEFORE the stdin reader thread starts. On Windows, while one thread
        # sits in a blocking read on the stdin pipe, other calls that inspect that handle (some libraries
        # do during import) block until the next input line arrives, which stalled loads by ~45 s.
        import torch  # noqa: F401
        import transformers  # noqa: F401
        import peft  # noqa: F401

        import aicoder  # noqa: F401
        import aicoder.modeling  # noqa: F401

        threading.Thread(target=self.read_stdin, daemon=True).start()
        emit("ready", pid=os.getpid(), python=sys.version.split()[0])
        while True:
            req = self.jobs.get()
            op = req.get("op")
            if op == "shutdown":
                break
            if op == "generate":
                self.generate(req)
            elif op == "load":
                self.load(req)
            elif op == "status":
                emit("status", loaded=self.model is not None, **self.info)
            else:
                emit("error", id=req.get("id"), error=f"unknown op: {op}")


if __name__ == "__main__":
    Server().serve()
