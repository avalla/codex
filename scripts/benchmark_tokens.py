# /// script
# requires-python = ">=3.10"
# dependencies = ["tiktoken==0.12.0"]
# ///
"""Drive real CLI binaries via a loopback Responses fixture. No model or credentials."""

import argparse
import hashlib
import json
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from statistics import median

import tiktoken

LOG = "worker waiting for the same pending build operation\n"
CASES = {
    "short": LOG * 3,
    "repeated": LOG * 4000,
    "unique": "".join(
        f"worker {i} waiting for build operation {i}\n" for i in range(4000)
    ),
    "mixed": LOG * 2000 + "FAILURE_MARKER_7821\n" + LOG * 2000,
}


def dump(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"), sort_keys=True)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        if self.path != "/v1/responses":
            self.send_error(404)
            return
        req = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.requests.append(req)
        n = len(self.server.requests)
        if n <= self.server.steps:
            item = dict(
                type="function_call",
                call_id=f"read{n}",
                name="exec_command",
                arguments=dump(
                    dict(
                        cmd=f"/bin/cat fixture{n}.log",
                        login=False,
                        max_output_tokens=2048,
                    )
                ),
            )
        else:
            item = dict(
                type="message",
                role="assistant",
                id="msg1",
                content=[dict(type="output_text", text="done")],
            )
        events = [
            dict(type="response.created", response=dict(id=f"r{n}")),
            dict(type="response.output_item.done", item=item),
            dict(type="response.completed", response=dict(id=f"r{n}", output=[item])),
        ]
        data = "".join(f"data: {dump(event)}\n\n" for event in events).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def run(binary, clm, body, encoding, steps):
    with (
        tempfile.TemporaryDirectory() as tmp,
        ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server,
    ):
        server.requests = []
        server.steps = steps
        threading.Thread(
            target=server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True
        ).start()
        root = Path(tmp)
        home = root / "config"
        home.mkdir()
        for n in range(1, steps + 1):
            (root / f"fixture{n}.log").write_text(
                f"START_6721_{n}\n" + body + f"END_5123_{n}\n"
            )
        (home / "config.toml").write_text(f"""
model = "gpt-5.4"
model_provider = "mock_provider"
check_for_update_on_startup = false
[model_providers.mock_provider]
name = "Local fixture"
base_url = "http://127.0.0.1:{server.server_port}/v1"
wire_api = "responses"
requires_openai_auth = false
supports_websockets = false
""")
        env = dict(
            PATH="/usr/bin:/bin:/usr/sbin:/sbin",
            HOME=tmp,
            CODEX_HOME=str(home),
            TERM="dumb",
        )
        cmd = [str(binary), "--disable", "hooks"]
        if clm:
            cmd.extend(["--enable", "clm"])
        cmd.extend(
            [
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
                f"Read each of the {steps} fixture logs once.",
            ]
        )
        try:
            result = subprocess.run(
                cmd, cwd=root, env=env, capture_output=True, text=True, timeout=60
            )
        finally:
            server.shutdown()
        if (
            result.returncode
            or len(server.requests) != steps + 1
            or result.stdout.strip() != "done"
        ):
            raise RuntimeError(
                f"{binary}: {len(server.requests)} requests: {result.stderr[-1100:]} {result.stdout[-150:]}"
            )
        if any(
            marker in dump(server.requests).lower()
            for marker in ("lean-ctx", "lean_ctx")
        ):
            raise RuntimeError("lean-ctx detected in benchmark requests")
        results = []
        for n, request in enumerate(server.requests[1:], 1):
            outputs = [
                i["output"]
                for i in request["input"]
                if i.get("type") == "function_call_output"
                and i["call_id"] == f"read{n}"
            ]
            if len(outputs) != 1:
                raise RuntimeError("Missing or duplicate command result")
            output = outputs[0] if isinstance(outputs[0], str) else dump(outputs[0])
            if not all(
                marker in output for marker in (f"START_6721_{n}", f"END_5123_{n}")
            ):
                raise RuntimeError(f"Command failed or lost boundaries: {output[:350]}")
            results.append(output)

        def tokens(text):
            return len(encoding.encode_ordinary(text))

        return dict(
            tool=sum(map(tokens, results)),
            requests=len(server.requests),
            envelope=sum(
                tokens(
                    dump(
                        {
                            key: req.get(key)
                            for key in ("instructions", "tools", "input")
                        }
                    )
                )
                for req in server.requests
            ),
            middle=all("FAILURE_MARKER_7821" in output for output in results)
            if "FAILURE_MARKER_7821" in body
            else None,
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--official", required=True, type=Path)
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--fork", required=True, type=Path)
    parser.add_argument("--runs", type=int, default=3)
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    encoding = tiktoken.get_encoding("o200k_base")
    for label in ("official", "previous", "fork_no_clm", "fork"):
        path = args.fork if label == "fork_no_clm" else getattr(args, label)
        if not path:
            continue
        binary = path.resolve(strict=True)
        version = subprocess.check_output([str(binary), "--version"], text=True).strip()
        digest = hashlib.sha256()
        with binary.open("rb") as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(chunk)
        for case, body in {**CASES, "sequence": CASES["mixed"]}.items():
            samples = [
                run(
                    binary,
                    label in ("previous", "fork"),
                    body,
                    encoding,
                    8 if case == "sequence" else 1,
                )
                for _ in range(args.runs)
            ]
            print(
                dump(
                    dict(
                        label=label,
                        version=version,
                        sha256=digest.hexdigest(),
                        case=case,
                        samples=samples,
                        median_tool=median(s["tool"] for s in samples),
                        median_envelope=median(s["envelope"] for s in samples),
                    )
                ),
                flush=True,
            )


if __name__ == "__main__":
    main()
