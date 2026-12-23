#!/usr/bin/env python3
"""Talk MCP over stdio to a craft's command line (or any MCP server). Standard library only.

    scripts/mcp-probe.py version -- gridcraft-cli mcp
    scripts/mcp-probe.py tools -- gridcraft-cli mcp
    scripts/mcp-probe.py call new_workbook '{}' set_cell '{"cell": "A1", "value": "2"}' -- gridcraft-cli mcp
    scripts/mcp-probe.py commands list_commands cell.set -- gridcraft-cli mcp
    scripts/mcp-probe.py packs

  version    the server's name and version
  tools      its tools, with their parameters (--json: the whole reply)
  call       TOOL JSON pairs, in one session; each reply's structured content, or its text
  commands   LIST_TOOL [ID...]: the craft's command ids, or the named commands' parameters.
             LIST_TOOL `resource:URI` reads a resource instead (figcraft://commands)
  packs      the version every craft pack's app reports (crates/craft/packs/*.toml)

--max N cuts each printed reply to N characters (default 4000; 0: whole). --timeout S ends the
server, and the probe, when it has not finished in S seconds (default 120).
"""

import argparse
import json
import pathlib
import subprocess
import sys
import threading
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent


class McpError(RuntimeError):
    """The server refused a request, or went away."""


class Mcp:
    def __init__(self, command, timeout=120.0, quiet=False):
        self.n = 0
        self.p = subprocess.Popen(
            command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL if quiet else None, text=True, encoding="utf-8",
        )  # fmt: skip
        # a server that never answers would hold readline for ever: end it, and readline returns
        self.timer = threading.Timer(timeout, self.p.kill)
        self.timer.daemon = True
        self.timer.start()
        try:
            self.info = self.request(
                "initialize",
                {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "mcp-probe", "version": "0"}},
            )
            self._write({"jsonrpc": "2.0", "method": "notifications/initialized"})
        except BaseException:
            self.close()
            raise

    def _write(self, msg):
        self.p.stdin.write(json.dumps(msg) + "\n")
        self.p.stdin.flush()

    def request(self, method, params=None):
        self.n += 1
        self._write({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params or {}})
        while line := self.p.stdout.readline():
            try:
                reply = json.loads(line)
            except ValueError:
                continue  # a log line on stdout
            if reply.get("id") == self.n and "method" not in reply:
                if "error" in reply:
                    raise McpError(f"{method}: {json.dumps(reply['error'])}")
                return reply.get("result", {})
        raise McpError(f"{method}: the server closed (or ran out of time)")

    def close(self):
        self.timer.cancel()
        try:
            self.p.stdin.close()
        except OSError:
            pass
        try:
            self.p.wait(5)
        except subprocess.TimeoutExpired:
            self.p.kill()
            self.p.wait()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()


def content(result):
    """A tool's answer: its structured content, else its text (as JSON when it is JSON)."""
    if result.get("structuredContent") is not None:
        return result["structuredContent"]
    parts = result.get("content", result.get("contents", []))
    text = "".join(c.get("text", "") for c in parts)
    if not text:
        return [{**c, "data": f"<{len(c['data'])} base64 characters>"} if "data" in c else c for c in parts]
    try:
        return json.loads(text)
    except ValueError:
        return text


def show(v, limit):
    text = v if isinstance(v, str) else json.dumps(v, indent=1, ensure_ascii=False)
    print(text if not limit or len(text) <= limit else f"{text[:limit]}… ({len(text)} characters; --max 0 for all)")


def packs(timeout):
    failed = 0
    for path in sorted((ROOT / "crates/craft/packs").glob("*.toml")):
        pack = tomllib.loads(path.read_text("utf-8"))
        try:
            with Mcp(pack["command"], timeout, quiet=True) as m:
                s = m.info.get("serverInfo", {})
                print(f"{pack['id']:14} {s.get('name')} {s.get('version')}")
        except (McpError, OSError, KeyError) as e:
            failed = 1
            print(f"{path.stem:14} FAILED: {e}")
    return failed


def run(a, rest, command):
    with Mcp(command, a.timeout) as m:
        if a.what == "version":
            s = m.info.get("serverInfo", {})
            print(s.get("name"), s.get("version"))
        elif a.what == "tools":
            r = m.request("tools/list")
            if a.json:
                show(r, 0)
                return 0
            for t in r.get("tools", []):
                print(t["name"], json.dumps(t.get("inputSchema", {}).get("properties", {}))[:600])
                print("   ", (t.get("description") or "")[:400].replace("\n", " "))
        elif a.what == "call":
            code = 0
            for tool, params in zip(rest[::2], rest[1::2], strict=True):
                r = m.request("tools/call", {"name": tool, "arguments": json.loads(params)})
                code |= bool(r.get("isError"))
                print(f"== {tool} {params[:200]}{' ERROR' if r.get('isError') else ''}")
                show(content(r), a.max)
            return code
        elif a.what == "commands":
            source, ids = rest[0], rest[1:]
            if source.startswith("resource:"):
                r = m.request("resources/read", {"uri": source.removeprefix("resource:")})
            else:
                r = m.request("tools/call", {"name": source, "arguments": {}})
            data = content(r)
            rows = data.get("commands", []) if isinstance(data, dict) else data
            if not isinstance(rows, list) or not all(isinstance(c, dict) and "id" in c for c in rows):
                raise McpError(f"{source} gave no list of commands")
            for c in rows:
                if not ids:
                    print(c["id"])
                elif c["id"] in ids:
                    print(f"== {c['id']}")
                    show(c.get("params"), a.max)
            missing = set(ids) - {c["id"] for c in rows}
            if missing:
                raise McpError(f"no such command: {', '.join(sorted(missing))}")
    return 0


def main():
    argv = sys.argv[1:]
    cut = argv.index("--") if "--" in argv else len(argv)
    argv, command = argv[:cut], argv[cut + 1 :]
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--max", type=int, default=4000)
    ap.add_argument("--timeout", type=float, default=120.0)
    ap.add_argument("--json", action="store_true")
    ap.add_argument("what", choices=["version", "tools", "call", "commands", "packs"])
    ap.add_argument("rest", nargs="*")
    a = ap.parse_args(argv)
    if a.what != "packs" and not command:
        ap.error("give the server's command after --")
    if a.what == "call" and (not a.rest or len(a.rest) % 2):
        ap.error("call takes TOOL JSON pairs")
    if a.what == "commands" and not a.rest:
        ap.error("commands takes the tool that lists them")
    try:
        return packs(a.timeout) if a.what == "packs" else run(a, a.rest, command)
    except (McpError, OSError, ValueError) as e:
        print(f"mcp-probe: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
