import json
import subprocess
import sys

from aicoder.serve import ThinkSplitter, fit_messages


def run_split(thinking, chunks):
    s = ThinkSplitter(thinking)
    out = []
    for c in chunks:
        out += s.feed(c)
    out += s.flush()
    think = "".join(t for k, t in out if k == "think")
    answer = "".join(t for k, t in out if k == "answer")
    return think, answer


def test_think_splitter_handles_tags_split_across_chunks():
    think, answer = run_split(True, ["Let me ", "reason.</th", "ink>\n\nHere", " is code."])
    assert think == "Let me reason."
    assert answer == "Here is code."


def test_think_splitter_off_passes_through():
    assert run_split(False, ["a</think>", "b"]) == ("", "a</think>b")


def test_think_splitter_never_closed():
    assert run_split(True, ["thinking forever <", "/thi"]) == ("thinking forever </thi", "")


def count_words(msgs):  # stand-in tokenizer: one token per word
    return sum(len(m["content"].split()) for m in msgs)


def m(role, n):
    return {"role": role, "content": " ".join(["w"] * n)}


def test_fit_keeps_everything_when_it_fits():
    msgs = [m("user", 5), m("assistant", 5), m("user", 5)]
    out, dropped = fit_messages(count_words, msgs, 100)
    assert out == msgs and dropped == 0


def test_fit_drops_oldest_turns_and_orphaned_assistant():
    msgs = [m("user", 50), m("assistant", 50), m("user", 10), m("assistant", 10), m("user", 10)]
    out, dropped = fit_messages(count_words, msgs, 35)
    assert [x["role"] for x in out] == ["user", "assistant", "user"]
    assert dropped == 2


def test_fit_keeps_system_prompt_and_last_message():
    msgs = [m("system", 3), m("user", 50), m("assistant", 50), m("user", 10)]
    out, dropped = fit_messages(count_words, msgs, 20)
    assert out[0]["role"] == "system" and out[-1] == msgs[-1] and dropped == 2


def test_protocol_without_model():
    """ready -> status -> unknown op -> shutdown, no GPU needed."""
    reqs = "\n".join(json.dumps(x) for x in [{"op": "status"}, {"op": "bogus"}, {"op": "shutdown"}]) + "\n"
    p = subprocess.run([sys.executable, "-m", "aicoder.serve"], input=reqs.encode(), capture_output=True, timeout=180)
    evs = [json.loads(line) for line in p.stdout.decode().splitlines()]
    assert [e["ev"] for e in evs] == ["ready", "status", "error"]
    assert evs[1]["loaded"] is False
    assert p.returncode == 0


def test_think_splitter_drops_an_empty_think_block_written_with_thinking_off():
    from aicoder.serve import ThinkSplitter

    def run(chunks, thinking=False):
        sp = ThinkSplitter(thinking)
        out = [p for c in chunks for p in sp.feed(c)] + sp.flush()
        return "".join(t for k, t in out if k == "answer"), "".join(t for k, t in out if k == "think")

    assert run(["<th", "ink></th", "ink>", "```html\nindex.html\n"]) == ("```html\nindex.html\n", "")
    assert run(["<think>\n\n</think>\n\nHello"]) == ("Hello", "")
    assert run(["Hello <think></think>"]) == ("Hello <think></think>", "")
    assert run(["<"]) == ("<", "")
    assert run(["<think>real reasoning that is long enough to not be an empty block at all, really</think>x"])[0].startswith("<think>real")
    assert run(["reasoning</think>\n\nanswer"], thinking=True) == ("answer", "reasoning")
