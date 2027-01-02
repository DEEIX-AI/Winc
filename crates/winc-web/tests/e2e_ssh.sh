#!/usr/bin/env bash
# 本地端到端冒烟测试：用当前用户启动一个临时 sshd（仅 127.0.0.1 高位端口），
# 让 winc-web 走完整的 SSH → 部署 winc-server → 解析根目录 → HTTP/WS API 流程。
# 覆盖阶段 1（认证、连接、文件/目录）与阶段 2/3（搜索、监视、终端、LSP、快速打开、端口转发、主机状态广播）。
#
# 依赖：openssh（sshd/ssh-keygen/ssh-keyscan）、python3、已构建的 winc-web（gateway profile）
# 以及 Linux x86_64 的 winc-server 代理资产。
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
BIN=${WINC_WEB_BIN:-$ROOT/target/gateway/winc-web}
AGENTS=${WINC_WEB_AGENTS:-$ROOT/crates/winc-web/assets/agents}
SSHD=${SSHD:-/usr/sbin/sshd}
SSH_PORT=${E2E_SSH_PORT:-2222}
WEB_PORT=${E2E_WEB_PORT:-18090}
ECHO_PORT=${E2E_ECHO_PORT:-19001}
USER_NAME=$(id -un)

if [ ! -x "$BIN" ]; then
  echo "找不到 $BIN；先运行 cargo build --profile gateway -p winc-web" >&2
  exit 1
fi
if [ ! -x "$SSHD" ]; then
  echo "找不到 sshd（$SSHD）" >&2
  exit 1
fi

T=$(mktemp -d /tmp/winc-web-e2e-XXXXXX)
WEB_PID=""
SSHD_PID=""
ECHO_PID=""
cleanup() {
  for pid in "$WEB_PID" "$ECHO_PID" "$SSHD_PID"; do
    if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
      kill -TERM "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    fi
  done
  rm -rf "$T"
}
trap cleanup EXIT

echo "[e2e] workdir: $T"

# ---------- 临时 sshd ----------
ssh-keygen -q -t ed25519 -N '' -f "$T/host_key"
ssh-keygen -q -t ed25519 -N '' -f "$T/client_key"
cp "$T/client_key.pub" "$T/authorized_keys"
chmod 600 "$T/authorized_keys"
cat > "$T/sshd_config" <<EOF
Port $SSH_PORT
ListenAddress 127.0.0.1
HostKey $T/host_key
PidFile $T/sshd.pid
AuthorizedKeysFile $T/authorized_keys
PubkeyAuthentication yes
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
StrictModes no
LogLevel ERROR
EOF
"$SSHD" -D -f "$T/sshd_config" -e > "$T/sshd.log" 2>&1 &
SSHD_PID=$!
for _ in $(seq 1 50); do
  if (exec 3<>"/dev/tcp/127.0.0.1/$SSH_PORT") 2>/dev/null; then break; fi
  sleep 0.1
done
if ! kill -0 "$SSHD_PID" 2>/dev/null; then
  echo "[e2e] sshd 启动失败：" >&2
  cat "$T/sshd.log" >&2
  exit 1
fi
echo "[e2e] sshd listening on 127.0.0.1:$SSH_PORT"

# ---------- 给网关用的 ssh 配置（经 PATH 里的包装脚本固定 -F，不改用户 ~/.ssh） ----------
cat > "$T/ssh_config" <<EOF
Host winc-e2e
  HostName 127.0.0.1
  Port $SSH_PORT
  User $USER_NAME
  IdentityFile $T/client_key
  IdentitiesOnly yes
  UserKnownHostsFile $T/known_hosts
  StrictHostKeyChecking yes

Host winc-bad
  HostName 127.0.0.1
  Port 1
  User $USER_NAME
  IdentityFile $T/client_key
  IdentitiesOnly yes
  UserKnownHostsFile $T/known_hosts
  StrictHostKeyChecking yes
EOF
chmod 600 "$T/ssh_config"
if command -v ssh-keyscan >/dev/null 2>&1; then
  ssh-keyscan -p "$SSH_PORT" -t ed25519 127.0.0.1 > "$T/known_hosts" 2>/dev/null
