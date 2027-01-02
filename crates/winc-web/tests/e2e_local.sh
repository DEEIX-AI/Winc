#!/usr/bin/env bash
# 本机主机端到端冒烟测试（不需要 sshd）：验证默认免密登录、内置本机主机（local）、
# URL/路径打开 API、以及本机文件/搜索/监视/终端/LSP 全部功能。
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
BIN=${WINC_WEB_BIN:-$ROOT/target/gateway/winc-web}
AGENTS=${WINC_WEB_AGENTS:-$ROOT/crates/winc-web/assets/agents}
WEB_PORT=${E2E_WEB_PORT:-18092}

if [ ! -x "$BIN" ]; then
  echo "找不到 $BIN；先运行 cargo build --profile gateway -p winc-web" >&2
  exit 1
fi

T=$(mktemp -d /tmp/winc-web-local-XXXXXX)
WEB_PID=""
cleanup() {
  if [ -n "$WEB_PID" ] && kill -0 "$WEB_PID" 2>/dev/null; then
    kill -TERM "$WEB_PID" 2>/dev/null || true
    wait "$WEB_PID" 2>/dev/null || true
  fi
  rm -rf "$T"
}
trap cleanup EXIT
echo "[local-e2e] workdir: $T"

WORK="$T/work"
OTHER="$T/other"
OUTSIDE="$T/outside"
mkdir -p "$WORK/src/nested" "$WORK/.git" "$OTHER/sub" "$OUTSIDE/dir"
printf 'print("hello")\n' > "$WORK/src/main.py"
printf 'a\r\nb\r\n' > "$WORK/crlf.txt"
printf 'a\0b' > "$WORK/bin.dat"
printf '你好\n' > "$WORK/src/中文.txt"
printf '[core]\n' > "$WORK/.git/config"
printf 'first needle line\nsecond line\n' > "$WORK/search_a.txt"
printf 'needle in src\n' > "$WORK/src/search_b.txt"
printf 'secret\n' > "$OUTSIDE/secret.txt"
printf 'other file\n' > "$OTHER/x.txt"
printf 'nested file\n' > "$OTHER/sub/file.txt"
ln -s "$OUTSIDE/secret.txt" "$WORK/link_file"
ln -s "$OUTSIDE" "$WORK/link_out"
ln -s "$WORK/src" "$WORK/link_in"
printf 'x' > "$WORK/"$'bad\xffname'
python3 -c "open('$WORK/huge.bin','wb').write(b'a' * (6 * 1024 * 1024))"

cat > "$T/fake_lsp.py" <<'PYEOF'
import json
import os
import sys

with open(sys.argv[1], "w", encoding="utf-8") as fh:
    fh.write(str(os.getpid()))

def read_message():
    headers = {}
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        if line in (b"\r\n", b"\n"):
            break
        key, value = line.decode().split(":", 1)
        headers[key.strip().lower()] = value.strip()
    return json.loads(sys.stdin.buffer.read(int(headers["content-length"])).decode())

def send(obj):
    body = json.dumps(obj).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    sys.stdout.buffer.flush()

while True:
    msg = read_message()
    if msg is None:
        break
    method = msg.get("method")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": msg["id"],
              "result": {"capabilities": {"textDocumentSync": 1, "hoverProvider": True}}})
    elif method == "textDocument/didOpen":
        uri = msg["params"]["textDocument"]["uri"]
        send({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
              "params": {"uri": uri, "diagnostics": [{
                  "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 3}},
                  "severity": 2, "message": "local fake diagnostic"}]}})
    elif "id" in msg:
        send({"jsonrpc": "2.0", "id": msg["id"], "result": None})
PYEOF

cat > "$T/config.toml" <<EOF
listen = "127.0.0.1:$WEB_PORT"
agents_dir = "$AGENTS"

[local]
root = "$WORK"

[local.lsp.python]
program = "python3"
args = ["$T/fake_lsp.py", "$T/lsp.pid"]
EOF

