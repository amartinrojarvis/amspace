#!/usr/bin/env python3
"""Package a built bundle and sign the archive and feed. Never exports private keys."""
import argparse
import datetime
import hashlib
import os
import plistlib
import re
import stat
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "dist"
APP = DIST / "AMSpace.app"
ACCOUNT = "io.github.amartinrojarvis.amspace"
SIGNER = ROOT / ".cache/sparkle/bin/sign_update"
KEY_LOOKUP = ROOT / ".cache/sparkle/bin/generate_keys"
SPARKLE = "http://www.andymatuschak.org/xml-namespaces/sparkle"


def run(*args):
    return subprocess.check_output([str(a) for a in args], text=True).strip()


def check_bundle_modes(archive):
    """Check what a second account will actually be able to open after extraction."""
    with zipfile.ZipFile(archive) as package:
        for item in package.infolist():
            mode = item.external_attr >> 16
            if not item.filename.startswith("AMSpace.app/") or stat.S_ISLNK(mode):
                continue
            executable = item.is_dir() or mode & 0o100 or item.filename == "AMSpace.app/Contents/MacOS/amspace"
            required = 0o555 if executable else 0o444
            if mode & required != required or mode & 0o022:
                raise SystemExit(f"Permisos incorrectos en el ZIP: {item.filename} ({mode & 0o777:o})")


def notarize(upload, staple_target, profile):
    reply = plistlib.loads(subprocess.check_output([
        "xcrun", "notarytool", "submit", str(upload), "--keychain-profile", profile,
        "--wait", "--timeout", "30m", "--output-format", "plist",
    ]))
    if reply.get("status") != "Accepted":
        raise SystemExit(f"Notarización no aceptada: {reply.get('status')} ({reply.get('id')}).")
    run("xcrun", "stapler", "staple", staple_target)
    run("xcrun", "stapler", "validate", staple_target)


