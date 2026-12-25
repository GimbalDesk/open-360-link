#!/usr/bin/env python3
"""Build a Finder-launchable macOS app or a disk image containing it."""

import argparse
import ctypes
import json
import os
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
EXECUTABLE = "open-360-link-gui"
BUNDLE_ID = "org.gimbaldesk.open-360-link"
MAC_ARCH = {"aarch64-apple-darwin": "arm64", "x86_64-apple-darwin": "x86_64"}


def build_gui(target):
    command = [
        "cargo",
        "build",
        "--locked",
        "--release",
        "--package",
        EXECUTABLE,
        "--bin",
        EXECUTABLE,
        "--message-format=json-render-diagnostics",
    ]
    if target:
        command.extend(["--target", target])
    messages = subprocess.check_output(command, cwd=ROOT, text=True)
    for line in messages.splitlines():
        event = json.loads(line)
        if (
            event["reason"] == "compiler-artifact"
            and event["target"]["name"] == EXECUTABLE
            and event["executable"]
        ):
            # Cargo reports the executable even with a custom target directory.
            version = event["package_id"].rsplit("#", 1)[-1].rsplit("@", 1)[-1]
            return Path(event["executable"]), version
    raise SystemExit("Cargo did not report the GUI executable.")


def source_revision():
    if not (ROOT / ".git").exists() or not shutil.which("git"):
        return None
    revision = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
    ).strip()
    dirty = subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT)
    return revision + ("-dirty" if dirty else "")


def publish_app(staged, output):
    # renamex_np exchanges two bundles on the same filesystem atomically.
    # Refuse to replace an unrelated file, directory, or symlink.
    flags = 4  # RENAME_EXCL
    if output.is_symlink() or output.exists():
        info = output / "Contents" / "Info.plist"
        if output.is_symlink() or not info.is_file():
            raise SystemExit(f"Destination already exists: {output}")
        with info.open("rb") as handle:
            metadata = plistlib.load(handle)
        if (
            metadata.get("CFBundleIdentifier") != BUNDLE_ID
            or metadata.get("CFBundleExecutable") != EXECUTABLE
        ):
            raise SystemExit(f"Destination belongs to a different app: {output}")
        flags = 2  # RENAME_SWAP
    rename = ctypes.CDLL(None, use_errno=True).renamex_np
    rename.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_uint]
    rename.restype = ctypes.c_int
    if rename(os.fsencode(staged), os.fsencode(output), flags) != 0:
        code = ctypes.get_errno()
        raise OSError(code, os.strerror(code), str(output))


def build_disk_image(app, image, arch):
    try:
        from dmgbuild import build_dmg
    except ModuleNotFoundError as error:
        raise SystemExit(
            "Install scripts/ci/dmg/requirements.txt in your packaging environment."
        ) from error

    positions = {app.name: (145, 136), "Applications": (415, 136)}
    build_dmg(
        str(image),
        "Open 360 Link",
        settings={
            # LZMA is available on every Apple Silicon Mac. LZFSE also supports older Intel Macs.
            "format": "ULMO" if arch == "arm64" else "ULFO",
            "files": [str(app)],
            "symlinks": {"Applications": "/Applications"},
            "window_rect": ((160, 140), (560, 280)),
            "background": str(ROOT / "scripts/ci/dmg/background.png"),
            "icon_locations": positions,
            "icon_size": 72,
            "text_size": 14,
            "default_view": "icon-view",
        },
    )
    verify_disk_image(image, app.name, positions)


