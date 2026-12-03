#!/usr/bin/env python3
"""Build a Finder-launchable macOS app with the workspace's locked dependencies."""

import argparse
import ctypes
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[2]
EXECUTABLE = "open-360-link-gui"
BUNDLE_ID = "org.gimbaldesk.open-360-link"


def build_gui():
    command = [
        "cargo", "build", "--locked", "--release", "--package", EXECUTABLE,
        "--bin", EXECUTABLE, "--message-format=json-render-diagnostics",
    ]
    messages = subprocess.check_output(command, cwd=ROOT, text=True)
    for line in messages.splitlines():
        event = json.loads(line)
        if (event["reason"] == "compiler-artifact" and event["target"]["name"] == EXECUTABLE
                and event["executable"]):
            # Cargo reports the executable even with a custom target directory.
            version = event["package_id"].rsplit("#", 1)[-1].rsplit("@", 1)[-1]
            return Path(event["executable"]), version
    raise SystemExit("Cargo did not report the GUI executable.")


def source_revision():
    if not (ROOT / ".git").exists() or not shutil.which("git"):
        return None
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    dirty = subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT)
    return revision + ("-dirty" if dirty else "")


def publish(staged, output):
    # renamex_np exchanges two bundles on the same filesystem atomically.
    # Refuse to replace an unrelated file, directory, or symlink.
    flags = 4  # RENAME_EXCL
    if output.is_symlink() or output.exists():
        info = output / "Contents" / "Info.plist"
        if output.is_symlink() or not info.is_file():
            raise SystemExit(f"Destination already exists: {output}")
        with info.open("rb") as handle:
            metadata = plistlib.load(handle)
        if metadata.get("CFBundleIdentifier") != BUNDLE_ID or metadata.get("CFBundleExecutable") != EXECUTABLE:
            raise SystemExit(f"Destination belongs to a different app: {output}")
        flags = 2  # RENAME_SWAP
    rename = ctypes.CDLL(None, use_errno=True).renamex_np
    rename.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_uint]
    rename.restype = ctypes.c_int
    if rename(os.fsencode(staged), os.fsencode(output), flags) != 0:
        code = ctypes.get_errno()
        raise OSError(code, os.strerror(code), str(output))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "dist" / "Open 360 Link.app",
                        help="destination .app (default: dist/Open 360 Link.app)")
    output = parser.parse_args().output.expanduser().absolute()
    if sys.platform != "darwin" or output.suffix != ".app":
        parser.error("Build on macOS and choose an output path ending in .app.")

    binary, version = build_gui()
    revision = source_revision()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as stage:
        app = Path(stage) / output.name
        contents = app / "Contents"
        (contents / "MacOS").mkdir(parents=True)
        (contents / "Resources").mkdir()
        shutil.copy2(binary, contents / "MacOS" / EXECUTABLE)
        shutil.copy2(ROOT / "assets/orbit-lens.icns", contents / "Resources")
        metadata = {
            "CFBundleExecutable": EXECUTABLE,
            "CFBundleIdentifier": BUNDLE_ID,
            "CFBundleIconFile": "orbit-lens.icns",
            "CFBundleName": "Open 360 Link",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": version,
            "CFBundleVersion": version.split("-", 1)[0].split("+", 1)[0],
            "NSCameraUsageDescription": "Show live video from your selected webcam.",
            "NSHighResolutionCapable": True,
        }
        if revision:
            metadata["GimbalDeskSourceRevision"] = revision
        with (contents / "Info.plist").open("wb") as handle:
            plistlib.dump(metadata, handle)
        subprocess.run(["codesign", "--force", "--sign", "-", app], check=True)
        subprocess.run(["codesign", "--verify", "--strict", app], check=True)
        publish(app, output)
    print(output)


if __name__ == "__main__":
    main()
