"""Record-level cleaning: secrets, PII, quality, syntax, difficulty.

Each function is pure and unit-tested. The pipeline decides whether a hit drops
the record (secrets, broken syntax) or redacts it (PII such as emails/IPs that
commonly appear in harmless example code).
"""

from __future__ import annotations

import ast
import re
import warnings

# --- secrets -----------------------------------------------------------------
# High-precision patterns for real credentials. A hit drops the whole record:
# redacting a key inside code can silently produce misleading training data.
SECRET_PATTERNS: dict[str, re.Pattern] = {
    "aws_access_key": re.compile(r"\b(AKIA|ASIA)[0-9A-Z]{16}\b"),
    "github_token": re.compile(r"\b(ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36,}\b|\bgithub_pat_[A-Za-z0-9_]{60,}\b"),
    "slack_token": re.compile(r"\bxox[abposr]-[A-Za-z0-9-]{10,}\b"),
    "google_api_key": re.compile(r"\bAIza[0-9A-Za-z_\-]{35}\b"),
    "stripe_live_key": re.compile(r"\b[sr]k_live_[0-9A-Za-z]{20,}\b"),
    "openai_style_key": re.compile(r"\bsk-(proj-)?[A-Za-z0-9_\-]{32,}\b"),
    "anthropic_key": re.compile(r"\bsk-ant-[A-Za-z0-9_\-]{32,}\b"),
    "hf_token": re.compile(r"\bhf_[A-Za-z0-9]{34,}\b"),
    "private_key_block": re.compile(r"-----BEGIN (RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY( BLOCK)?-----"),
    "jwt": re.compile(r"\beyJ[A-Za-z0-9_\-]{10,}\.eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\b"),
    "password_assignment": re.compile(
        r"(?i)\b(password|passwd|pwd|secret|api_key|apikey|access_token)\s*[:=]\s*['\"](?!\s*['\"])"
        r"(?!(your|my|<|\$\{|xxx|\*\*\*|changeme|password|secret|example|test|dummy|placeholder))[^'\"\s]{8,}['\"]"
    ),
}


def find_secrets(text: str) -> list[str]:
    return [name for name, pat in SECRET_PATTERNS.items() if pat.search(text)]