else
  ssh -i "$T/client_key" -p "$SSH_PORT" -o StrictHostKeyChecking=accept-new \
    -o UserKnownHostsFile="$T/known_hosts" "$USER_NAME@127.0.0.1" true
fi
chmod 600 "$T/known_hosts"
mkdir -p "$T/bin"
REAL_SSH=$(command -v ssh)
cat > "$T/bin/ssh" <<EOF
#!/bin/sh
exec "$REAL_SSH" -F "$T/ssh_config" "\$@"
EOF
chmod +x "$T/bin/ssh"

# ---------- 远端工作区与根外目录 ----------
WORK="$T/work"
OUTSIDE="$T/outside"
mkdir -p "$WORK/src/nested" "$WORK/.git" "$OUTSIDE/dir"
printf 'print("hello")\n' > "$WORK/src/main.py"
printf 'a\r\nb\r\n' > "$WORK/crlf.txt"
printf 'a\0b' > "$WORK/bin.dat"
printf '你好\n' > "$WORK/src/中文.txt"
printf '[core]\n' > "$WORK/.git/config"
printf 'first needle line\nsecond line\n' > "$WORK/search_a.txt"
printf 'needle in src\n' > "$WORK/src/search_b.txt"
printf 'secret\n' > "$OUTSIDE/secret.txt"
ln -s "$OUTSIDE/secret.txt" "$WORK/link_file"
ln -s "$OUTSIDE" "$WORK/link_out"
ln -s "$WORK/src" "$WORK/link_in"
printf 'x' > "$WORK/"$'bad\xffname'
python3 -c "open('$WORK/huge.bin','wb').write(b'a' * (6 * 1024 * 1024))"

# ---------- 假的 LSP 服务器（验证逐帧代理、反向请求、诊断通知与进程生命周期） ----------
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
    length = int(headers["content-length"])
    return json.loads(sys.stdin.buffer.read(length).decode())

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
        send({
            "jsonrpc": "2.0",
            "id": msg["id"],
            "result": {"capabilities": {"textDocumentSync": 1, "hoverProvider": True, "completionProvider": {}}},
        })
    elif method == "initialized":
        send({"jsonrpc": "2.0", "id": 9001, "method": "workspace/configuration",
              "params": {"items": [{"section": "fake"}]}})
        send({"jsonrpc": "2.0", "method": "window/logMessage",
              "params": {"type": 3, "message": "fake-lsp-ready"}})
    elif method == "textDocument/didOpen":
        uri = msg["params"]["textDocument"]["uri"]
        send({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
              "params": {"uri": uri, "diagnostics": [{
                  "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 2}},
                  "severity": 2, "message": "fake diagnostic"}]}})
    elif "id" in msg:
        send({"jsonrpc": "2.0", "id": msg["id"], "result": None})
PYEOF

# ---------- 回显服务器（用于验证端口转发） ----------
cat > "$T/echo_server.py" <<'PYEOF'
import socket

server = socket.socket()
server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
server.bind(("127.0.0.1", int(__import__("sys").argv[1])))
server.listen(16)
while True:
    conn, _ = server.accept()
    try:
        while True:
            data = conn.recv(4096)
            if not data:
                break
            conn.sendall(data)
    finally:
        conn.close()
PYEOF
python3 "$T/echo_server.py" "$ECHO_PORT" >/dev/null 2>&1 &
ECHO_PID=$!
for _ in $(seq 1 50); do
  if (exec 3<>"/dev/tcp/127.0.0.1/$ECHO_PORT") 2>/dev/null; then break; fi
  sleep 0.1
done

# ---------- 网关配置 ----------
cat > "$T/config.toml" <<EOF
listen = "127.0.0.1:$WEB_PORT"
agents_dir = "$AGENTS"

[local]
enabled = false

[auth]
cookie_secure = false

[limits]
max_file_bytes = 5242880
max_list_entries = 2000
version_ttl_secs = 3600
max_search_matches = 5000
max_searches_per_host = 2
max_terminals = 8
max_lsp_per_host = 8
watch_debounce_ms = 120
max_quick_open_files = 20000

[[hosts]]
id = "local"
label = "Local SSH"
target = "winc-e2e"
root = "$WORK"
server_dir = "$T/server"

[hosts.lsp.fake]
program = "python3"
args = ["$T/fake_lsp.py", "$T/lsp.pid"]

