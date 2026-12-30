#!/usr/bin/env python3
"""Build a Linux tarball, extension ZIP, checksums and optional Debian package."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tarfile
import tempfile
import zipfile


HERE = Path(__file__).resolve().parent
APP = "io.github.z0ddix322.Lunokray"
UUID = "lunokray@z0ddix322.github.io"
LOGO = HERE.parent / "docs/media/lunokray.svg"
ARCHES = {62: ("x86_64", "amd64"), 183: ("aarch64", "arm64")}
TOOL = "lunokray-core"


def copy(src, dest, mode=0o644):
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dest)
    dest.chmod(mode)


def files(src, dest, pattern):
    for path in sorted(src.glob(pattern)):
        if path.is_file():
            copy(path, dest / path.relative_to(src))


def extension(dest, core):
    root = HERE / "gnome"
    metadata = json.loads((root / "metadata.json").read_text())
    if metadata["uuid"] != UUID:
        raise ValueError("Unexpected extension ID")
    for item in ("*.js", "stylesheet.css", "metadata.json", "schemas/*.gschema.xml"):
        files(root, dest, item)
    copy(LOGO, dest / LOGO.name)
    subprocess.run(["glib-compile-schemas", "--strict", dest / "schemas"], check=True)
    if core:
        copy(core, dest / TOOL, 0o755)
    else:
        (dest / TOOL).symlink_to(Path("../../../../lib/lunokray") / TOOL)


def standalone(dest, core):
    copy(HERE / "lunokray", dest / "lunokray", 0o755)
    copy(LOGO, dest / LOGO.name)
    copy(core, dest / TOOL, 0o755)
    for pattern in ("panel/*.py", "panel/kwin/*.js"):
        files(HERE, dest, pattern)


def debian(staging, archive, core, arch, version):
    usr = staging / "usr"
    standalone(usr / "lib/lunokray", core)
    extension(usr / "share/gnome-shell/extensions" / UUID, None)
    (usr / "bin").mkdir()
    (usr / "bin/lunokray").symlink_to("../lib/lunokray/lunokray")
    desktop = APP + ".desktop"
    copy(HERE / "packaging" / desktop, usr / "share/applications" / desktop)
    copy(LOGO, usr / "share/icons/hicolor/scalable/apps" / (APP + ".svg"))
    copy(HERE / "README.md", usr / "share/doc/lunokray/README.md")
    if shutil.which("desktop-file-validate"):
        subprocess.run(["desktop-file-validate", usr / "share/applications" / desktop], check=True)
    extension_path = usr / "share/gnome-shell/extensions" / UUID / TOOL
    if not extension_path.samefile(usr / "lib/lunokray" / TOOL):
        raise ValueError("Bad extension search tool path")
    size = sum((p.stat().st_size + 1023) // 1024 if p.is_file() and not p.is_symlink() else 1
               for p in usr.rglob("*"))
    meta = staging / "DEBIAN"
    meta.mkdir()
    control = (HERE / "packaging/control.in").read_text()
    (meta / "control").write_text(control.format(size=size, arch=arch, version=version))
    for directory in staging.rglob("*"):
        if directory.is_dir():
            directory.chmod(0o755)
    staging.chmod(0o755)
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "-z5", "--build",
                    staging, archive], check=True)


def make_zip(root, dest):
    with zipfile.ZipFile(dest, "w", compression=zipfile.ZIP_DEFLATED) as out:
        for path in sorted(root.rglob("*")):
            if path.is_file():
                out.write(path, path.relative_to(root))
    with zipfile.ZipFile(dest) as built:
        if not (built.getinfo(TOOL).external_attr >> 16) & stat.S_IXUSR:
            raise ValueError("Search tool is not executable")


def tar_header(info):
    info.uname = info.gname = "root"
    info.uid = info.gid = 0
    if info.isdir():
        info.mode = 0o755
    return info


def build_core():
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(HERE / "core/target")
    subprocess.run(["cargo", "build", "--release", "--locked", "--offline", "--jobs", "1"],
                   cwd=HERE / "core", env=env, check=True)
    return HERE / "core/target/release" / TOOL


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=HERE / "dist")
    parser.add_argument("--core", type=Path, help="Prebuilt native Rust helper for this machine")
    parser.add_argument("--deb", action="store_true", help="Also build a .deb with dpkg-deb")
    args = parser.parse_args()
    core = (args.core or build_core()).resolve()
    with core.open("rb") as file:
        header = file.read(20)
    if not header.startswith(b"\x7fELF\x02\x01"):
        raise ValueError("Expected a 64-bit little-endian Linux executable")
    cpu, arch = ARCHES[int.from_bytes(header[18:20], "little")]
    output = subprocess.check_output([core, "--version"], text=True).strip().split()
    if len(output) != 2 or output[0] != TOOL:
        raise ValueError("Unknown search tool")
    version = output[1]
    if subprocess.check_output([HERE / "lunokray", "--version"], text=True).strip().split()[-1] != version:
        raise ValueError("Panel version and engine version must match")
    args.out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="lunokray-") as temp:
        stage = Path(temp)
        appdir = stage / f"Lunokray-{version}"
        standalone(appdir, core)
        copy(HERE / "README.md", appdir / "README.md")
        extension(stage / "extension", core)
        zipname = f"{UUID}.shell-extension.zip"
        make_zip(stage / "extension", stage / zipname)
        copy(stage / zipname, appdir / zipname)
        tarpath = stage / f"Lunokray-Linux-{cpu}.tar.gz"
        with tarfile.open(tarpath, "w:gz") as tgz:
            tgz.add(appdir, arcname=appdir.name, filter=tar_header)
        artifacts = [tarpath, stage / zipname]
        if args.deb:
            dest = stage / f"lunokray_{version}_{arch}.deb"
            debian(stage / "package", dest, core, arch, version)
            artifacts.append(dest)
        sums = []
        for source in artifacts:
            dest = args.out / source.name
            copy(source, dest)
            digest = hashlib.sha256(dest.read_bytes()).hexdigest()
            sums.append(f"{digest}  {source.name}\n")
            print(dest)
        (args.out / "SHA256SUMS").write_text("".join(sums))


if __name__ == "__main__":
    main()
