#!/bin/bash
# Diagnósticos nativos sobre un bundle ya compilado; nunca instala ni cierra la app.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
exec python3 - "$ROOT" "$@" <<'PY'
import ctypes
import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import signal
import subprocess
import sys
import tempfile
import time


def fail(message):
    raise SystemExit(message)


if len(sys.argv) not in (3, 4) or (len(sys.argv) == 4 and sys.argv[3] != "--with-space-transfers"):
    fail("Uso: ./scripts/e2e.sh <bundle.app/Contents/MacOS/amspace> [--with-space-transfers]")
if sys.platform != "darwin":
    fail("La batería necesita macOS y una sesión gráfica.")
root = Path(sys.argv[1])
binary = Path(sys.argv[2]).expanduser().resolve()
if not binary.is_file() or not os.access(binary, os.X_OK):
    fail("El binario no existe o no es ejecutable.")
try:
    info = plistlib.loads((binary.parent.parent / "Info.plist").read_bytes())
except (OSError, plistlib.InvalidFileException) as error:
    fail(f"Se requiere un bundle empaquetado: {error}")
domain = "io.github.amartinrojarvis.amspace"
if info.get("CFBundleIdentifier") != domain or info.get("CFBundleExecutable") != binary.name:
    fail("El ejecutable no coincide con el bundle de AMSpace.")
# The production engine rejects gestures and placement under Secure Event Input.
# Refuse the scenario rather than misreporting a protected session as lost windows.
secure_input = ctypes.CDLL("/System/Library/Frameworks/Carbon.framework/Carbon").IsSecureEventInputEnabled
secure_input.restype = ctypes.c_ubyte
if secure_input():
    fail("Entrada segura activa: sal del campo protegido antes de ejecutar la batería gráfica.")
with_spaces = len(sys.argv) == 4
if with_spaces:
    running = subprocess.run(["/usr/bin/pgrep", "-x", binary.name], capture_output=True)
    if running.returncode == 0:
        fail("Cierra la app normal antes de --with-space-transfers; el runner no la cerrará.")
    if running.returncode != 1:
        fail("No se ha podido comprobar que la app normal esté cerrada.")

cache = root / ".cache"
cache.mkdir(exist_ok=True)
stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
out = Path(tempfile.mkdtemp(prefix=f"e2e-{stamp}-", dir=cache))
# Los diagnósticos usan rutas .cache relativas: este cwd aísla también sus capturas.
(out / ".cache").mkdir()
archs = subprocess.check_output(["/usr/bin/lipo", "-archs", str(binary)], text=True).strip()
digest = hashlib.sha256()
with binary.open("rb") as handle:
    for chunk in iter(lambda: handle.read(1024 * 1024), b""):
        digest.update(chunk)
metadata = {
    "date_utc": stamp,
    "binary": str(binary),
    "version": info["CFBundleShortVersionString"],
    "build": info["CFBundleVersion"],
    "binary_architectures": archs,
    "host_architecture": platform.machine(),
    "macOS": platform.mac_ver()[0],
    "binary_sha256": digest.hexdigest(),
    "deadline_seconds": 180,
    "space_transfers": with_spaces,
}


def preferences():
    result = subprocess.run(["/usr/bin/defaults", "export", domain, "-"], capture_output=True, timeout=10)
    if result.returncode:
        missing = any(text in result.stderr.lower() for text in (b"does not exist", b"not found"))
        if result.returncode == 1 and missing:
            return {}
        raise RuntimeError("No se ha podido leer el dominio persistente de preferencias.")
    return plistlib.loads(result.stdout)


cases = [
    ("tab-controls", ["--check-tab-controls"]),
    ("localizations-es", ["-app.language", "es", "--check-localizations"]),
    ("localizations-en", ["-app.language", "en", "--check-localizations"]),
    ("settings-colors", ["--check-settings-colors"]),
    ("notice-es", ["-app.language", "es", "--check-notice"]),
    ("notice-en", ["-app.language", "en", "--check-notice"]),
    ("tab-workflows-and-close", ["--check-tab-close"]),
    ("tabs-focus", ["--check-tab-focus"]),
    ("tabs-stacking", ["--check-tab-stacking"]),
    ("tabs-floating-occlusion", ["--check-floating-tabs"]),
    ("tiling-observers", ["--check-tiling-observers"]),
    ("tiling-resize", ["--check-tiling-interaction"]),
    ("first-drag", ["--check-first-drag"] if with_spaces else ["--check-first-drag", "--isolated-first-drag"]),
    ("work-scenes", ["--check-work-scenes"]),
    ("priority-shortcuts", ["--check-priority-shortcuts"]),
]
# Older bundles treat an unknown diagnostic as a normal application launch.
if int(metadata["build"]) >= 163:
    cases.append(("layout-restart", ["--check-layout-restart"]))
