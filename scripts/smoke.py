#!/usr/bin/env python3
"""Build and verify one real server process plus two real client processes."""

import os
from pathlib import Path
import queue
import re
import subprocess
import threading


ROOT = Path(__file__).resolve().parents[1]


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=3)


def main():
    subprocess.run(
        ["cargo", "build", "--workspace", "--bins", "--locked", "--offline"],
        cwd=ROOT,
        check=True,
        timeout=120,
    )
    extension = ".exe" if os.name == "nt" else ""
    target = Path(os.environ.get("CARGO_TARGET_DIR", str(ROOT / "target")))
    if not target.is_absolute():
        target = ROOT / target
    server = subprocess.Popen(
        [str(target / "debug" / f"flaremp-server{extension}"), "127.0.0.1:0", "900"],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    clients = []
    try:
        lines = queue.Queue(maxsize=1)
        threading.Thread(target=lambda: lines.put(server.stdout.readline()), daemon=True).start()
        line = lines.get(timeout=5).strip()
        if not line.startswith("FLAREMP_LISTENING "):
            raise RuntimeError(f"server did not announce its listener: {line!r}")
        address = line.split()[1]
        for _ in range(2):
            clients.append(subprocess.Popen(
                [str(target / "debug" / f"flaremp-client{extension}"), address, "45"],
                cwd=ROOT,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            ))
        identities = set()
        for client in clients:
            stdout, stderr = client.communicate(timeout=15)
            if client.returncode != 0:
                raise RuntimeError(f"client failed ({client.returncode}): {stderr}")
            result = re.fullmatch(
                r"FLAREMP_CLIENT entity=(\d+) tick=(\d+) ack=(\d+) visible=(\d+) max_visible=(\d+) x=(-?\d+\.\d+)",
                stdout.strip(),
            )
            if result is None:
                raise RuntimeError(f"unexpected client output: {stdout!r}")
            entity, tick, ack, visible, max_visible = map(int, result.groups()[:5])
            position = float(result.group(6))
            expected_spawn = ((entity - 1) % 16) * 4.0
            expected_delta = 45 * (8.0 / 30.0) * (1 if entity % 2 else -1)
            if ack != 45 or tick < 45 or max_visible != 2 or visible < 1:
                raise AssertionError(f"replication/ack check failed: {stdout.strip()}")
            if abs(position - expected_spawn - expected_delta) > 0.005:
                raise AssertionError(f"movement was not server bounded: {position}")
            identities.add(entity)
            print(stdout.strip())
        if len(identities) != 2:
            raise AssertionError("clients did not receive distinct server identities")
        if server.poll() is not None:
            raise RuntimeError("server exited during the smoke test")
        print("PASS: two independent clients replicated movement through one server.")
    finally:
        for client in clients:
            stop(client)
        stop(server)


if __name__ == "__main__":
    main()
