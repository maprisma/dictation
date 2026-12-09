#!/usr/bin/env python3
"""Build the Maprisma Dictation AppImage: dist/Maprisma-Dictation-<version>-x86_64.AppImage and its SHA-256.

Builds the workspace release binaries (maprisma-dictation, maprisma-voice, applet and tray) with cargo,
stages an AppDir with the standalone desktop entry, icons, and AppRun, then packs it with the pinned
appimagetool and runtime (no downloads while building):

    packaging/build-appimage.py [--tool <appimagetool>] [--runtime <runtime-x86_64>] [--skip-build]

The AppDir top (desktop entry, icon, .DirIcon, AppRun), appimagetool and the checksum are done by
packaging/appimage.py, a byte-identical copy of maprisma-kit-rs tools/appimage.py (never edit it here:
the kit's tools/check-appimage.py compares the copies, `--write` refreshes them); this script builds
the binaries and lays out usr/. The AppRun text stays here: it puts only usr/bin on PATH (no
XDG_DATA_DIRS), which the shared apprun() does not write.
"""
import argparse
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True  # no packaging/__pycache__ from the import below
import appimage  # noqa: E402  (packaging/appimage.py)

APP_ID = 'com.maprisma.Dictation'
APPRUN = '''#!/bin/sh
here="$(dirname "$(readlink -f "$0")")"
export PATH="$here/usr/bin:$PATH"
exec "$here/usr/bin/maprisma-dictation" "$@"
'''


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
    parser.add_argument('--tool', type=Path, help='appimagetool (default: the pinned, checked one)')
    parser.add_argument('--runtime', type=Path, help='type2 runtime (default: the pinned, checked one)')
    parser.add_argument('--skip-build', action='store_true')
    args = parser.parse_args()

    ver = version()
    try:
        tool, runtime = appimage.tools(args.tool, args.runtime)
    except appimage.AppImageError as error:
        sys.exit(f'Error: {error}')

    if not args.skip_build:
        subprocess.run(['cargo', 'build', '--release', '--workspace'], cwd=ROOT, check=True)

    release = ROOT / 'target/release'
    dist = ROOT / 'dist'
    dist.mkdir(exist_ok=True)
    out = dist / f'Maprisma-Dictation-{ver}-x86_64.AppImage'

    with tempfile.TemporaryDirectory(prefix='appimage-usr-', dir=dist) as temp:
        usr = Path(temp) / 'usr'
        usr_bin = usr / 'bin'
        usr_share = usr / 'share'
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

        apps_dir.mkdir(parents=True, exist_ok=True)
        desktop = apps_dir / f'{APP_ID}.desktop'
        desktop.write_text(standalone_desktop())
        try:
            digest = appimage.build(out=out, desktop=desktop, icon=icons_dir / f'{APP_ID}.svg',
                                    apprun=APPRUN, usr=usr, license_file=ROOT / 'LICENSE',
                                    tool=tool, runtime=runtime)
        except appimage.AppImageError as error:
            sys.exit(f'Error: {error}')

    print(f'\n{out}\nsha256 {digest}')


if __name__ == '__main__':
    main()