[hosts.lsp.fake.env]
E2E_FAKE_LSP = "1"

[[hosts.forward_ports]]
host = "localhost"
port = $ECHO_PORT

[[hosts]]
id = "badhost"
label = "Bad Host"
target = "winc-bad"
root = "/tmp"
server_dir = "$T/server-bad"
EOF
printf 'e2e-pass\ne2e-pass\n' | "$BIN" passwd --config "$T/config.toml" >/dev/null

PATH="$T/bin:$PATH" "$BIN" --config "$T/config.toml" > "$T/web.log" 2>&1 &
WEB_PID=$!
for _ in $(seq 1 50); do
  if (exec 3<>"/dev/tcp/127.0.0.1/$WEB_PORT") 2>/dev/null; then break; fi
  sleep 0.1
done
if ! kill -0 "$WEB_PID" 2>/dev/null; then
  echo "[e2e] winc-web 启动失败：" >&2
  cat "$T/web.log" >&2
  exit 1
fi
echo "[e2e] winc-web listening on 127.0.0.1:$WEB_PORT"

# ---------- API 流程校验 ----------
set +e
E2E_BASE="http://127.0.0.1:$WEB_PORT" \
E2E_WS_HOST="127.0.0.1" \
E2E_WS_PORT="$WEB_PORT" \
E2E_WORK="$WORK" \
E2E_OUTSIDE="$OUTSIDE" \
E2E_TMP="$T" \
E2E_ECHO_PORT="$ECHO_PORT" \
python3 - <<'PY'
import base64
import http.cookiejar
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
OUTSIDE = os.environ["E2E_OUTSIDE"]
TMP = os.environ["E2E_TMP"]
ECHO_PORT = int(os.environ["E2E_ECHO_PORT"])
ORIGIN = f"http://{WS_HOST}:{WS_PORT}"

jar = http.cookiejar.CookieJar()
opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
csrf = ""
cookie_header = ""


class Err(Exception):
    def __init__(self, status, body):
        super().__init__(f"HTTP {status}: {body}")
        self.status = status
        self.body = body


def call(method, path, body=None, headers=None, expect=None, send_csrf=True):
    data = None
    hdrs = dict(headers or {})
    if body is not None:
        data = json.dumps(body).encode()
        hdrs.setdefault("content-type", "application/json")
    if send_csrf and method not in ("GET", "HEAD") and csrf:
        hdrs["x-csrf-token"] = csrf
    req = urllib.request.Request(BASE + path, data=data, headers=hdrs, method=method)
    try:
        with opener.open(req, timeout=90) as resp:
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
    """最小 WebSocket 客户端（文本/二进制/自动回 Pong，足够测试网关的 WS 端点）。"""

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


# ---------- 认证 ----------
call("GET", "/api/me", expect=401)
call("POST", "/api/login", {"password": "wrong"}, expect=401)
status, body = call("POST", "/api/login", {"password": "e2e-pass"}, expect=200)
csrf = body["csrfToken"]
cookie_header = "; ".join(f"{c.name}={c.value}" for c in jar)
check("login returns csrf and cookie", bool(csrf) and "winc_web_session=" in cookie_header)
status, me = call("GET", "/api/me", expect=200)
check("me", me["csrfToken"] == csrf and me["auth"] == "password")

status, hosts = call("GET", "/api/hosts", expect=200)
check("hosts listed", len(hosts) == 2 and hosts[0]["id"] == "local" and hosts[0]["state"] == "disconnected")

status, body = call("GET", "/api/fs/list?host=local&path=", expect=503)
check("notConnected before connect", body["error"]["code"] == "notConnected")

status, body = call("POST", "/api/hosts/local/connect", expect=403, send_csrf=False)
check("csrf enforced", body["error"]["code"] == "forbidden")

# ---------- 连接（部署 winc-server、登记、解析根目录、端口转发） ----------
status, body = call("POST", "/api/hosts/local/connect", expect=200)
check("connect triggered", body["state"] in ("connecting", "connected"))
deadline = time.time() + 120
state = None
while time.time() < deadline:
    _, hosts = call("GET", "/api/hosts", expect=200)
    host = [h for h in hosts if h["id"] == "local"][0]
    state = host["state"]
    if state == "connected":
        break
    if state == "error":
        print("FAIL: connect error:", host.get("error"))
        sys.exit(1)
    time.sleep(0.5)