def verify_disk_image(image, app_name, positions):
    from ds_store import DSStore
    from mac_alias import Alias

    with tempfile.TemporaryDirectory(dir=image.parent) as mount:
        subprocess.run(
            [
                "hdiutil",
                "attach",
                "-verify",
                "-readonly",
                "-nobrowse",
                "-mountpoint",
                mount,
                image,
            ],
            check=True,
        )
        try:
            root = Path(mount)
            subprocess.run(
                ["codesign", "--verify", "--strict", root / app_name], check=True
            )
            if (root / "Applications").readlink() != Path("/Applications"):
                raise ValueError("Invalid Applications shortcut")
            with DSStore.open(str(root / ".DS_Store"), "r") as store:
                for name, position in positions.items():
                    if store[name]["Iloc"] != position:
                        raise ValueError(f"Missing Finder icon position for {name}")
                # Finder resolves its background alias against the mounted volume's file ID.
                alias = Alias.from_bytes(store["."]["icvp"]["backgroundImageAlias"])
                if alias.target.cnid != (root / ".background.tiff").stat().st_ino:
                    raise ValueError(
                        "Finder background alias does not resolve in the disk image"
                    )
        finally:
            subprocess.run(["hdiutil", "detach", mount], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output",
        type=Path,
        default=ROOT / "dist" / "Open 360 Link.app",
        help="destination .app or .dmg (default: dist/Open 360 Link.app)",
    )
    parser.add_argument(
        "--target", choices=MAC_ARCH, help="macOS Rust target (default: native)"
    )
    parser.add_argument(
        "--prebuilt",
        nargs=2,
        metavar=("EXECUTABLE", "VERSION"),
        help="package the GUI and version already verified by the release build",
    )
    parser.add_argument("--sparkle-archive", type=Path)
    parser.add_argument("--sparkle-public-key")
    parser.add_argument("--sparkle-feed")
    parser.add_argument(
        "--sparkle-production",
        action="store_true",
        help="Embed the repository’s public key and official feed for the target architecture",
    )
    args = parser.parse_args()
    if args.sparkle_production:
        if args.sparkle_feed is not None or args.sparkle_public_key is not None:
            parser.error("Production Sparkle settings cannot be overridden.")
        from sparkle_update import FEEDS, PUBLIC_KEY

        args.sparkle_feed = FEEDS[
            MAC_ARCH[args.target] if args.target else platform.machine()
        ]
        args.sparkle_public_key = PUBLIC_KEY
    sparkle = (args.sparkle_archive, args.sparkle_public_key, args.sparkle_feed)
    if any(value is not None for value in sparkle) and not (
        all(sparkle) and args.prebuilt
    ):
        parser.error(
            "Sparkle requires a prebuilt GUI, archive, public key and HTTPS feed."
        )
    output = args.output.expanduser().absolute()
    if sys.platform != "darwin" or output.suffix not in {".app", ".dmg"}:
        parser.error("Build on macOS and choose an output path ending in .app or .dmg.")
    disk_image = output.suffix == ".dmg"
    if disk_image and (
        output.is_symlink() or (output.exists() and not output.is_file())
    ):
        parser.error(f"Cannot replace this destination: {output}")

    if args.prebuilt:
        executable, version = args.prebuilt
        binary = Path(executable)
        if not binary.is_file() or not os.access(binary, os.X_OK):
            parser.error(f"Cannot execute the prebuilt GUI: {binary}")
    else:
        binary, version = build_gui(args.target)
    if disk_image or args.prebuilt:
        arch = MAC_ARCH[args.target] if args.target else platform.machine()
        subprocess.run(["lipo", binary, "-verify_arch", arch], check=True)
    revision = source_revision()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as stage:
        app = (
            Path(stage)
            / "payload"
            / ("Open 360 Link.app" if disk_image else output.name)
        )
        contents = app / "Contents"
        (contents / "MacOS").mkdir(parents=True)
        (contents / "Resources").mkdir()
        shutil.copy2(binary, contents / "MacOS" / EXECUTABLE)
        shutil.copy2(ROOT / "assets/orbit-lens.icns", contents / "Resources")
        # The Homebrew formula also installs the combined font notices by this name.
        shutil.copy2(ROOT / "assets/fonts/Inter-LICENSE.txt", contents / "Resources")
        if args.prebuilt:
            (contents / "Resources" / "install-source").write_text("standalone\n")
        metadata = {
            "CFBundleExecutable": EXECUTABLE,
            "CFBundleIdentifier": BUNDLE_ID,
            "CFBundleIconFile": "orbit-lens.icns",
            "CFBundleName": "Open 360 Link",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": version,
            "CFBundleVersion": version.split("-", 1)[0].split("+", 1)[0],
            "NSCameraUsageDescription": "Show live video from your selected webcam.",
            "NSMicrophoneUsageDescription": "Include microphone audio in your video recordings.",
            "NSHighResolutionCapable": True,
        }
        if all(sparkle):
            from sparkle_update import embed

            embed(contents, metadata, arch, *sparkle)
        if revision:
            metadata["GimbalDeskSourceRevision"] = revision
        with (contents / "Info.plist").open("wb") as handle:
            plistlib.dump(metadata, handle)
        subprocess.run(["codesign", "--force", "--sign", "-", app], check=True)
        subprocess.run(["codesign", "--verify", "--strict", app], check=True)
        if disk_image:
            image = Path(stage) / "release.dmg"
            build_disk_image(app, image, arch)
            image.replace(output)
        else:
            publish_app(app, output)
    print(output)


if __name__ == "__main__":
    main()