"$BIN" doctor --config "$T/config.toml" >/dev/null
"$BIN" --config "$T/config.toml" > "$T/web.log" 2>&1 &
WEB_PID=$!
for _ in $(seq 1 50); do
  if (exec 3<>"/dev/tcp/127.0.0.1/$WEB_PORT") 2>/dev/null; then break; fi
  sleep 0.1
done
if ! kill -0 "$WEB_PID" 2>/dev/null; then
  echo "[local-e2e] winc-web 启动失败：" >&2
  cat "$T/web.log" >&2
  exit 1
fi
echo "[local-e2e] winc-web listening on 127.0.0.1:$WEB_PORT (passwordless)"

set +e
E2E_BASE="http://127.0.0.1:$WEB_PORT" \
E2E_WS_HOST="127.0.0.1" \
E2E_WS_PORT="$WEB_PORT" \
E2E_WORK="$WORK" \
E2E_OTHER="$OTHER" \
E2E_OUTSIDE="$OUTSIDE" \
E2E_TMP="$T" \
python3 - <<'PY'
import base64
import json
import os
import socket
import struct
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

BASE = os.environ["E2E_BASE"]
WS_HOST = os.environ["E2E_WS_HOST"]
WS_PORT = int(os.environ["E2E_WS_PORT"])
WORK = os.environ["E2E_WORK"]
OTHER = os.environ["E2E_OTHER"]
OUTSIDE = os.environ["E2E_OUTSIDE"]
TMP = os.environ["E2E_TMP"]
ORIGIN = f"http://{WS_HOST}:{WS_PORT}"
csrf = ""


class Err(Exception):
    def __init__(self, status, body):
        super().__init__(f"HTTP {status}: {body}")
        self.status = status
        self.body = body


def call(method, path, body=None, headers=None, expect=None):
    data = None
    hdrs = dict(headers or {})
    if body is not None:
        data = json.dumps(body).encode()
        hdrs.setdefault("content-type", "application/json")
    if method not in ("GET", "HEAD") and csrf:
        hdrs["x-csrf-token"] = csrf
    req = urllib.request.Request(BASE + path, data=data, headers=hdrs, method=method)
    try:
        with urllib.request.urlopen(req, timeout=60) as resp:
            raw = resp.read()
            status = resp.status
    except urllib.error.HTTPError as error:
        raw = error.read()
        status = error.code
    try:
        parsed = json.loads(raw) if raw else None
    except ValueError:
        parsed = raw.decode(errors="replace")
    if expect is not None and status != expect:
        raise Err(status, parsed)
    if expect is None and status >= 400:
        raise Err(status, parsed)
    return status, parsed


def check(name, cond, detail=""):
    if not cond:
        print(f"FAIL: {name} {detail}")
        sys.exit(1)
    print(f"ok: {name}")