def prepare(*, feed_only=False, with_dmg=False, notary_profile=None):
    identity = os.environ.get("SIGNING_IDENTITY", "")
    if notary_profile is not None:
        if feed_only or not identity or identity == "-" or not notary_profile:
            raise SystemExit("Notarizar requiere SIGNING_IDENTITY y un perfil del Llavero; es incompatible con --feed-only.")
        # Apple's Developer ID Application leaf extension; a development or
        # ad-hoc signed bundle must never be submitted or advertised as notarized.
        run("codesign", "--verify", "-R=anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists", APP)
    if feed_only and with_dmg:
        raise SystemExit("--feed-only conserva el paquete publicado; no se combina con --with-dmg.")
    built = plistlib.loads((APP / "Contents/Info.plist").read_bytes())
    expected = plistlib.loads((ROOT / "assets/Info.plist").read_bytes())
    version = built["CFBundleShortVersionString"]
    cargo = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)[1]
    if built != expected or version != cargo or not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise SystemExit("Versiones desincronizadas: vuelve a compilar el paquete.")
    if run("lipo", "-archs", APP / "Contents/MacOS/amspace") != "arm64":
        raise SystemExit("Se requiere un ejecutable exclusivo para Apple Silicon.")
    run("codesign", "--verify", "--deep", "--strict", APP)
    # Lookup-only mode cannot create or rotate a key. Refuse incompatible
    # signatures before packaging; the private material stays in the Keychain.
    key_args = ["--account", ACCOUNT]
    if run(KEY_LOOKUP, *key_args, "-p") != built["SUPublicEDKey"]:
        raise SystemExit("La clave pública del Llavero no coincide con SUPublicEDKey.")
    if notary_profile:
        with tempfile.TemporaryDirectory(dir=DIST) as directory:
            upload = Path(directory) / "submission.zip"
            run("ditto", "-c", "-k", "--keepParent", APP, upload)
            notarize(upload, APP, notary_profile)
        run("spctl", "--assess", "--type", "execute", APP)
    archive = DIST / "AMSpace-arm64.zip"
    if feed_only:
        with zipfile.ZipFile(archive) as existing:
            if (
                plistlib.loads(existing.read("AMSpace.app/Contents/Info.plist")) != built
                or existing.read("AMSpace.app/Contents/MacOS/amspace")
                != (APP / "Contents/MacOS/amspace").read_bytes()
            ):
                raise SystemExit("El ZIP existente no corresponde al paquete compilado.")
    else:
        run("ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", APP, archive)
        check_bundle_modes(archive)
    signature = run(SIGNER, *key_args, "-p", archive)
    run(SIGNER, *key_args, "--verify", archive, signature)
    ET.register_namespace("sparkle", SPARKLE)
    rss = ET.Element("rss", version="2.0")
    channel = ET.SubElement(rss, "channel")
    ET.SubElement(channel, "title").text = "AMSpace"
    ET.SubElement(channel, "link").text = "https://github.com/amartinrojarvis/amspace"
    ET.SubElement(channel, "language").text = "es"
    item = ET.SubElement(channel, "item")
    ET.SubElement(item, "title").text = "AMSpace " + version
    ET.SubElement(item, "pubDate").text = datetime.datetime.now(datetime.timezone.utc).strftime("%a, %d %b %Y %H:%M:%S +0000")
    ET.SubElement(item, "description", {f"{{{SPARKLE}}}format": "plain-text"}).text = (ROOT / "docs/RELEASE_NOTES.md").read_text()
    ET.SubElement(item, f"{{{SPARKLE}}}minimumSystemVersion").text = built["LSMinimumSystemVersion"]
    ET.SubElement(item, f"{{{SPARKLE}}}hardwareRequirements").text = "arm64"
    ET.SubElement(item, "enclosure", {
        "url": f"https://raw.githubusercontent.com/amartinrojarvis/amspace/updates/{version}/AMSpace-arm64.zip",
        "length": str(archive.stat().st_size),
        "type": "application/octet-stream",
        f"{{{SPARKLE}}}version": built["CFBundleVersion"],
        f"{{{SPARKLE}}}shortVersionString": version,
        f"{{{SPARKLE}}}edSignature": signature,
    })
    # Older Intel installations can still receive their last compatible update.
    legacy = ROOT / "assets/last-intel-appcast.xml"
    run(SIGNER, *key_args, "--verify", legacy)
    previous = ET.parse(legacy).find("channel/item")
    if previous is None or previous.find("enclosure").get(f"{{{SPARKLE}}}version") != "159":
        raise SystemExit("Catálogo Intel incorrecto.")
    channel.append(previous)
    feed = DIST / "appcast.xml"
    ET.ElementTree(rss).write(feed, encoding="utf-8", xml_declaration=True)
    run(SIGNER, *key_args, feed)
    run(SIGNER, *key_args, "--verify", feed)
    artifacts = [archive, feed]
    if with_dmg:
        print(run(ROOT / "scripts/dmg.sh"))
        installer = DIST / "AMSpace-installer.dmg"
        if notary_profile:
            run("codesign", "--force", "--timestamp", "--sign", identity, installer)
            run("codesign", "--verify", "-R=anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists", installer)
            notarize(installer, installer, notary_profile)
        installer_signature = run(SIGNER, *key_args, "-p", installer)
        run(SIGNER, *key_args, "--verify", installer, installer_signature)
        detached = DIST / "AMSpace-installer.dmg.ed25519"
        detached.write_text(installer_signature + "\n")
        artifacts.extend([installer, detached])
    (DIST / "SHA256SUMS.txt").write_text("".join(
        f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n" for p in artifacts
    ))
    print(f"Preparada {version}, build {built['CFBundleVersion']}. ZIP y feed firmados y verificados.")
    if with_dmg:
        print("DMG y firma separada incluidos en SHA256SUMS.txt. Sparkle sigue usando el ZIP.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--feed-only", action="store_true", help="Regenerar el catálogo firmado conservando el ZIP existente.")
    parser.add_argument("--with-dmg", action="store_true", help="Añadir instalador DMG guiado y firma separada; necesita una sesión de Finder.")
    parser.add_argument("--notary-profile", metavar="PERFIL", help="Notarizar y grapar antes de firmar con Sparkle. Usa credenciales preexistentes del Llavero.")
    args = parser.parse_args()
    prepare(feed_only=args.feed_only, with_dmg=args.with_dmg, notary_profile=args.notary_profile)
