#!/usr/bin/env python3
"""Talk to a running editor or Plummer over its control port. Standard library only.

    scripts/control.py --status status.json ui.inspect
    scripts/control.py --port 7711 --token-file TOKEN run.start! ui.waitRun '{"timeout": 60}'
    scripts/control.py --status status.json --save out/ command.list ui.inspect

Start the app with a control port first: `plumcraft-editor --control 0 --control-token-file TOKEN`
(it prints the port), or Plummer with `--status-file` and `--control-token-file`. A status file
gives the port, the token file and the first window's document, so --port, --token-file and --doc
are needed only without one, or to say otherwise.

Each METHOD may be followed by its params as a JSON object. `ID!` is short for `command.run` of
the command ID, the JSON being the command's own params. Replies are printed in full, one JSON
document each; --save DIR writes them to DIR/NN-METHOD.json (scripts/diff-replies.py compares two
such folders). Stops at the first refusal, exit 1.

As a module: `from control import Control`, with this folder on sys.path.
"""

import argparse
import json
import pathlib
import socket
import sys


class ControlError(RuntimeError):
    """The app refused a call, or closed the connection."""


class Control:
    """One authenticated connection. `doc` goes with every call, for an app with several windows."""

    def __init__(self, port, token, doc=None, timeout=120.0):
        self.doc, self.n = doc, 0
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=timeout)
        self.file = self.sock.makefile("rw", encoding="utf-8", newline="\n")
        try:
            self._send("auth", {"token": token}, None)
        except BaseException:
            self.close()
            raise

    @classmethod
    def from_status(cls, status, token_file=None, doc=None, port=None, timeout=120.0):
        st = json.loads(pathlib.Path(status).read_text("utf-8"))
        windows = st.get("windows") or [{}]
        port = port or st.get("port")
        token_file = token_file or st.get("tokenFile")
        if not port or not token_file:
            raise ControlError(f"{status} gives no {'token file' if port else 'port'}")
        token = pathlib.Path(token_file).read_text("utf-8").strip()
        return cls(port, token, windows[0].get("doc") if doc is None else doc, timeout)

    def _send(self, method, params, doc):
        self.n += 1
        req = {"id": self.n, "method": method, "params": params or {}}
        if doc is not None:
            req["doc"] = doc
        self.file.write(json.dumps(req) + "\n")
        self.file.flush()
        line = self.file.readline()
        if not line:
            raise ControlError(f"{method}: the app closed the connection")
        reply = json.loads(line)
        if not reply.get("ok"):
            raise ControlError(f"{method}: {json.dumps(reply.get('error', reply), ensure_ascii=False)}")
        return reply.get("result")

    def call(self, method, params=None):
        return self._send(method, params, self.doc)

    def run(self, command, params=None):
        """`command.run`: a command by its id."""
        return self.call("command.run", {"command": command, "params": params or {}})

    def close(self):
        self.file.close()
        self.sock.close()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()


def parse_calls(words):
    """[METHOD, JSON?, METHOD, …] as [(method, params)]."""
    calls = []
    for w in words:
        if w.lstrip().startswith("{"):
            if not calls or calls[-1][1] is not None:
                raise ValueError(f"params with no method before them: {w[:80]}")
            calls[-1][1] = json.loads(w)
        else:
            calls.append([w, None])
    return [(m, p or {}) for m, p in calls]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--status", help="the app's status file")
    ap.add_argument("--port", type=int)
    ap.add_argument("--token-file")
    ap.add_argument("--doc", type=int, help="the document (default: the status file's first window)")
    ap.add_argument("--timeout", type=float, default=120.0, help="seconds to wait for a reply (default 120)")
    ap.add_argument("--save", type=pathlib.Path, metavar="DIR", help="write each reply here instead of printing it")
    ap.add_argument("calls", nargs="+", metavar="METHOD [JSON]")
    a = ap.parse_args()
    if not a.status and not (a.port and a.token_file):
        ap.error("give --status, or --port and --token-file")
    try:
        calls = parse_calls(a.calls)
    except ValueError as e:
        ap.error(str(e))
    if a.save:
        a.save.mkdir(parents=True, exist_ok=True)
    try:
        if a.status:
            c = Control.from_status(a.status, a.token_file, a.doc, a.port, a.timeout)
        else:
            c = Control(a.port, pathlib.Path(a.token_file).read_text("utf-8").strip(), a.doc, a.timeout)
        with c:
            for i, (method, params) in enumerate(calls):
                got = c.run(method[:-1], params) if method.endswith("!") else c.call(method, params)
                text = json.dumps(got, indent=1, ensure_ascii=False)
                if a.save:
                    path = a.save / f"{i:02}-{method.rstrip('!')}.json"
                    path.write_text(text + "\n", "utf-8")
                    print(path)
                else:
                    print(text)
    except (ControlError, OSError, ValueError) as e:
        print(f"control: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