class WS:
    def __init__(self, path, cookie=None, origin=ORIGIN, timeout=10):
        self.sock = socket.create_connection((WS_HOST, WS_PORT), timeout=10)
        key = base64.b64encode(os.urandom(16)).decode()
        lines = [
            f"GET {path} HTTP/1.1",
            f"Host: {WS_HOST}:{WS_PORT}",
            "Upgrade: websocket",
            "Connection: Upgrade",
            f"Sec-WebSocket-Key: {key}",
            "Sec-WebSocket-Version: 13",
        ]
        if cookie:
            lines.append(f"Cookie: {cookie}")
        if origin:
            lines.append(f"Origin: {origin}")
        self.sock.sendall(("\r\n".join(lines) + "\r\n\r\n").encode())
        data = b""
        while b"\r\n\r\n" not in data:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise Err(0, "websocket handshake closed")
            data += chunk
        head, rest = data.split(b"\r\n\r\n", 1)
        status = int(head.split(b"\r\n")[0].split()[1])
        if status != 101:
            self.sock.close()
            raise Err(status, head.decode(errors="replace"))
        self.buf = bytearray(rest)
        self.sock.settimeout(timeout)

    def send_frame(self, opcode, payload):
        header = bytearray([0x80 | opcode])
        n = len(payload)
        mask = os.urandom(4)
        if n < 126:
            header.append(0x80 | n)
        elif n < 65536:
            header.append(0x80 | 126)
            header += struct.pack(">H", n)
        else:
            header.append(0x80 | 127)
            header += struct.pack(">Q", n)
        header += mask
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
        self.sock.sendall(bytes(header) + masked)

    def send_text(self, text):
        self.send_frame(0x1, text.encode())

    def send_binary(self, data):
        self.send_frame(0x2, data)

    def recv_exact(self, n):
        while len(self.buf) < n:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise EOFError("websocket closed")
            self.buf += chunk
        out = bytes(self.buf[:n])
        del self.buf[:n]
        return out

    def recv(self):
        while True:
            b1, b2 = self.recv_exact(2)
            opcode = b1 & 0x0F
            length = b2 & 0x7F
            if length == 126:
                length = struct.unpack(">H", self.recv_exact(2))[0]
            elif length == 127:
                length = struct.unpack(">Q", self.recv_exact(8))[0]
            payload = self.recv_exact(length)
            if opcode == 0x9:
                self.send_frame(0xA, payload)
                continue
            if opcode == 0xA:
                continue
            if opcode == 0x8:
                return ("close", payload)
            if opcode == 0x1:
                return ("text", payload.decode())
            if opcode == 0x2:
                return ("binary", payload)

    def close(self):
        try:
            self.send_frame(0x8, b"")
        except Exception:
            pass
        try:
            self.sock.close()
        except Exception:
            pass


def wait_ws_message(ws, predicate, timeout=15):
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            kind, data = ws.recv()
        except socket.timeout:
            break
        if kind == "close":
            raise Err(0, "ws closed while waiting")
        if kind != "text":
            continue
        message = json.loads(data)
        if predicate(message):
            return message
    return None


# ---------- 默认免密登录 ----------
status, me = call("GET", "/api/me", expect=200)
check("passwordless default (no login required)", me["auth"] == "none" and me["csrfToken"] == "", str(me))

# ---------- 内置本机主机 ----------
status, hosts = call("GET", "/api/hosts", expect=200)
check("local host listed and connected", len(hosts) == 1 and hosts[0]["id"] == "local" and hosts[0]["state"] == "connected", str(hosts))
local = hosts[0]
check("local host rootReal and lsp", local.get("rootReal") == os.path.realpath(WORK) and local.get("lsp") == ["python"], str(local))
status, body = call("POST", "/api/hosts/local/connect", expect=200)
check("connect on local host is no-op", body["state"] == "connected")

# ---------- 文件 API ----------
_, listing = call("GET", "/api/fs/list?host=local&path=", expect=200)
names = {e["name"]: e for e in listing["entries"]}
check("list local root", names["src"]["kind"] == "dir" and "crlf.txt" in names)
check("list non-utf8 name marked", any(e.get("unrepresentable") for e in listing["entries"]))
status, body = call("GET", "/api/fs/list?host=local&path=link_out", expect=403)
check("list symlink outside root forbidden", body["error"]["code"] == "forbidden")
status, body = call("GET", "/api/fs/list?host=local&path=../outside", expect=400)
check("list rejects relative escape", body["error"]["code"] == "invalidRequest")
_, inner = call("GET", "/api/fs/list?host=local&path=link_in", expect=200)
check("list symlink inside root", any(e["name"] == "main.py" for e in inner["entries"]))