check("host connected over ssh", state == "connected", f"state={state}")
_, hosts = call("GET", "/api/hosts", expect=200)
local = [h for h in hosts if h["id"] == "local"][0]
check("host reports rootReal and lsp whitelist", local.get("rootReal") == WORK and local.get("lsp") == ["fake"], str(local))

# 端口转发
forwards = local.get("forwards") or []
check("port forward listed", len(forwards) == 1 and forwards[0]["port"] == ECHO_PORT, str(forwards))
if forwards:
    local_port = forwards[0]["local"]
    sock = socket.create_connection(("127.0.0.1", local_port), timeout=10)
    sock.sendall(b"ping-through-forward")
    sock.settimeout(10)
    echoed = sock.recv(64)
    sock.close()
    check("port forward echoes data", echoed == b"ping-through-forward", repr(echoed))

# ---------- 文件树 ----------
_, listing = call("GET", "/api/fs/list?host=local&path=", expect=200)
names = {e["name"]: e for e in listing["entries"]}
check("list root has src dir", names["src"]["kind"] == "dir")
check("list root has unrepresentable entry", any(e.get("unrepresentable") for e in listing["entries"]))
check("list root not truncated", listing["truncated"] is False)
check("list root hides no regular file", "crlf.txt" in names and names["crlf.txt"]["kind"] == "file")

_, inner = call("GET", "/api/fs/list?host=local&path=link_in", expect=200)
check("list symlink inside root", any(e["name"] == "main.py" for e in inner["entries"]))
_, nested = call("GET", "/api/fs/list?host=local&path=src/nested", expect=200)
check("list empty dir", nested["entries"] == [])

status, body = call("GET", "/api/fs/list?host=local&path=link_out", expect=403)
check("list symlink outside root forbidden", body["error"]["code"] == "forbidden")
status, body = call("GET", "/api/fs/list?host=local&path=link_out/dir", expect=403)
check("list through symlink outside forbidden", body["error"]["code"] == "forbidden")
call("GET", "/api/fs/list?host=local&path=missing", expect=404)
call("GET", "/api/fs/list?host=local&path=src/main.py", expect=400)
call("GET", "/api/fs/list?host=local&path=../outside", expect=400)
call("GET", "/api/fs/list?host=nope&path=", expect=404)
status, body = call("GET", "/api/fs/list?host=local&path=.git", expect=200)
check("list .git allowed", any(e["name"] == "config" for e in body["entries"]))

# ---------- 读取 ----------
_, page = call("GET", "/api/fs/read?host=local&path=" + urllib.parse.quote("src/main.py"), expect=200)
check("read text", page["kind"] == "text" and page["content"] == 'print("hello")\n' and page["eol"] == "lf" and page["bom"] is False)
v1 = page["version"]

_, page = call("GET", "/api/fs/read?host=local&path=" + urllib.parse.quote("src/中文.txt"), expect=200)
check("read unicode path", page["content"] == "你好\n")

_, page = call("GET", "/api/fs/read?host=local&path=crlf.txt", expect=200)
check("read crlf normalized", page["kind"] == "text" and page["content"] == "a\nb\n" and page["eol"] == "crlf")

_, page = call("GET", "/api/fs/read?host=local&path=bin.dat", expect=200)
check("read binary", page["kind"] == "binary" and page["size"] == 3)

_, page = call("GET", "/api/fs/read?host=local&path=huge.bin", expect=200)
check("read tooLarge", page["kind"] == "tooLarge" and page["size"] == 6 * 1024 * 1024)

_, page = call("GET", "/api/fs/read?host=local&path=link_in/main.py", expect=200)
check("read symlink inside root", page["kind"] == "text")
call("GET", "/api/fs/read?host=local&path=link_file", expect=403)
call("GET", "/api/fs/read?host=local&path=link_out/secret.txt", expect=403)
call("GET", "/api/fs/read?host=local&path=missing.txt", expect=404)
call("GET", "/api/fs/read?host=local&path=src", expect=400)

