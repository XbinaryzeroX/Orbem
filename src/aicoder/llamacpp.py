"""Run a GGUF model with llama.cpp's llama-server (official ggml-org Windows CUDA build in tools/llama.cpp/bin).

Used for fast *sampling* (many answers in parallel) during self-training data generation. Training and
evaluation still use the Transformers path (aicoder.modeling), so the weights we fine-tune are unchanged.
"""

from __future__ import annotations

import json
import os
import socket
import subprocess
import time
import urllib.error
import urllib.request
from pathlib import Path

from aicoder import PROJECT_ROOT

LLAMA_DIR = PROJECT_ROOT / "tools" / "llama.cpp" / "bin"
SERVER_EXE = LLAMA_DIR / "llama-server.exe"


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class LlamaServer:
    """Context manager: starts llama-server on 127.0.0.1, waits until the model is loaded, stops it on exit."""

    def __init__(self, gguf: Path | str, *, ctx: int = 16384, parallel: int = 8, gpu_layers: int = 999,
                 log_path: Path | None = None, extra: list[str] | None = None):
        self.gguf = Path(gguf)
        self.ctx, self.parallel, self.gpu_layers = ctx, parallel, gpu_layers
        self.port = free_port()
        self.log_path = log_path or (PROJECT_ROOT / "experiments" / "llama-server.log")
        self.extra = extra or []
        self.proc: subprocess.Popen | None = None

    @property
    def base(self) -> str:
        return f"http://127.0.0.1:{self.port}"

    def __enter__(self) -> "LlamaServer":
        if not SERVER_EXE.exists():
            raise FileNotFoundError(f"llama-server not found at {SERVER_EXE}")
        if not self.gguf.exists():
            raise FileNotFoundError(f"model file not found: {self.gguf}")
        self.log_path.parent.mkdir(parents=True, exist_ok=True)
        log = open(self.log_path, "a", encoding="utf-8", errors="replace")
        # gpu_layers=None: let llama.cpp fit as many layers as the GPU holds (models bigger than VRAM)
        gpu = ["--fit", "on"] if self.gpu_layers is None else ["-ngl", str(self.gpu_layers)]
        args = [str(SERVER_EXE), "-m", str(self.gguf), "--host", "127.0.0.1", "--port", str(self.port),
                "-c", str(self.ctx), "-np", str(self.parallel), *gpu,
                "--jinja", "--no-webui", *self.extra]
        flags = 0x0800_0000 if os.name == "nt" else 0  # CREATE_NO_WINDOW
        self.proc = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT, cwd=str(LLAMA_DIR), creationflags=flags)
        deadline = time.time() + 600
        while time.time() < deadline:
            if self.proc.poll() is not None:
                raise RuntimeError(f"llama-server exited with code {self.proc.returncode}; see {self.log_path}")
            try:
                with urllib.request.urlopen(self.base + "/health", timeout=5) as r:
                    if json.loads(r.read()).get("status") == "ok":
                        return self
            except (urllib.error.URLError, ConnectionError, TimeoutError, json.JSONDecodeError):
                pass
            time.sleep(2)
        raise TimeoutError("llama-server did not become ready within 10 minutes")

    def __exit__(self, *exc) -> None:
        if self.proc and self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=20)
            except subprocess.TimeoutExpired:
                self.proc.kill()

    def chat(self, messages: list[dict], *, max_tokens: int = 768, temperature: float = 0.8, top_p: float = 0.95,
             seed: int | None = None, template_kwargs: dict | None = None, timeout: float = 600) -> dict:
        body = {"messages": messages, "max_tokens": max_tokens, "temperature": temperature, "top_p": top_p,
                "stream": False, "cache_prompt": True}
        if seed is not None:
            body["seed"] = seed
        if template_kwargs:
            body["chat_template_kwargs"] = template_kwargs
        req = urllib.request.Request(self.base + "/v1/chat/completions", data=json.dumps(body).encode(),
                                     headers={"Content-Type": "application/json"})
        with urllib.request.urlopen(req, timeout=timeout) as r:
            out = json.loads(r.read())
        ch = out["choices"][0]
        return {"text": ch["message"].get("content") or "", "finish": ch.get("finish_reason"),
                "tokens": out.get("usage", {}).get("completion_tokens", 0)}
