#!/usr/bin/env python3
"""Check cooperative opens with a disposable background-only application on macOS."""
import argparse
import os
from pathlib import Path
import plistlib
import socket
import subprocess
import tempfile
import time
import uuid

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--binary", type=Path, default=Path("dist/AMSpace.app/Contents/MacOS/amspace"))
parser.add_argument("--source-pid", type=int, help="Optional regular source app on a single desktop")
args = parser.parse_args()
binary = args.binary.resolve(strict=True)
fixture = r'''
#import <Foundation/Foundation.h>
int main(void) {
    @autoreleasepool {
        NSString *dir = NSBundle.mainBundle.bundlePath.stringByDeletingLastPathComponent;
        return [@"ok" writeToFile:[dir stringByAppendingPathComponent:@"started"]
                       atomically:YES encoding:NSUTF8StringEncoding error:nil] ? 0 : 1;
    }
}
'''

with tempfile.TemporaryDirectory(prefix="amsp-") as tmp:
    root = Path(tmp)
    env = dict(os.environ, TMPDIR=tmp + "/")
    identifier = "local.amspace.open-" + str(uuid.uuid4())
    app = root / "OpenCheck.app"
    contents = app / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Info.plist").write_bytes(plistlib.dumps(dict(
        CFBundleExecutable="OpenCheck", CFBundleIdentifier=identifier,
        CFBundlePackageType="APPL", CFBundleVersion="1", LSBackgroundOnly=True,
    )))
    subprocess.run(["xcrun", "clang", "-framework", "Foundation", "-x", "objective-c",
                    "-", "-o", contents / "MacOS" / "OpenCheck"], input=fixture, text=True, check=True)
    subprocess.run(["codesign", "--sign", "-", app], check=True)

    def launch(source, case):
        marker = root / "started"
        marker.unlink(missing_ok=True)
        subprocess.run([binary, "--open-from", source, app], env=env, timeout=8, check=True)
        deadline = time.monotonic() + 5
        while not marker.exists() and time.monotonic() < deadline:
            time.sleep(.04)
        if not marker.exists() or marker.read_text() != "ok":
            raise RuntimeError(f"No se abrió la app de prueba en {case}")
        time.sleep(.3)
        print(f"PASS {case}")

    missing = identifier + ".missing"
    launch(missing, "AMSpace ausente")
    with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as receiver:
        receiver.bind(str(root / "io.github.amartinrojarvis.amspace.open"))
        receiver.settimeout(.3)
        launch(missing, "origen desconocido")
        try:
            receiver.recv(512)
        except socket.timeout:
            pass
        else:
            raise RuntimeError("Se envió una pista sin origen válido")
        if args.source_pid is not None:
            launch(str(args.source_pid), "receptor sin respuesta")
            fields = receiver.recv(512).decode().split()
            if (len(fields) != 4 or fields[1] != str(args.source_pid)
                    or int(fields[2]) <= 0 or fields[3] != identifier):
                raise RuntimeError("Pista de origen incorrecta")
            print("PASS origen y destino, sin ruta del documento")
    launch(str(args.source_pid) if args.source_pid else missing, "canal cerrado")