# ---------- 写入与冲突 ----------
path = "src/main.py"
status, saved = call("PUT", "/api/fs/write", {"host": "local", "path": path, "content": 'print("v2")\n', "version": v1}, expect=200)
v2 = saved["version"]
check("write with fresh version", v2 != v1)
check("write landed on disk", open(os.path.join(WORK, path), encoding="utf-8").read() == 'print("v2")\n')

status, body = call("PUT", "/api/fs/write", {"host": "local", "path": path, "content": "stale\n", "version": v1}, expect=409)
check("stale token conflicts", body["error"]["code"] == "conflict" and bool(body.get("version")))
fresh = body["version"]
check("conflict did not overwrite disk", open(os.path.join(WORK, path), encoding="utf-8").read() == 'print("v2")\n')

call("PUT", "/api/fs/write", {"host": "local", "path": path, "content": "forced\n", "version": fresh}, expect=200)
check("force overwrite with fresh token", open(os.path.join(WORK, path), encoding="utf-8").read() == "forced\n")

status, body = call("PUT", "/api/fs/write", {"host": "local", "path": path, "content": "x\n", "version": "deadbeef"}, expect=409)
check("unknown token is staleVersion", body["error"]["code"] == "staleVersion")

status, body = call("PUT", "/api/fs/write", {"host": "local", "path": path, "content": "x\n", "version": None}, expect=409)
check("create on existing returns exists", body["error"]["code"] == "exists")
call("PUT", "/api/fs/write", {"host": "local", "path": "src/new.ts", "content": "const x = 1;\n", "version": None}, expect=200)
check("create new file", os.path.isfile(os.path.join(WORK, "src/new.ts")))

call("PUT", "/api/fs/write", {"host": "local", "path": ".git/config", "content": "x\n", "version": None}, expect=403)
call("PUT", "/api/fs/write", {"host": "local", "path": "link_out/evil.txt", "content": "x\n", "version": None}, expect=403)
check("no write outside root", not os.path.exists(os.path.join(OUTSIDE, "evil.txt")))
status, body = call("PUT", "/api/fs/write", {"host": "local", "path": "src/huge2.txt", "content": "a" * (5242880 + 1), "version": None}, expect=413)
check("too large content rejected", body["error"]["code"] == "tooLarge")
call("PUT", "/api/fs/write", {"host": "local", "path": "../outside/evil.txt", "content": "x\n", "version": None}, expect=400)

# ---------- 目录操作 ----------
call("POST", "/api/fs/mkdir", {"host": "local", "path": "newdir"}, expect=200)
check("mkdir", os.path.isdir(os.path.join(WORK, "newdir")))
status, body = call("POST", "/api/fs/mkdir", {"host": "local", "path": "newdir"}, expect=409)
check("mkdir exists", body["error"]["code"] == "exists")
call("POST", "/api/fs/new", {"host": "local", "path": "newdir/a.txt"}, expect=200)
check("new file", os.path.isfile(os.path.join(WORK, "newdir/a.txt")))
call("POST", "/api/fs/new", {"host": "local", "path": "newdir/a.txt"}, expect=409)
call("POST", "/api/fs/mkdir", {"host": "local", "path": "link_out/evil_dir"}, expect=403)
check("no mkdir outside root", not os.path.exists(os.path.join(OUTSIDE, "evil_dir")))
call("POST", "/api/fs/mkdir", {"host": "local", "path": "missing/a"}, expect=404)
call("POST", "/api/fs/new", {"host": "local", "path": ".git/evil"}, expect=403)

call("POST", "/api/fs/rename", {"host": "local", "from": "newdir/a.txt", "to": "newdir/b.txt"}, expect=200)
check("rename", os.path.isfile(os.path.join(WORK, "newdir/b.txt")) and not os.path.exists(os.path.join(WORK, "newdir/a.txt")))
with open(os.path.join(WORK, "newdir/c.txt"), "w", encoding="utf-8") as fh:
    fh.write("keep")