_, page = call("GET", "/api/fs/read?host=local&path=src/main.py", expect=200)
check("read local text", page["kind"] == "text" and page["content"] == 'print("hello")\n')
v1 = page["version"]
_, page = call("GET", "/api/fs/read?host=local&path=" + urllib.parse.quote("src/中文.txt"), expect=200)
check("read unicode path", page["content"] == "你好\n")
_, page = call("GET", "/api/fs/read?host=local&path=crlf.txt", expect=200)
check("read crlf normalized", page["eol"] == "crlf" and page["content"] == "a\nb\n")
_, page = call("GET", "/api/fs/read?host=local&path=bin.dat", expect=200)
check("read binary", page["kind"] == "binary")
_, page = call("GET", "/api/fs/read?host=local&path=huge.bin", expect=200)
check("read tooLarge", page["kind"] == "tooLarge")
call("GET", "/api/fs/read?host=local&path=link_file", expect=403)
call("GET", "/api/fs/read?host=local&path=link_out/secret.txt", expect=403)
_, page = call("GET", "/api/fs/read?host=local&path=link_in/main.py", expect=200)
check("read symlink inside root", page["kind"] == "text")

# 写入与冲突
_, saved = call("PUT", "/api/fs/write", {"host": "local", "path": "src/main.py", "content": 'print("v2")\n', "version": v1}, expect=200)
v2 = saved["version"]
check("write local", open(os.path.join(WORK, "src/main.py"), encoding="utf-8").read() == 'print("v2")\n')
status, body = call("PUT", "/api/fs/write", {"host": "local", "path": "src/main.py", "content": "stale\n", "version": v1}, expect=409)
check("local conflict with fresh token", body["error"]["code"] == "conflict" and bool(body.get("version")))
call("PUT", "/api/fs/write", {"host": "local", "path": "src/main.py", "content": "forced\n", "version": body["version"]}, expect=200)
check("local force overwrite", open(os.path.join(WORK, "src/main.py"), encoding="utf-8").read() == "forced\n")
status, body = call("PUT", "/api/fs/write", {"host": "local", "path": "x.txt", "content": "x", "version": "bogus"}, expect=409)
check("local staleVersion", body["error"]["code"] == "staleVersion")
call("PUT", "/api/fs/write", {"host": "local", "path": ".git/config", "content": "x", "version": None}, expect=403)
call("PUT", "/api/fs/write", {"host": "local", "path": "link_out/evil.txt", "content": "x", "version": None}, expect=403)
check("no write outside root", not os.path.exists(os.path.join(OUTSIDE, "evil.txt")))
status, body = call("PUT", "/api/fs/write", {"host": "local", "path": "big2.txt", "content": "a" * (5242880 + 1), "version": None}, expect=413)
check("local tooLarge write", body["error"]["code"] == "tooLarge")

# 目录操作
call("POST", "/api/fs/mkdir", {"host": "local", "path": "newdir"}, expect=200)
call("POST", "/api/fs/new", {"host": "local", "path": "newdir/a.txt"}, expect=200)
call("POST", "/api/fs/rename", {"host": "local", "from": "newdir/a.txt", "to": "newdir/b.txt"}, expect=200)
check("local rename", os.path.isfile(os.path.join(WORK, "newdir/b.txt")))
call("POST", "/api/fs/mkdir", {"host": "local", "path": "link_out/evil_dir"}, expect=403)
check("no mkdir outside root", not os.path.exists(os.path.join(OUTSIDE, "evil_dir")))
status, body = call("POST", "/api/fs/delete", {"host": "local", "path": "newdir"}, expect=409)
check("delete non-empty dir needs recursive", body["error"]["code"] == "notEmpty")
call("POST", "/api/fs/delete", {"host": "local", "path": "newdir", "recursive": True}, expect=200)
call("POST", "/api/fs/delete", {"host": "local", "path": "link_out"}, expect=200)
check("delete symlink removes link only", not os.path.lexists(os.path.join(WORK, "link_out")) and os.path.isfile(os.path.join(OUTSIDE, "secret.txt")))
call("POST", "/api/fs/delete", {"host": "local", "path": ".git/config"}, expect=403)
call("POST", "/api/fs/delete", {"host": "local", "path": ""}, expect=400)

