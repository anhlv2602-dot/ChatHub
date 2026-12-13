#!/usr/bin/env python3
"""Auto-launch scrcpy whenever an Android device connects via ADB."""

from __future__ import annotations

import datetime
import os
import subprocess
import sys
import time
from typing import Optional

ADB = os.environ.get(
    "ADB", os.path.expanduser("~/Library/Android/sdk/platform-tools/adb")
)
SCRCPY = os.environ.get("SCRCPY", "/opt/homebrew/bin/scrcpy")


def log(msg: str) -> None:
    ts = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    print(f"[{ts}] {msg}", flush=True)


def read_exact(stream, n: int) -> Optional[bytes]:
    chunks: list[bytes] = []
    remaining = n
    while remaining > 0:
        chunk = stream.read(remaining)
        if not chunk:
            return None
        chunks.append(chunk)
        remaining -= len(chunk)
    return b"".join(chunks)


def is_scrcpy_running(serial: str) -> bool:
    res = subprocess.run(
        ["/usr/bin/pgrep", "-f", f"(^|/)scrcpy .*--serial {serial}( |$)"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    return res.returncode == 0


def get_device_model(serial: str) -> str:
    try:
        res = subprocess.run(
            [ADB, "-s", serial, "shell", "getprop", "ro.product.model"],
            capture_output=True,
            text=True,
            timeout=3,
        )
        model = res.stdout.strip()
        if model:
            return model
    except Exception:
        pass
    return "Android"


def launch_scrcpy(serial: str, children: list[subprocess.Popen]) -> None:
    if is_scrcpy_running(serial):
        log(f"scrcpy already running for {serial}; skipping")
        return

    model = get_device_model(serial)
    title = f"{model} ({serial})"
    env = os.environ.copy()
    env["ADB"] = ADB
    env["PATH"] = (
        f"/opt/homebrew/bin:{os.path.dirname(ADB)}:{env.get('PATH', '/usr/bin:/bin')}"
    )

    log(f"Launching scrcpy for {title}")
    proc = subprocess.Popen(
        [
            SCRCPY,
            "--serial",
            serial,
            "--window-title",
            title,
            "--stay-awake",
        ],
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    children.append(proc)


def parse_devices(payload: str) -> set[str]:
    online: set[str] = set()
    for line in payload.splitlines():
        line = line.strip()
        if not line:
            continue
        parts = line.split()
        if len(parts) >= 2 and parts[1] == "device":
            online.add(parts[0])
    return online


def reap_children(children: list[subprocess.Popen]) -> list[subprocess.Popen]:
    return [p for p in children if p.poll() is None]


def main() -> int:
    seen_online: set[str] = set()
    children: list[subprocess.Popen] = []
    log(f"scrcpy-autolaunch started (ADB={ADB}, SCRCPY={SCRCPY})")

    while True:
        children = reap_children(children)
        try:
            subprocess.run(
                [ADB, "start-server"],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=10,
            )
            tracker = subprocess.Popen(
                [ADB, "track-devices"],
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
            )
            assert tracker.stdout is not None

            while True:
                header = read_exact(tracker.stdout, 4)
                if header is None:
                    break
                length = int(header.decode("ascii"), 16)
                payload_bytes = read_exact(tracker.stdout, length) if length > 0 else b""
                if payload_bytes is None:
                    break

                children = reap_children(children)
                current_online = parse_devices(payload_bytes.decode("utf-8", errors="replace"))
                newly_online = sorted(current_online - seen_online)
                disconnected = sorted(seen_online - current_online)

                for serial in disconnected:
                    log(f"Device disconnected: {serial}")

                seen_online = set(current_online)

                for serial in newly_online:
                    log(f"Device connected: {serial}")
                    time.sleep(0.8)
                    launch_scrcpy(serial, children)

            tracker.wait(timeout=5)
        except Exception as exc:
            log(f"Tracker error: {exc}")

        time.sleep(3)


if __name__ == "__main__":
    sys.exit(main())