status, body = call("POST", "/api/fs/rename", {"host": "local", "from": "newdir/b.txt", "to": "newdir/c.txt"}, expect=409)
check("rename exists without overwrite", body["error"]["code"] == "exists")
call("POST", "/api/fs/rename", {"host": "local", "from": "newdir/b.txt", "to": "newdir/c.txt", "overwrite": True}, expect=200)
check("rename overwrite", not os.path.exists(os.path.join(WORK, "newdir/b.txt")))
call("POST", "/api/fs/rename", {"host": "local", "from": "newdir/c.txt", "to": "link_out/evil.txt"}, expect=403)
check("no rename outside root", not os.path.exists(os.path.join(OUTSIDE, "evil.txt")))
call("POST", "/api/fs/rename", {"host": "local", "from": "newdir/c.txt", "to": ".git/evil"}, expect=403)
call("POST", "/api/fs/rename", {"host": "local", "from": "missing", "to": "x"}, expect=404)

call("POST", "/api/fs/mkdir", {"host": "local", "path": "d1"}, expect=200)
call("POST", "/api/fs/mkdir", {"host": "local", "path": "d1/d2"}, expect=200)
call("POST", "/api/fs/rename", {"host": "local", "from": "d1", "to": "d1/d2/x"}, expect=400)
status, body = call("POST", "/api/fs/delete", {"host": "local", "path": "d1"}, expect=409)
check("delete non-empty dir needs recursive", body["error"]["code"] == "notEmpty")
call("POST", "/api/fs/delete", {"host": "local", "path": "d1", "recursive": True}, expect=200)
check("recursive delete", not os.path.exists(os.path.join(WORK, "d1")))

call("POST", "/api/fs/delete", {"host": "local", "path": "link_out"}, expect=200)
check("delete symlink removes link only", not os.path.lexists(os.path.join(WORK, "link_out")) and os.path.isdir(os.path.join(OUTSIDE, "dir")) and os.path.isfile(os.path.join(OUTSIDE, "secret.txt")))
call("POST", "/api/fs/delete", {"host": "local", "path": ".git/config"}, expect=403)
check(".git delete blocked", os.path.isfile(os.path.join(WORK, ".git/config")))
call("POST", "/api/fs/delete", {"host": "local", "path": ""}, expect=400)
call("POST", "/api/fs/delete", {"host": "local", "path": "src/never.txt"}, expect=404)
call("POST", "/api/fs/delete", {"host": "local", "path": "crlf.txt"}, expect=200)
check("delete file", not os.path.exists(os.path.join(WORK, "crlf.txt")))

# ======================================================================
# 阶段 2/3：快速打开、WebSocket 搜索/监视/主机状态、终端、LSP
# ======================================================================

# ---------- 快速打开 ----------
_, files_resp = call("GET", "/api/fs/files?host=local", expect=200)
check("quick open lists files", "search_a.txt" in files_resp["files"] and "src/main.py" in files_resp["files"] and files_resp["truncated"] is False, str(files_resp["files"][:10]))
call("GET", "/api/fs/files?host=nope", expect=404)

# ---------- WebSocket 认证与 Origin ----------
try:
    WS("/ws", cookie=None, origin=ORIGIN)
    check("ws requires auth", False)
except Err as error:
    check("ws requires auth", error.status == 401, str(error))
try:
    WS("/ws", cookie=cookie_header, origin="https://evil.example")
    check("ws origin checked", False)
except Err as error:
    check("ws origin checked", error.status == 403, str(error))

ws = WS("/ws", cookie=cookie_header, origin=ORIGIN)

# ---------- 搜索 ----------
ws.send_text(json.dumps({
    "type": "search.start", "id": "s1", "host": "local",
    "query": {"text": "needle", "caseSensitive": True}, "limit": 100,
}))
found = {}
search_end = None
deadline = time.time() + 20
while time.time() < deadline:
    kind, data = ws.recv()
    if kind != "text":
        continue
    message = json.loads(data)
    if message.get("type") == "search.result" and message.get("id") == "s1":
        found[message["file"]] = message["matches"]
    elif message.get("type") == "search.end" and message.get("id") == "s1":
        search_end = message
        break
    elif message.get("type") == "search.error" and message.get("id") == "s1":
        print("FAIL: search error", message)
        sys.exit(1)
check("search ends", search_end is not None and search_end.get("type") == "search.end", str(search_end))
check("search finds both files", "search_a.txt" in found and "src/search_b.txt" in found, str(list(found)))
match = found["search_a.txt"][0]
check("search match line/cols", match["line"] == 0 and match["cols"] == [6, 12], str(match))
hl = match["highlight"]
hbytes = match["preview"].encode()[hl[0]:hl[1]].decode()
check("search preview highlight", hbytes == "needle", f"{match['preview']!r} {hl}")

