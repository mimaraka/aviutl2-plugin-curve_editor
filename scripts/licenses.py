"""パッケージに同梱するライブラリのライセンス表示を集める。"""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# パッケージにライセンスのファイルが含まれていないものと、依存関係の一覧に出てこないもの
TEXTS = ROOT / "resources/licenses"
# ライセンスのファイルを含まないクレートと、同じリポジトリのクレート
SAME_LICENSE = {
    "mlua-sys": "mlua",
    "webview2-com-sys": "webview2-com",
}
ALWAYS_INCLUDED = ["Lua", "Microsoft.Web.WebView2"]


def license_files(directory: Path) -> list[Path]:
    words = ("license", "licence", "copying", "notice", "thirdparty")
    files = [
        path for path in sorted(directory.iterdir())
        if path.is_file()
        and path.suffix.lower() in ("", ".txt", ".md")
        and path.name.lower().startswith(words)
    ]
    # 複数のライセンスから選べる場合は、MITを選ぶ
    return [path for path in files if "license-mit" in path.name.lower()] or files


def crates(target: str | None) -> dict[str, list[Path]]:
    def cargo(*arguments: str) -> str:
        return subprocess.run(
            ["cargo", *arguments], cwd=ROOT, check=True, capture_output=True, encoding="utf-8",
        ).stdout

    metadata = json.loads(cargo("metadata", "--format-version", "1"))
    directories = {
        (package["name"], package["version"]): Path(package["manifest_path"]).parent
        for package in metadata["packages"]
        if package["source"]
    }
    tree = cargo(
        "tree", "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}",
        *(["--target", target] if target else []),
    )
    # 「名前 v1.2.3」の形式で、重複する行には「(*)」が付く
    names = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    used = {(name, version.removeprefix("v")) for name, version in names}
    by_name = {name: directories[name, version] for name, version in used if (name, version) in directories}

    result = {}
    for name, version in used:
        if (name, version) not in directories:
            continue
        files = license_files(directories[name, version])
        if not files:
            source = SAME_LICENSE.get(name, name)
            files = license_files(by_name[source]) or [TEXTS / f"{source}.txt"]
        result[f"{name} {version}"] = files
    return result


def npm_packages() -> dict[str, list[Path]]:
    """WebUIに組み込まれるパッケージ。開発用のものは除く。"""
    ui = ROOT / "ui"
    lock = json.loads((ui / "package-lock.json").read_text(encoding="utf-8"))
    return {
        f"{path.rpartition('node_modules/')[2]} {package['version']}": license_files(ui / path)
        for path, package in lock["packages"].items()
        if path and not package.get("dev") and not package.get("optional")
    }


def collect(target: str | None) -> str:
    libraries = crates(target) | npm_packages()
    libraries |= {name: [TEXTS / f"{name}.txt"] for name in ALWAYS_INCLUDED}

    # 同じ文章は1つにまとめる
    names_by_text: dict[str, list[str]] = {}
    for name, files in sorted(libraries.items(), key=lambda item: item[0].lower()):
        if not files:
            raise SystemExit(f"{name}のライセンスのファイルが見つかりません")
        texts = [path.read_text(encoding="utf-8-sig").strip() for path in files]
        names_by_text.setdefault("\n\n".join(texts), []).append(name)

    line = "=" * 80
    sections = [
        "\n".join([line, *names, line, "", text, ""]) for text, names in names_by_text.items()
    ]
    header = "Curve Editorには、次のライブラリが含まれています。\n"
    return "\n".join([header, *sections])