if with_spaces:
    cases.append(("tab-groups", ["--check-tab-groups"]))
    # --check-space-transfer requires the pre-27.3 bridge. Never run the
    # legacy title drag as a substitute for the production keyboard route.
    if tuple(map(int, metadata["macOS"].split(".")[:2])) >= (27, 3):
        cases.append(("dock-transfer", ["--check-manual-transfer", "--dock-fixture", "--custom-title-fixture"]))
    else:
        cases.append(("space-transfer", ["--check-space-transfer"]))
results = []
try:
    before = preferences()
    prefs_error = None
except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired) as error:
    before = None
    prefs_error = str(error)

def input_trace_error(log):
    rows, counts = [], {}
    for line in log.read_bytes().splitlines():
        if line.startswith(b"AMSPACE_TRACE "):
            rows.append(json.loads(line.split(b" ", 1)[1]))
        elif line.startswith(b"AMSPACE_COUNTS "):
            counts = json.loads(line.split(b" ", 1)[1])
    dropped = [row["source"] for row in rows if "dropped_ns" in row]
    expected = ["Press", "Release", "Press"] + ["Press", "Release"] * 4 + [
        "Release", "TabDrag", "TabControl"
    ]
    # One expired tab sequence and two completed pans with/without a nested turn.
    if dropped != expected or (counts.get("mouse_park"), counts.get("tab_park")) != (1, 3):
        return f"Traza de reentrada incorrecta: descartes={dropped}, contadores={counts}"
    return None


for name, args in cases:
    started = time.monotonic()
    status = "FAIL"
    detail = ""
    process = None
    try:
        log_path = out / f"{name}.log"
        env = {**os.environ, "AMSPACE_TRACE_TILING": "1"} if name == "tab-controls" else None
        with log_path.open("wb") as log:
            process = subprocess.Popen([str(binary), *args], cwd=out, stdout=log,
                                       stderr=subprocess.STDOUT, start_new_session=True, env=env)
            try:
                code = process.wait(timeout=metadata["deadline_seconds"])
                status = "PASS" if code == 0 else "FAIL"
                detail = f"exit={code}"
            except subprocess.TimeoutExpired:
                detail = "deadline excedido"
        if status == "PASS" and name == "tab-controls":
            error = input_trace_error(log_path)
            if error:
                status, detail = "FAIL", error
    except (OSError, ValueError) as error:
        status = "FAIL"
        detail = str(error)
    finally:
        if process is not None:
            # Solo el grupo creado por este caso: incluye sus fixtures, no la app instalada.
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            process.wait()
    row = {"case": name, "status": status, "seconds": round(time.monotonic() - started, 2), "detail": detail}
    results.append(row)
    print(f"{status} {name}: {detail} ({row['seconds']}s)", flush=True)

try:
    after = preferences()
    if before is None:
        raise RuntimeError(prefs_error)
    changed = sorted(key for key in before.keys() | after.keys() if (key in before) != (key in after) or before.get(key) != after.get(key))
    prefs_status = "FAIL" if changed else "PASS"
    # Solo nombres de claves; ni valores ni snapshots persistentes en el informe.
    prefs_detail = f"Claves modificadas: {', '.join(changed)}" if changed else "Dominio persistente idéntico; sin excepciones."
except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired) as error:
    prefs_status, prefs_detail = "FAIL", str(error)
results.append({"case": "persistent-preferences", "status": prefs_status, "detail": prefs_detail})
(out / ".cache").rename(out / "captures")
passed = all(row["status"] == "PASS" for row in results)
report = {"metadata": metadata, "results": results, "status": "PASS" if passed else "FAIL"}
(out / "report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
lines = [f"AMSpace {metadata['version']} build {metadata['build']} · {stamp}",
         f"Binario: {binary}", f"SHA-256: {metadata['binary_sha256']}",
         f"macOS {metadata['macOS']} · anfitrión {metadata['host_architecture']} · bundle {archs}",
         *[f"{r['status']} {r['case']}: {r['detail']}" for r in results],
         f"RESULTADO GLOBAL: {report['status']}", "Capturas propias: captures/; logs por caso; sin snapshots de preferencias."]
(out / "report.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
print(f"{prefs_status} persistent-preferences: {prefs_detail}")
print(f"RESULTADO GLOBAL: {report['status']} · {out}")
sys.exit(0 if passed else 1)
PY