# ---------- 快速打开 ----------
_, files_resp = call("GET", "/api/fs/files?host=local", expect=200)
check("local quick open", "src/main.py" in files_resp["files"] and "search_a.txt" in files_resp["files"], str(files_resp["files"][:8]))

# ---------- WebSocket：搜索、监视 ----------
try:
    WS("/ws", origin="https://evil.example")
    check("ws origin checked (passwordless)", False)
except Err as error:
    check("ws origin checked (passwordless)", error.status == 403, str(error))
ws = WS("/ws", origin=ORIGIN)
ws.send_text(json.dumps({"type": "search.start", "id": "s1", "host": "local",
                         "query": {"text": "needle", "caseSensitive": True}, "limit": 100}))
found = {}
end = None
deadline = time.time() + 20
while time.time() < deadline:
    kind, data = ws.recv()
    if kind != "text":
        continue
    message = json.loads(data)
    if message.get("type") == "search.result" and message.get("id") == "s1":
        found[message["file"]] = message["matches"]
    elif message.get("type") == "search.end" and message.get("id") == "s1":
        end = message
        break
check("local search ends", end is not None, str(end))
check("local search finds files", "search_a.txt" in found and "src/search_b.txt" in found, str(list(found)))
check("local search match", found["search_a.txt"][0]["cols"] == [6, 12], str(found["search_a.txt"][0]))

ws.send_text(json.dumps({"type": "watch.start", "id": "w1", "host": "local", "root": "", "recursive": True}))
time.sleep(0.7)
call("POST", "/api/fs/new", {"host": "local", "path": "watch_new.txt"}, expect=200)
change = wait_ws_message(ws, lambda m: m.get("type") == "watch.change" and m.get("id") == "w1" and "watch_new.txt" in (m.get("paths") or []), timeout=15)
check("local watch.change", change is not None and "watch_new.txt" in change.get("arrived", []), str(change))
ws.send_text(json.dumps({"type": "watch.stop", "id": "w1"}))
time.sleep(0.2)
ws.close()

# ---------- 本机终端 ----------
os.symlink(OUTSIDE, os.path.join(WORK, "link_out2"))
call("POST", "/api/terminal", {"host": "local", "path": "link_out2", "cols": 80, "rows": 24}, expect=403)
call("POST", "/api/terminal", {"host": "local", "path": "../outside", "cols": 80, "rows": 24}, expect=400)
status, body = call("POST", "/api/terminal", {"host": "local", "path": "src", "cols": 80, "rows": 24}, expect=200)
tid = body["id"]
tws = WS(f"/ws/terminal/{tid}", origin=ORIGIN)
kind, data = tws.recv()
while kind == "binary":
    kind, data = tws.recv()
ready = json.loads(data)
check("local terminal.ready", ready.get("type") == "terminal.ready", str(ready))
tws.send_binary(b"pwd; echo E2E-$((6*7))\r")
acc = b""
deadline = time.time() + 20
while time.time() < deadline and b"E2E-42" not in acc:
    try:
        kind, data = tws.recv()
    except socket.timeout:
        break
    if kind == "binary":
        acc += data
    elif kind == "close":
        break
text = acc.decode(errors="replace")
check("local terminal pty output", "E2E-42" in text and os.path.basename(WORK) + "/src" in text, repr(text[-300:]))
tws.send_text(json.dumps({"type": "resize", "cols": 100, "rows": 30}))
time.sleep(0.2)
tws.close()

