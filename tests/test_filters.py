from aicoder.data import filters
from aicoder.data.contamination import ContaminationIndex
from aicoder.data.dedup import Deduplicator
from aicoder.data.pipeline import split_of


def test_secrets_detected():
    assert "aws_access_key" in filters.find_secrets("key = 'AKIAIOSFODNN7EXAMPLE'")
    assert "github_token" in filters.find_secrets("token=ghp_" + "a" * 36)
    assert "private_key_block" in filters.find_secrets("-----BEGIN RSA PRIVATE KEY-----\nabc")
    assert "password_assignment" in filters.find_secrets('password = "hunter2hunter2"')


def test_placeholder_secrets_not_flagged():
    assert filters.find_secrets('password = "your_password_here"') == []
    assert filters.find_secrets('api_key = "<API_KEY>"') == []
    assert filters.find_secrets("def get_password(): return input()") == []


def test_pii_redaction_keeps_examples():
    text, n = filters.redact_pii("mail jane.doe@corp.io or test@example.com, host 93.184.216.34 / 127.0.0.1")
    assert "jane.doe@corp.io" not in text and "test@example.com" in text
    assert "93.184.216.34" not in text and "127.0.0.1" in text
    assert n == 2


def test_code_blocks_and_syntax():
    good = "Here:\n```python\ndef f(x):\n    return x + 1\n```"
    bad = "```py\ndef f(:\n```"
    assert filters.extract_code_blocks(good) == [("python", "def f(x):\n    return x + 1\n")]
    assert filters.check_syntax(good) == (True, "")
    assert filters.check_syntax(bad) == (False, "python_syntax")
    assert filters.check_syntax("```cpp\nint main() { return 0; }\n```")[0]
    assert not filters.check_syntax("```cpp\nint main() { return 0;\n```")[0]


def test_quality_issues():
    assert "response_too_short" in filters.quality_issues("Write a sort function", "ok")
    assert filters.quality_issues("Write a sort function please", "x" * 100) == []
    assert "unclosed_fence" in filters.quality_issues("Write a sort function", "```python\n" + "x" * 80)


def test_difficulty_ordering():
    easy = filters.difficulty("add two numbers", "```python\ndef add(a, b):\n    return a + b\n```")
    hard_code = "\n".join(f"    for i in range(n):\n        if x[i] > {k}:\n            y += 1" for k in range(12))
    hard = filters.difficulty("use dynamic programming over a graph with a heap", f"```python\ndef f(x, n):\n{hard_code}\n```")
    assert easy == "easy" and hard == "hard"


def test_dedup_exact_and_near():
    d = Deduplicator(near_threshold=0.8)
    body = "def add(a, b):\n    '''Add two numbers together and return the result to the caller.'''\n    return a + b\n" * 3
    assert not d.is_duplicate("1", "write add", body)
    assert d.is_duplicate("2", "write  add", body)  # whitespace-only difference -> exact
    assert d.is_duplicate("3", "write add", body + "# trailing comment")  # near duplicate
    assert not d.is_duplicate("4", "write a quicksort", "def qs(xs):\n    return sorted(xs)  # totally different text here")


def test_contamination():
    idx = ContaminationIndex(n=8)
    idx.add("def has_close_elements(numbers: List[float], threshold: float) -> bool: check whether any pairs are closer", "bench")
    assert idx.is_contaminated("x = 1\ndef has_close_elements(numbers: List[float], threshold: float) -> bool: pass")
    assert not idx.is_contaminated("def something_else(a, b): return a")
    # punctuation-only overlap and number runs must not count
    idx.add("results = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]", "bench")
    assert not idx.is_contaminated("xs = (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12)")
    assert not idx.is_contaminated("for i in range(len(x)): pass")


def test_split_deterministic():
    ids = [f"id-{i}" for i in range(5000)]
    s1 = [split_of(i, 0.05, 0.05) for i in ids]
    assert s1 == [split_of(i, 0.05, 0.05) for i in ids]
    frac_test = s1.count("test") / len(s1)
    assert 0.03 < frac_test < 0.07


def test_rust_lifetimes_and_js_templates_balanced():
    rust = "```rust\nfn longest<'a>(x: &'a str, y: &'a str) -> &'a str { if x.len() > y.len() { x } else { y } }\n```"
    js = "```javascript\nconst s = `value: ${obj.f(1)}`; const t = 'a(b'; function f() { return [1, 2]; }\n```"
    assert filters.check_syntax(rust)[0]
    assert filters.check_syntax(js)[0]
    assert filters.check_syntax("```c\nchar c = '{'; int main() { return 0; }\n```")[0]
