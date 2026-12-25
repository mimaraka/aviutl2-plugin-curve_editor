# Curve Editor for AviUtl2

トラックバーの移動方法をグラフで編集する、AviUtl2用のプラグインです。
AviUtl用の[Curve Editor](https://github.com/mimaraka/aviutl-plugin-curve_editor)をRustで再実装したものです。

- AviUtl2 version 2.1.22以降が必要です(使用しているaviutl2-rs 0.58.0の条件)。
- オブジェクトを選択して「適用」ボタンを押すと、カーブを適用できるパラメータの一覧がポップアップで表示されます。選んだパラメータに、編集中のカーブが適用されます。プリセットは、右クリックメニューの「適用」から同じように適用できます。
- ポップアップでは、名前の一部を入力して項目を絞り込めます。上下キーで選び、Enterキーで適用することもできます。
- トラックバーの移動方法で`Type1@Curve Editor`(ベジェ・標準・スクリプト)か`Type2@Curve Editor`(振動・バウンス)を選び、設定値にカーブのコードかIDを入力して使うこともできます。
- ドラッグ&ドロップでの適用には対応していません。

## ビルド

Rust、Node.js、Python 3が必要です。

```
cd ui
npm ci
cd ..
python scripts/package.py
```

`target`フォルダにパッケージファイル(`CurveEditor-v*.au2pkg.zip`)ができます。AviUtl2のプレビュー画面にドロップするとインストールできます。

GitHubにプッシュすると、GitHub Actionsでも同じ手順でパッケージが作られます。`main`へのプッシュでは、`Cargo.toml`のバージョンのリリースがまだなければ、GitHub Releasesに公開されます。

Windows以外では、[llvm-mingw](https://github.com/mstorsjo/llvm-mingw)をリンカーとCコンパイラに指定し、`--target x86_64-pc-windows-gnullvm`を付けてビルドします。

## 構成

| 場所 | 内容 |
| --- | --- |
| `ui` | 元のプラグインと同じWebUI(React) |
| `src/core` | カーブの計算、編集、保存形式。OSにもUIにも依存しない |
| `src/bridge.rs` | WebUIから呼び出されるオブジェクト(`chrome.webview.hostObjects`) |
| `src/app.rs` | WebUIから届くメッセージの処理 |
| `src/win` | AviUtl2、ウィンドウ、WebView2、ダイアログ |
| `resources` | 各言語の文字列、トラックバー移動スクリプト、一部のライブラリのライセンス表示 |
| `examples/dev_host` | Windowsがない環境で、ブラウザにWebUIを表示して動かすための開発用サーバー |

`cargo test`はWindows以外でも実行できます。`tests/original`には、元のC++のコードを同じ操作で動かした結果が入っています。

## ライセンス

[MIT License](LICENSE)です。同梱しているライブラリのライセンスは、パッケージの`THIRD_PARTY_LICENSES.txt`にあります。
