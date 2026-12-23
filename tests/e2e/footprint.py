"""Checks binary size and memory against the budgets in spec 0001 (Linux only).

Usage: footprint.py PATH_TO_BINARY
"""

import asyncio
import os
import subprocess
import sys
import time

STREAMS = 100
MAX_BINARY = 5_000_000
MAX_MEMORY = 10_000_000
PORT = 18081
KEY = "sk-ipsum-footprint-test"
BODY = b'{"model":"lorem-1","stream":true,"messages":[{"role":"user","content":"Hi"}]}'
REQUEST = (
    b"POST /v1/chat/completions HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n"
    b"Authorization: Bearer " + KEY.encode() + b"\r\n"
    b"Content-Length: " + str(len(BODY)).encode() + b"\r\n\r\n" + BODY
)


def peak_memory(pid):
    with open(f"/proc/{pid}/status") as status:
        line = next(line for line in status if line.startswith("VmHWM"))
    return int(line.split()[1]) * 1024


async def stream():
    reader, writer = await asyncio.open_connection("127.0.0.1", PORT)
    writer.write(REQUEST)
    data = await reader.read()
    writer.close()
    assert b"[DONE]" in data, data[:200]


async def load():
    await asyncio.gather(*(stream() for _ in range(STREAMS)))


def main(binary):
    size = os.path.getsize(binary)
    env = {"IPSUM_API_KEY": KEY, "IPSUM_PORT": str(PORT)}
    server = subprocess.Popen([binary], env=env, stdout=subprocess.DEVNULL)
    try:
        for _ in range(50):
            if subprocess.run([binary, "healthcheck"], env=env, capture_output=True).returncode == 0:
                break
            time.sleep(0.1)
        idle = peak_memory(server.pid)
        asyncio.run(load())
        loaded = peak_memory(server.pid)
    finally:
        server.terminate()
        code = server.wait(timeout=15)
    print(f"binary {size / 1e6:.1f} MB, idle {idle / 1e6:.1f} MB, {STREAMS} streams {loaded / 1e6:.1f} MB")
    assert code == 0, f"exit code after SIGTERM: {code}"
    assert size < MAX_BINARY and loaded < MAX_MEMORY, "over budget"


main(sys.argv[1])
