#!/usr/bin/env python3
"""プラグインをビルドし、AviUtl2のパッケージファイル(.au2pkg.zip)を作る。

    python scripts/package.py [--target x86_64-pc-windows-gnullvm]

先に`ui`フォルダで`npm ci`を実行しておく。
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import zipfile
from pathlib import Path

import licenses

ROOT = Path(__file__).resolve().parent.parent
PLUGIN_DIR = "Plugin/CurveEditor"
SCRIPT_DIR = "Script/CurveEditor"


def run(*command: str, cwd: Path = ROOT) -> None:
    # Windowsのnpmは.cmdなので、名前だけでは見つからない
    executable = shutil.which(command[0]) or command[0]
    subprocess.run([executable, *command[1:]], cwd=cwd, check=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", help="Windows以外でビルドするときのターゲット")
    target = parser.parse_args().target

    run("npm", "run", "build", cwd=ROOT / "ui")
    run("cargo", "build", "--release", "--lib", *(["--target", target] if target else []))

    output = subprocess.run(
        ["cargo", "metadata", "--format-version", "1"],
        cwd=ROOT, check=True, capture_output=True,
    ).stdout
    metadata = json.loads(output)
    packages = {package["name"]: package for package in metadata["packages"]}
    version = packages["curve_editor2"]["version"]

    build_dir = Path(metadata["target_directory"], target or "", "release")
    files = {
        f"{PLUGIN_DIR}/curve_editor.aux2": build_dir / "curve_editor.dll",
        f"{SCRIPT_DIR}/@Curve Editor.tra2": ROOT / "resources/script/@Curve Editor.tra2",
    }
    # MSVC向けのビルドではローダーがプラグインに組み込まれるので、DLLは要らない
    if target and not target.endswith("-msvc"):
        sys_crate = Path(packages["webview2-com-sys"]["manifest_path"]).parent
        files[f"{PLUGIN_DIR}/WebView2Loader.dll"] = sys_crate / "x64/WebView2Loader.dll"
    ui = ROOT / "ui/dist"
    for path in sorted(ui.rglob("*")):
        if path.is_file():
            files[f"{PLUGIN_DIR}/ui/{path.relative_to(ui).as_posix()}"] = path

    information = f"Curve Editor v{version} by mimaraka"
    texts = {
        # uninstallSubFolderFileは指定しない。更新のときに設定とプリセットまで削除されてしまうため
        "package.ini": f"[package]\nid=CurveEditor\nname=Curve Editor\ninformation={information}\n",
        "package.txt": f"{information}\n\nトラックバーの移動方法をグラフで編集するプラグインです。\n"
        "インストール後、AviUtl2を再起動してください。\n",
        f"{PLUGIN_DIR}/LICENSE.txt": (ROOT / "LICENSE").read_text(encoding="utf-8"),
        f"{PLUGIN_DIR}/THIRD_PARTY_LICENSES.txt": licenses.collect(target),
    }

    package = ROOT / f"target/CurveEditor-v{version}.au2pkg.zip"
    with zipfile.ZipFile(package, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in texts.items():
            archive.writestr(name, "\r\n".join(text.splitlines()) + "\r\n")
        for name, path in files.items():
            archive.write(path, name)
    print(package)


if __name__ == "__main__":
    main()
