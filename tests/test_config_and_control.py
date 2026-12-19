import json

import pytest

from aicoder.config import config_hash, deep_merge, load_config
from aicoder.train.callbacks import _read_command, send_command, write_status


def test_deep_merge():
    assert deep_merge({"a": {"b": 1, "c": 2}}, {"a": {"c": 3}, "d": 4}) == {"a": {"b": 1, "c": 3}, "d": 4}


def test_config_inheritance():
    cfg = load_config("configs/train/smoke.yaml")
    assert cfg["model"]["id"] == "ibm-granite/granite-4.2-8b"       # from model yaml (2 levels up)
    assert cfg["lora"]["r"] == 16                                  # from qlora_base
    assert cfg["train_args"]["max_steps"] == 30                    # smoke override
    assert cfg["train_args"]["gradient_accumulation_steps"] == 16  # inherited inside a merged dict
    assert cfg["early_stopping"] is None
    assert config_hash(cfg) == config_hash(load_config("configs/train/smoke.yaml"))


def test_control_roundtrip(tmp_path):
    send_command(tmp_path, "pause")
    assert _read_command(tmp_path) == "pause"
    assert _read_command(tmp_path) is None  # consumed
    with pytest.raises(ValueError):
        send_command(tmp_path, "rm -rf")


def test_status_merge(tmp_path):
    write_status(tmp_path, state="running", step=1)
    write_status(tmp_path, step=2)
    s = json.loads((tmp_path / "status.json").read_text())
    assert s["state"] == "running" and s["step"] == 2


def test_cli_overrides():
    import importlib.util

    spec = importlib.util.spec_from_file_location("train_cli", "scripts/train.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    o = mod.parse_overrides(["train_args.max_steps=10", "lora.r=8", "train_args.learning_rate=2e-4", "x=true"])
    assert o == {"train_args": {"max_steps": 10, "learning_rate": 2e-4}, "lora": {"r": 8}, "x": True}
    cfg = load_config("configs/train/smoke.yaml", overrides=o)
    assert cfg["train_args"]["max_steps"] == 10 and cfg["train_args"]["gradient_accumulation_steps"] == 16
