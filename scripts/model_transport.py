"""One-step, tool-denied OpenCode sessions with reported token usage.

Retain public answers and usage metadata, never provider state or reasoning text.
Each request uses a fresh session; the controller supplies any previous attempts.
"""
import json
from pathlib import Path
import subprocess
import tempfile
import time


PROFILE = {
    "$schema": "https://opencode.ai/config.json",
    "agents": {
        "proof-trial": {
            "mode": "primary",
            "system": "You are a bounded text-proposal programming agent. Answer the supplied task with exactly the requested JSON. Do not use tools or access external context.",
            "steps": 1,
            "permissions": [{"action": "*", "resource": "*", "effect": "deny"}],
        }
    },
}


def extract_response(messages, model):
    """Fail closed on missing usage, extra steps, tools, errors or model mismatch."""
    if len(messages) != 1:
        raise RuntimeError("expected exactly one assistant message")
    message = messages[0]
    if message.get("model") != model or message.get("error") or message.get("finish") != "stop":
        raise RuntimeError("unexpected model or incomplete/error response")
    if any(part["type"] == "tool" for part in message["content"]):
        raise RuntimeError("tool use invalidates the isolated trial")
    usage = message.get("tokens")
    if not isinstance(usage, dict):
        raise RuntimeError("token usage missing; refusing an unmeasured trial")
    values = [usage.get(key) for key in ("input", "output", "reasoning")]
    values += [usage.get("cache", {}).get(key) for key in ("read", "write")]
    if any(type(value) is not int or value < 0 for value in values):
        raise RuntimeError("invalid token accounting fields")
    return {
        "text": "".join(part["text"] for part in message["content"] if part["type"] == "text"),
        "usage": usage,
        "reported_cost": message.get("cost"),
        "cost_note": "harness-reported value; zero does not establish free/billed-zero use",
        "message_id": message["id"],
        "model": message["model"],
        "finish": message["finish"],
    }


class TransportFailure(RuntimeError):
    """A rejected proposal with inspectable, sanitized measurement evidence."""

    def __init__(self, message, evidence):
        super().__init__(message)
        self.evidence = evidence


def failure_evidence(session, messages):
    records = []
    metadata = []
    for message in messages:
        usage = message.get('tokens')
        valid = isinstance(usage, dict) and isinstance(usage.get('cache'), dict)
        if valid:
            values = [usage.get(k) for k in ('input', 'output', 'reasoning')]
            values += [usage['cache'].get(k) for k in ('read', 'write')]
            valid = all(type(value) is int and value >= 0 for value in values)
        if valid:
            records.append({'usage': usage})
        metadata.append({'id': message.get('id'), 'finish': message.get('finish'),
                         'usage': usage if valid else None})
    return {'session_id': session, 'messages': metadata,
            'known_usage': sum_usage(records), 'usage_complete': False}


def generate(opencode, model, prompt, timeout=90, evidence_path=None, *, session_root="/tmp/opencode"):
    started = time.monotonic()

    def api(method, path, data=None, cleanup=False):
        remaining = 10 if cleanup else timeout - (time.monotonic() - started)
        if remaining <= 0:
            raise TimeoutError("model request deadline exceeded")
        command = [opencode, "api", method, path]
        if data is not None:
            command += ["--data", json.dumps(data)]
        result = subprocess.run(command, capture_output=True, text=True, timeout=remaining)
        if result.returncode:
            raise RuntimeError(f"OpenCode {method} {path} failed (exit {result.returncode})")
        return json.loads(result.stdout) if result.stdout.strip() else None

    # The hidden evaluator and source/reference artifacts are outside this workspace.
    with tempfile.TemporaryDirectory(prefix="proof-trial-", dir=session_root) as directory:
        Path(directory, "opencode.json").write_text(json.dumps(PROFILE))
        session = None
        messages = []
        def persist(evidence):
            if evidence_path is not None:
                path = Path(evidence_path)
                temporary = path.with_suffix(path.suffix + '.tmp')
                temporary.write_text(json.dumps(evidence, indent=2) + '\n')
                temporary.replace(path)

        try:
            session = api("post", "/api/session", {
                "title": "Measured gilt proposal trial",
                "agent": "proof-trial", "model": model,
                "location": {"directory": directory},
                "permissions": [{"action": "*", "resource": "*", "effect": "deny"}],
            })["data"]["id"]
            persist(failure_evidence(session, messages))
            api("post", f"/api/session/{session}/prompt", {"text": prompt})
            api("post", f"/api/experimental/session/{session}/wait")
            messages = api("get", f"/api/session/{session}/message?type=assistant&limit=100")["data"]
            response = extract_response(messages, model)
            response["session_id"] = session
            persist({'session_id': session, 'usage_complete': True,
                     'known_usage': response['usage'], 'message_id': response['message_id']})
            return response
        except BaseException as error:
            # Killing the CLI alone would not stop the server-side request.
            evidence = failure_evidence(session, messages)
            if session is not None:
                try:
                    api("post", f"/api/session/{session}/interrupt", cleanup=True)
                except Exception as cleanup_error:
                    evidence['cleanup_error'] = type(cleanup_error).__name__
            evidence['error_type'] = type(error).__name__
            try:
                persist(evidence)
            except OSError as capture_error:
                evidence['capture_error'] = type(capture_error).__name__
            if isinstance(error, (KeyboardInterrupt, SystemExit)):
                raise
            raise TransportFailure(str(error), evidence) from error


def sum_usage(records):
    totals = {"input": 0, "output": 0, "reasoning": 0, "cache": {"read": 0, "write": 0}}
    for record in records:
        for key in ("input", "output", "reasoning"):
            totals[key] += record["usage"][key]
        for key in ("read", "write"):
            totals["cache"][key] += record["usage"]["cache"][key]
    return totals
