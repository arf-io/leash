"""Submit a self-contained, read-only triad job to a Bonsai chat completions API."""

import json
import os
import sys
from pathlib import Path
from urllib import request
from urllib.parse import urlsplit


def main():
    model, brief, result = sys.argv[1:]
    endpoint = os.environ["TRIAD_HERMES_BASE_URL"].rstrip("/")
    parsed = urlsplit(endpoint)
    if parsed.scheme not in {"https", "http"} or not parsed.hostname or parsed.username is not None:
        raise ValueError("expected an HTTP API base URL without embedded credentials")
    payload = {
        "model": model,
        "messages": [{"role": "user", "content": Path(brief).read_text()}],
        "temperature": 0,
        "max_tokens": 8192,
    }
    call = request.Request(
        endpoint + "/chat/completions",
        data=json.dumps(payload).encode(),
        headers={"Content-Type": "application/json"},
    )
    timeout = int(os.environ.get("TRIAD_HERMES_TIMEOUT_SECONDS", "1800"))
    with request.urlopen(call, timeout=timeout) as response:
        choice = json.load(response)["choices"][0]
    content = choice["message"]["content"]
    if choice.get("finish_reason") != "stop" or not isinstance(content, str) or not content.strip():
        raise ValueError("Bonsai returned an incomplete or empty response")
    Path(result).write_text(content.rstrip() + "\n")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, IndexError, KeyError, TypeError) as exc:
        sys.exit(f"Bonsai job failed: {exc}")