# 新的 search.start 会自动取消旧的；取消后仍收到 search.end
ws.send_text(json.dumps({
    "type": "search.start", "id": "s2", "host": "local",
    "query": {"text": "e", "caseSensitive": False}, "limit": 5000,
}))
ws.send_text(json.dumps({"type": "search.cancel", "id": "s2"}))
cancel_end = wait_ws_message(ws, lambda m: m.get("type") in ("search.end", "search.error") and m.get("id") == "s2", timeout=15)
if cancel_end and cancel_end.get("type") == "search.error":
    print("FAIL: search cancel error", cancel_end)
    sys.exit(1)
check("search cancel yields search.end", cancel_end is not None and cancel_end.get("type") == "search.end", str(cancel_end))

# 未知消息类型
ws.send_text(json.dumps({"type": "nope"}))
unknown = wait_ws_message(ws, lambda m: m.get("type") == "error", timeout=5)
check("unknown ws type returns error", unknown is not None and "nope" in unknown.get("message", ""), str(unknown))

# ---------- 监视 ----------
ws.send_text(json.dumps({"type": "watch.start", "id": "w1", "host": "local", "root": "", "recursive": True}))
time.sleep(0.6)
call("POST", "/api/fs/new", {"host": "local", "path": "watch_new.txt"}, expect=200)
change = wait_ws_message(ws, lambda m: m.get("type") == "watch.change" and m.get("id") == "w1" and "watch_new.txt" in (m.get("paths") or []), timeout=15)
check("watch.change for created file", change is not None and "watch_new.txt" in change.get("arrived", []), str(change))
ws.send_text(json.dumps({"type": "watch.stop", "id": "w1"}))
time.sleep(0.2)
ws.send_text(json.dumps({"type": "watch.start", "id": "w2", "host": "local", "root": "src", "recursive": True}))
bad_watch = wait_ws_message(ws, lambda m: m.get("type") == "watch.error" and m.get("id") == "w2", timeout=5)
check("watch rejects non-root path", bad_watch is not None and bad_watch.get("code") == "invalidRequest", str(bad_watch))

# ---------- 主机状态广播（连接失败的第二台主机） ----------
call("POST", "/api/hosts/badhost/connect", expect=200)
states = []
deadline = time.time() + 30
while time.time() < deadline:
    try:
        kind, data = ws.recv()
    except socket.timeout:
        break
    if kind != "text":
        continue
    message = json.loads(data)
    if message.get("type") == "host.state" and message.get("host") == "badhost":
        states.append(message.get("state"))
        if message.get("state") == "error":
            break
check("host.state broadcast for failed host", ("connecting" in states or "error" in states) and states and states[-1] == "error", str(states))
_, hosts = call("GET", "/api/hosts", expect=200)
bad = [h for h in hosts if h["id"] == "badhost"][0]
main = [h for h in hosts if h["id"] == "local"][0]
check("bad host error recorded", bad["state"] == "error" and bool(bad.get("error")), str(bad))
check("main host unaffected", main["state"] == "connected", str(main))
ws.close()

# ---------- 终端 ----------
status, body = call("POST", "/api/terminal", {"host": "local", "path": "../outside", "cols": 80, "rows": 24}, expect=400)
call("POST", "/api/terminal", {"host": "local", "path": "missing-dir", "cols": 80, "rows": 24}, expect=404)
try:
    WS("/ws/terminal/does-not-exist", cookie=cookie_header, origin=ORIGIN)
    check("invalid terminal id rejected", False)
except Err as error:
    check("invalid terminal id rejected", error.status == 404, str(error))

status, body = call("POST", "/api/terminal", {"host": "local", "path": "src", "cols": 80, "rows": 24}, expect=200)
tid = body["id"]
check("terminal session created", bool(tid) and body.get("expires", 0) > 0)
tws = WS(f"/ws/terminal/{tid}", cookie=cookie_header, origin=ORIGIN)
deadline = time.time() + 15
ready = None
while time.time() < deadline:
    kind, data = tws.recv()
    if kind == "text":
        ready = json.loads(data)
        break