# --- PII ---------------------------------------------------------------------
_EMAIL = re.compile(r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b")
_IPV4 = re.compile(r"\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b")
_PHONE = re.compile(r"(?<!\w)(?:\+?\d{1,3}[\s.\-]?)?\(?\d{3}\)?[\s.\-]\d{3}[\s.\-]\d{4}(?!\w)")
_SAFE_EMAIL_DOMAINS = ("example.com", "example.org", "example.net", "test.com", "domain.com", "email.com")
_SAFE_IP_PREFIXES = ("127.", "0.", "10.", "192.168.", "255.", "172.16.", "1.1.1.1", "8.8.8.8", "8.8.4.4")


def redact_pii(text: str) -> tuple[str, int]:
    """Replace emails, public IPv4 addresses and phone numbers with placeholders.

    Returns (new_text, n_redactions). Example/loopback/private values are kept
    because they are part of normal programming examples.
    """
    n = 0

    def _email(m):
        nonlocal n
        if m.group(0).lower().endswith(_SAFE_EMAIL_DOMAINS):
            return m.group(0)
        n += 1
        return "user@example.com"

    def _ip(m):
        nonlocal n
        if m.group(0).startswith(_SAFE_IP_PREFIXES):
            return m.group(0)
        n += 1
        return "203.0.113.1"  # TEST-NET-3, reserved for documentation

    def _phone(m):
        nonlocal n
        n += 1
        return "555-555-0100"

    text = _EMAIL.sub(_email, text)
    text = _IPV4.sub(_ip, text)
    text = _PHONE.sub(_phone, text)
    return text, n


# --- code extraction & syntax ------------------------------------------------
_FENCE = re.compile(r"```([A-Za-z0-9_+#\-]*)[ \t]*\n(.*?)```", re.S)

LANG_ALIASES = {
    "py": "python", "python3": "python", "js": "javascript", "ts": "typescript", "c++": "cpp",
    "cc": "cpp", "cxx": "cpp", "sh": "bash", "shell": "bash", "ps1": "powershell", "rs": "rust",
}


def extract_code_blocks(text: str) -> list[tuple[str, str]]:
    """Return [(language, code)] for every fenced block in a markdown answer."""
    out = []
    for lang, code in _FENCE.findall(text):
        lang = lang.lower()
        out.append((LANG_ALIASES.get(lang, lang), code))
    return out


def python_syntax_ok(code: str) -> bool:
    try:
        with warnings.catch_warnings():  # e.g. "invalid escape sequence" is a warning, not an error
            warnings.simplefilter("ignore")
            ast.parse(code)
        return True
    except (SyntaxError, ValueError):
        return False


def check_syntax(text: str) -> tuple[bool, str]:
    """Validate every Python block. Other languages: balanced-bracket sanity check only
    (full compilers per language are a Stage-2+ addition, see ROADMAP)."""
    blocks = extract_code_blocks(text)
    for lang, code in blocks:
        if lang == "python" and not python_syntax_ok(code):
            return False, "python_syntax"
        if lang in ("c", "cpp", "java", "javascript", "typescript", "rust", "go", "csharp") and not _balanced(code, lang):
            return False, f"{lang}_unbalanced"
    return True, ""


def _balanced(code: str, lang: str = "c") -> bool:
    # strip comments and string/char literals before counting brackets
    s = re.sub(r"//[^\n]*|/\*.*?\*/", "", code, flags=re.S)
    s = re.sub(r"\"(\\.|[^\"\\\n])*\"", "", s)
    if lang in ("javascript", "typescript"):
        s = re.sub(r"'(\\.|[^'\\\n])*'|`(\\.|[^`\\])*`", "", s, flags=re.S)
    else:  # C-family / Rust: single quotes are short char literals; Rust lifetimes ('a) are left alone
        s = re.sub(r"'(\\.[^']{0,8}|[^'\\\n])'", "", s)
    pairs, stack = {")": "(", "]": "[", "}": "{"}, []
    for ch in s:
        if ch in "([{":
            stack.append(ch)
        elif ch in ")]}":
            if not stack or stack.pop() != pairs[ch]:
                return False
    return not stack


# --- quality -----------------------------------------------------------------
def quality_issues(prompt: str, response: str, *, min_response_chars: int = 40,
                   max_total_chars: int = 24000) -> list[str]:
    issues = []
    if len(prompt.strip()) < 10:
        issues.append("prompt_too_short")
    if len(response.strip()) < min_response_chars:
        issues.append("response_too_short")
    if len(prompt) + len(response) > max_total_chars:
        issues.append("too_long")
    lines = response.splitlines()
    if lines and len(lines) > 20 and len(set(lines)) / len(lines) < 0.3:
        issues.append("repetitive")
    if response.count("```") % 2 == 1:
        issues.append("unclosed_fence")
    low = response.lower()
    if any(p in low for p in ("as an ai language model", "i cannot assist", "i'm sorry, but i can")):
        issues.append("refusal_or_boilerplate")
    return issues


# --- difficulty --------------------------------------------------------------
_CONTROL = re.compile(r"\b(for|while|if|elif|else|switch|case|try|catch|except|match|loop|async|await|yield|lambda)\b")
_HARD_HINTS = re.compile(
    r"(?i)\b(dynamic programming|memoi[sz]|graph|dijkstra|bfs|dfs|segment tree|trie|heap|concurren|thread|mutex|"
    r"lock-free|complexity|o\(n log n\)|recursion|backtrack|bit manipulation|parser|compiler|distributed)\b"
)


def difficulty(prompt: str, response: str) -> str:
    """Heuristic easy/medium/hard label. Cheap and explainable; to be replaced by a
    model-based or pass-rate-based estimate once we have one (ROADMAP Stage 2)."""
    code = "\n".join(c for _, c in extract_code_blocks(response)) or response
    loc = sum(1 for ln in code.splitlines() if ln.strip())
    score = loc / 15 + len(_CONTROL.findall(code)) / 6 + 2 * len(set(m.lower() for m in _HARD_HINTS.findall(prompt + code)))
    return "easy" if score < 2 else "medium" if score < 5 else "hard"
