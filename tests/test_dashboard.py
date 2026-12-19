import json

from fastapi.testclient import TestClient

from aicoder.dashboard import app as dash


def _client(tmp_path, monkeypatch):
    monkeypatch.setattr(dash, "RUNS", tmp_path / "runs")
    monkeypatch.setattr(dash, "EVALS", tmp_path / "evals")
    (tmp_path / "runs").mkdir()
    return TestClient(dash.app)


def test_system_and_configs(tmp_path, monkeypatch):
    c = _client(tmp_path, monkeypatch)
    assert "cpu_percent" in c.get("/api/system").json()
    cfgs = c.get("/api/configs").json()
    assert "smoke.yaml" in cfgs and "qlora_base.yaml" not in cfgs


def test_rejects_unknown_config_and_traversal(tmp_path, monkeypatch):
    c = _client(tmp_path, monkeypatch)
    assert c.post("/api/runs/start", json={"config": "../../evil.yaml"}).status_code == 400
    assert c.post("/api/runs/start", json={"config": "smoke.yaml", "run_name": "a;rm"}).status_code == 400
    assert c.get("/api/runs/..%2F..%2Fsecret/metrics").status_code == 404


def test_dead_run_detected_and_control_refused(tmp_path, monkeypatch):
    c = _client(tmp_path, monkeypatch)
    rd = tmp_path / "runs" / "r1"
    rd.mkdir()
    (rd / "status.json").write_text(json.dumps({"state": "running", "pid": 999999999}))
    runs = c.get("/api/runs").json()
    assert runs[0]["state"] == "dead"
    assert c.post("/api/runs/r1/pause").status_code == 409
    assert c.post("/api/runs/r1/format-disk").status_code == 400
