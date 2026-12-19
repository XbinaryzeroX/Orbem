from aicoder.eval.codegen import Task, build_program, extract_solution
from aicoder.sandbox import run_python


def test_pass_and_fail():
    assert run_python("assert 1 + 1 == 2").passed
    r = run_python("assert 1 + 1 == 3")
    assert r.status == "fail" and "AssertionError" in r.stderr


def test_timeout():
    r = run_python("while True: pass", timeout_s=2)
    assert r.status == "timeout" and r.seconds < 6


def test_memory_limit():
    r = run_python("x = bytearray(600 * 1024 * 1024)\nprint('allocated')", mem_mb=256)
    assert not r.passed and "allocated" not in r.stdout


def test_process_limit():
    code = "import subprocess, sys\nsubprocess.run([sys.executable, '-c', 'print(1)'], check=True)\nprint('spawned')"
    r = run_python(code, max_procs=1)
    assert "spawned" not in r.stdout


def test_isolated_cwd():
    r = run_python("import os\nprint(os.listdir('.'))")
    assert r.passed and r.stdout.strip() == "['prog.py']"


def test_extract_solution_prefers_entry_point():
    text = "Helper:\n```python\ndef helper(): pass\n```\nAnswer:\n```python\ndef solve(x):\n    return x * 2\n```"
    assert "def solve" in extract_solution(text, "solve")
    assert extract_solution("<think>```python\ndef solve(): bad\n```</think>```python\ndef solve(): return 1\n```", "solve").strip() == "def solve(): return 1"


def test_build_program_end_to_end():
    t = Task("T/0", "humaneval+", "", "double", "\n\ndef check(candidate):\n    assert candidate(3) == 6\n\ncheck(double)\n", "from typing import List")
    assert run_python(build_program(t, "def double(x):\n    return 2 * x")).passed
    assert not run_python(build_program(t, "def double(x):\n    return x")).passed
