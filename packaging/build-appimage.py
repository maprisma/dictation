#!/usr/bin/env python3
"""Build the Maprisma Dictation AppImage: dist/Maprisma-Dictation-<version>-x86_64.AppImage and its SHA-256.

Builds the workspace release binaries (maprisma-dictation, maprisma-voice, applet and tray) with cargo,
stages an AppDir with the standalone desktop entry, icons, and AppRun, then packs it with the pinned
appimagetool and runtime (no downloads while building):

    packaging/build-appimage.py [--tool <appimagetool>] [--runtime <runtime-x86_64>] [--skip-build]
"""
import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP_ID = 'com.maprisma.Dictation'
TOOL = Path.home() / 'Applications/appimagetool-1.9.1-x86_64.AppImage'
TOOL_SHA = 'ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0'
RUNTIME = Path.home() / 'Applications/appimage-runtime-20251108-x86_64'
RUNTIME_SHA = '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d'

APPRUN = '''#!/bin/sh
here="$(dirname "$(readlink -f "$0")")"
export PATH="$here/usr/bin:$PATH"
exec "$here/usr/bin/maprisma-dictation" "$@"
'''


def checked(path: Path, sha: str) -> Path:
    if not path.is_file():
        sys.exit(f'{path} is missing')
    if hashlib.sha256(path.read_bytes()).hexdigest() != sha:
        sys.exit(f'{path} is not the pinned file (SHA-256 differs)')
    return path


def version() -> str:
    return tomllib.loads((ROOT / 'overlay/Cargo.toml').read_text())['package']['version']


def install_file(src: Path, dst: Path, mode: int) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src, dst)
    dst.chmod(mode)


def standalone_desktop() -> str:
    lines = (ROOT / f'data/{APP_ID}.desktop').read_text().splitlines()
    filtered = [line for line in lines if not line.startswith(('NoDisplay=', 'X-CosmicApplet='))]
    return '\n'.join(filtered) + '\n'


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--tool', type=Path, default=TOOL)
    parser.add_argument('--runtime', type=Path, default=RUNTIME)
    parser.add_argument('--skip-build', action='store_true')
    args = parser.parse_args()

    ver = version()
    tool = checked(args.tool, TOOL_SHA) if args.tool == TOOL else args.tool
    runtime = checked(args.runtime, RUNTIME_SHA) if args.runtime == RUNTIME else args.runtime

    if not args.skip_build:
        subprocess.run(['cargo', 'build', '--release', '--workspace'], cwd=ROOT, check=True)

    release = ROOT / 'target/release'
    dist = ROOT / 'dist'
    dist.mkdir(exist_ok=True)
    out = dist / f'Maprisma-Dictation-{ver}-x86_64.AppImage'

    with tempfile.TemporaryDirectory(prefix='appimage-', dir=dist) as temp:
        appdir = Path(temp) / 'MaprismaDictation.AppDir'
        usr_bin = appdir / 'usr/bin'
        usr_share = appdir / 'usr/share'
        icons_dir = usr_share / 'icons/hicolor/scalable/apps'
        apps_dir = usr_share / 'applications'

        for name in (
            'maprisma-dictation',
            'maprisma-voice',
            'maprisma-dictation-applet',
            'maprisma-dictation-tray',
        ):
            install_file(release / name, usr_bin / name, 0o755)

        for script in ('omarchy-dictation-maprisma', 'omarchy-install-dictation-maprisma'):
            src = ROOT / 'omarchy' / script
            if src.is_file():
                install_file(src, usr_bin / script, 0o755)

        for icon in sorted((ROOT / 'data/icons').glob('*.svg')):
            install_file(icon, icons_dir / icon.name, 0o644)
        install_file(ROOT / 'LICENSE', usr_share / 'LICENSE', 0o644)

        desktop = standalone_desktop()
        apps_dir.mkdir(parents=True, exist_ok=True)
        (apps_dir / f'{APP_ID}.desktop').write_text(desktop)
        (appdir / f'{APP_ID}.desktop').write_text(desktop)
        shutil.copy2(ROOT / f'data/icons/{APP_ID}.svg', appdir / f'{APP_ID}.svg')
        (appdir / '.DirIcon').symlink_to(f'{APP_ID}.svg')

        apprun = appdir / 'AppRun'
        apprun.write_text(APPRUN)
        apprun.chmod(0o755)

        out.unlink(missing_ok=True)
        env = {**os.environ, 'ARCH': 'x86_64', 'APPIMAGE_EXTRACT_AND_RUN': '1'}
        subprocess.run([str(tool), '--runtime-file', str(runtime), str(appdir), str(out)],
                       env=env, check=True)

    digest = hashlib.sha256(out.read_bytes()).hexdigest()
    (dist / f'{out.name}.sha256').write_text(f'{digest}  {out.name}\n')
    print(f'\n{out}\nsha256 {digest}')


if __name__ == '__main__':
    main()
