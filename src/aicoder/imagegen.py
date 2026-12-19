"""Make images with SDXL-Turbo (local, offline). Used by Orbem's /image command.

Reads one JSON job from stdin:
    {"prompt": str, "negative": str?, "width": int, "height": int, "steps": int, "count": int,
     "seed": int?, "model": path, "out_dir": path}
Writes JSON lines to stdout: {"ev": "loading"}, {"ev": "step", ...}, {"ev": "done", "files": [...]}
or {"ev": "error", "error": str}.

SDXL-Turbo is distilled for 1-4 steps without classifier-free guidance (guidance_scale 0). Model CPU
offload keeps only the part that is working on the GPU, so peak VRAM stays around 5-6 GB.
"""

import json
import os
import sys
import time


def emit(**kw):
    print(json.dumps(kw), flush=True)


def main() -> None:
    job = json.loads(sys.stdin.readline())
    os.environ["HF_HUB_OFFLINE"] = "1"  # never download: the model folder is already on disk
    try:
        import torch
        from diffusers import AutoPipelineForText2Image

        emit(ev="loading")
        t0 = time.time()
        pipe = AutoPipelineForText2Image.from_pretrained(
            job["model"], torch_dtype=torch.float16, variant="fp16", local_files_only=True
        )
        pipe.enable_model_cpu_offload()
        pipe.set_progress_bar_config(disable=True)
        emit(ev="loaded", seconds=round(time.time() - t0, 1))

        width = int(job.get("width", 512)) // 8 * 8
        height = int(job.get("height", 512)) // 8 * 8
        steps = max(1, min(int(job.get("steps", 4)), 8))
        count = max(1, min(int(job.get("count", 1)), 4))
        seed = job.get("seed")
        gen = torch.Generator("cpu").manual_seed(int(seed)) if seed is not None else None
        os.makedirs(job["out_dir"], exist_ok=True)
        files = []
        for i in range(count):
            t1 = time.time()
            image = pipe(
                prompt=job["prompt"],
                negative_prompt=job.get("negative") or None,
                num_inference_steps=steps,
                guidance_scale=0.0,
                width=width,
                height=height,
                generator=gen,
            ).images[0]
            path = os.path.join(job["out_dir"], f"{int(time.time() * 1000)}-{i}.png")
            image.save(path)
            files.append(path)
            emit(ev="image", index=i, path=path, seconds=round(time.time() - t1, 2))
        emit(ev="done", files=files)
    except Exception as e:  # report, don't crash silently
        emit(ev="error", error=f"{type(e).__name__}: {e}")
        sys.exit(1)


if __name__ == "__main__":
    main()