check("terminal.ready first", ready is not None and ready.get("type") == "terminal.ready", str(ready))
tws.send_binary(b"echo E2E-$((6*7))\r")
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
check("terminal pty output", b"E2E-42" in acc, repr(acc[-200:]))
tws.send_text(json.dumps({"type": "resize", "cols": 100, "rows": 30}))
time.sleep(0.3)
tws.close()

# ---------- LSP ----------
try:
    WS("/ws/lsp/local/not-configured", cookie=cookie_header, origin=ORIGIN)
    check("lsp whitelist enforced", False)
except Err as error:
    check("lsp whitelist enforced", error.status == 403, str(error))

lws = WS("/ws/lsp/local/fake", cookie=cookie_header, origin=ORIGIN)
lws.send_text(json.dumps({
    "jsonrpc": "2.0", "id": 1, "method": "initialize",
    "params": {"processId": None, "rootUri": "file://" + WORK, "capabilities": {}},
}))
init_resp = wait_ws_message(lws, lambda m: m.get("id") == 1 and "result" in m, timeout=15)
check("lsp initialize roundtrip", init_resp is not None and init_resp["result"]["capabilities"].get("hoverProvider") is True, str(init_resp))
lws.send_text(json.dumps({"jsonrpc": "2.0", "method": "initialized", "params": {}}))
server_req = wait_ws_message(lws, lambda m: m.get("id") == 9001 and m.get("method") == "workspace/configuration", timeout=15)
check("lsp server->client request passthrough", server_req is not None and server_req["params"]["items"][0]["section"] == "fake", str(server_req))
lws.send_text(json.dumps({"jsonrpc": "2.0", "id": 9001, "result": [None]}))
log_msg = wait_ws_message(lws, lambda m: m.get("method") == "window/logMessage", timeout=15)
check("lsp notification passthrough", log_msg is not None and log_msg["params"]["message"] == "fake-lsp-ready", str(log_msg))
uri = "file://" + WORK + "/src/main.py"
lws.send_text(json.dumps({
    "jsonrpc": "2.0", "method": "textDocument/didOpen",
    "params": {"textDocument": {"uri": uri, "languageId": "fake", "version": 0, "text": "x = 1\n"}},
}))
diag = wait_ws_message(lws, lambda m: m.get("method") == "textDocument/publishDiagnostics", timeout=15)
check("lsp diagnostics passthrough", diag is not None and diag["params"]["uri"] == uri and diag["params"]["diagnostics"][0]["message"] == "fake diagnostic", str(diag))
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
check("lsp process ended after ws close", not pid_alive(lsp_pid), f"pid={lsp_pid}")

# ---------- 退出登录 ----------
call("POST", "/api/logout", expect=200)
call("GET", "/api/me", expect=401)
check("logout invalidates session", True)
print("ALL_E2E_OK")
PY
PY_STATUS=$?
set -e

if [ "$PY_STATUS" -ne 0 ]; then
  echo "[e2e] API 校验失败，网关日志：" >&2
  cat "$T/web.log" >&2
  exit "$PY_STATUS"
fi

# ---------- 已部署代理与进程清理 ----------
DEPLOYED=$(find "$T/server" -name 'winc-server' -type f 2>/dev/null | head -1)
if [ -z "$DEPLOYED" ]; then
  echo "[e2e] 远端没有部署 winc-server" >&2
  cat "$T/web.log" >&2
  exit 1
fi
echo "[e2e] deployed agent: $DEPLOYED"

# 正常退出（SIGTERM）后不留下 ssh / winc-server 子进程
kill -TERM "$WEB_PID"
wait "$WEB_PID" || true
WEB_PID=""
sleep 0.5
LEFTOVER=$(pgrep -af "$T/server" || true)
if [ -n "$LEFTOVER" ]; then
  echo "[e2e] 退出后仍有残留进程：" >&2
  echo "$LEFTOVER" >&2
  exit 1
fi
LEFT_SSH=$(pgrep -af 'ssh .*winc-e2e' || true)
if [ -n "$LEFT_SSH" ]; then
  echo "[e2e] 退出后仍有残留 ssh 进程：" >&2
  echo "$LEFT_SSH" >&2
  exit 1
fi
echo "[e2e] PASS"