# ---------- 本机 LSP ----------
lws = WS("/ws/lsp/local/python", origin=ORIGIN)
lws.send_text(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                          "params": {"processId": None, "rootUri": "file://" + WORK, "capabilities": {}}}))
init_resp = wait_ws_message(lws, lambda m: m.get("id") == 1 and "result" in m, timeout=15)
check("local lsp initialize", init_resp is not None and init_resp["result"]["capabilities"].get("hoverProvider") is True, str(init_resp))
lws.send_text(json.dumps({"jsonrpc": "2.0", "method": "initialized", "params": {}}))
uri = "file://" + WORK + "/src/main.py"
lws.send_text(json.dumps({"jsonrpc": "2.0", "method": "textDocument/didOpen",
                          "params": {"textDocument": {"uri": uri, "languageId": "python", "version": 0, "text": "x = 1\n"}}}))
diag = wait_ws_message(lws, lambda m: m.get("method") == "textDocument/publishDiagnostics", timeout=15)
check("local lsp diagnostics", diag is not None and diag["params"]["diagnostics"][0]["message"] == "local fake diagnostic", str(diag))
lws.close()
time.sleep(0.8)


def pid_alive(pid):
    try:
        with open(f"/proc/{pid}/stat", encoding="utf-8") as fh:
            state = fh.read().rsplit(")", 1)[1].split()[0]
        return state != "Z"
    except FileNotFoundError:
        return False


lsp_pid = int(open(os.path.join(TMP, "lsp.pid"), encoding="utf-8").read().strip())
check("local lsp process ended after ws close", not pid_alive(lsp_pid), f"pid={lsp_pid}")

# ---------- 打开任意服务器路径（URL 路径 / ?folder= 的后端 API） ----------
status, resp = call("POST", "/api/hosts/local/open", {"path": OTHER}, expect=200)
check("open directory changes root", resp["host"]["rootReal"] == os.path.realpath(OTHER) and resp.get("file") is None, str(resp))
_, listing = call("GET", "/api/fs/list?host=local&path=", expect=200)
check("list after opening other dir", {e["name"] for e in listing["entries"]} == {"x.txt", "sub"}, str(listing["entries"]))
status, resp = call("POST", "/api/hosts/local/open", {"path": os.path.join(OTHER, "sub", "file.txt")}, expect=200)
check("open file sets parent root and returns relative file", resp["host"]["rootReal"] == os.path.realpath(os.path.join(OTHER, "sub")) and resp.get("file") == "file.txt", str(resp))
_, page = call("GET", "/api/fs/read?host=local&path=file.txt", expect=200)
check("read file after open", page["content"] == "nested file\n")
call("POST", "/api/hosts/local/open", {"path": "../../etc"}, expect=400)
call("POST", "/api/hosts/local/open", {"path": os.path.join(OTHER, "missing")}, expect=404)
_, resp = call("POST", "/api/hosts/local/open", {"path": "/etc"}, expect=200)
_, listing = call("GET", "/api/fs/list?host=local&path=", expect=200)
check("can open arbitrary server dir /etc", any(e["name"] == "passwd" for e in listing["entries"]))
_, resp = call("POST", "/api/hosts/local/open", {"path": "~"}, expect=200)
_, listing = call("GET", "/api/fs/list?host=local&path=", expect=200)
check("open ~ expands home", isinstance(listing["entries"], list))
_, resp = call("POST", "/api/hosts/local/open", {"path": WORK}, expect=200)
check("reopen original work dir", resp["host"]["rootReal"] == os.path.realpath(WORK))
print("ALL_LOCAL_E2E_OK")
PY
PY_STATUS=$?
set -e

if [ "$PY_STATUS" -ne 0 ]; then
  echo "[local-e2e] 校验失败，网关日志：" >&2
  cat "$T/web.log" >&2
  exit "$PY_STATUS"
fi

kill -TERM "$WEB_PID"
wait "$WEB_PID" || true
WEB_PID=""
sleep 0.4
LEFT=$(pgrep -af "winc-web __watch.*$(basename "$T")" || true)
if [ -n "$LEFT" ]; then
  echo "[local-e2e] 退出后仍有残留监视进程：$LEFT" >&2
  exit 1
fi
echo "[local-e2e] PASS"
