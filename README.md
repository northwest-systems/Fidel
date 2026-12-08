# FIDEL

## 概要

FIDEL（Fidelity）は、指示された内容と実際の成果物を比較し、要求の不足・過剰実装・未承認の仕様決定・無関係な情報の混入を検出するワンショット CLI ツールです。

- **Expected**: 指示原本と正式仕様から導かれる想定実装項目
- **Actual**: 実際の成果物（Git 差分・テキスト成果物）に含まれる実装項目
- **Proposal**: 未承認・未実装の改善提案項目

ネットワーク通信や LLM API 呼び出しは行わず、ローカルの 1 ファイル（Linux/WSL: `${XDG_DATA_HOME:-$HOME/.local/share}/fidel/<WORK_ID>.json`、macOS: `~/Library/Application Support/fidel/<WORK_ID>.json`、Windows: `%LOCALAPPDATA%\fidel\<WORK_ID>.json`）と既存の Git CLI のみで機械的なスナップショット取得・整合性検証・レポート生成を行います。意味的な比較検査と独立セッション運用は `skills/fidel/SKILL.md` で定義します。

## クイックスタート

### 1. ビルド・テスト

```sh
cargo build
cargo test
```

### 2. Skill と `AGENTS.md` の設定

LLM エージェントに FIDEL を確実に使用させるため、以下の 2 つを対象環境へ導入してください。

1. `skills/fidel/SKILL.md` を利用するエージェントの Skill ディレクトリへ配置する。
2. 本リポジトリの `AGENTS.md` の内容を、対象プロジェクトの `AGENTS.md`（またはエージェント向け常駐指示ファイル）へ追記する。

### 3. 基本フロー（Implementer → 独立 Reviewer）

```sh
# 1. 作業開始前に指示原本と想定実装項目を固定する（Implementer）
#    並走セッションがある場合は --path で対象ファイル・ディレクトリを限定できる
WORK_ID=$(fidel begin \
  --instruction /tmp/fidel-work/instruction.md \
  --expected /tmp/fidel-work/expected.json \
  --spec specification.md \
  --path src/target.rs \
  --session session-a)
fidel path --work "$WORK_ID"

# 途中でのユーザー要件追加・変更がある場合（元の履歴を保持して追記）
fidel amend --work "$WORK_ID" \
  --instruction /tmp/fidel-work/amend-1.md \
  --expected /tmp/fidel-work/amend-1-expected.json \
  --supersede E-001 \
  --path src/extra.rs

# 2. 指示された内容のみを実装したあと、実差分・テキスト成果物を取得する（Implementer）
fidel collect --work "$WORK_ID" --artifact /tmp/fidel-work/pr-body.md

# 3. 別セッションの独立 Reviewer が review.json を作成し検証する（終了コード 0=PASS, 1=FAIL, 2=エラー）
fidel check --work "$WORK_ID" --review /tmp/fidel-work/review.json
# 不足・過剰の必要な差分だけを出力する場合:
fidel check --work "$WORK_ID" --review /tmp/fidel-work/review.json --format delta
# ブラウザで確認できる比較表 HTML を出力する場合:
fidel check --work "$WORK_ID" --review /tmp/fidel-work/review.json --format html > /tmp/fidel-work/report.html
```

検証データ（`work`・`snapshot`・`review`・`report`・`report_markdown`）はすべて対象リポジトリ外の OS 標準データ領域（`fidel path --work <WORK_ID>` で実パス確認可能）の 1 ファイルへまとめて保存されます。出力形式は `--format markdown`（既定、FAIL 時は先頭に `## Required Delta` を表示）・`--format delta`（不足・過剰・充足済みのみ）・`--format html`（単一ファイル比較表 UI）・`--format json` を選べます。各サブコマンドの詳細は `fidel <begin|amend|collect|check|path> --help` で確認できます。

## フォルダ構造

```text
Fidel/
├── .gitignore                 # ビルド生成物（/target）の除外設定
├── AGENTS.md                  # エージェントに fidel Skill を使用させるための追記用テンプレート
├── Cargo.lock                 # 依存クレートのバージョン固定ファイル
├── Cargo.toml                 # パッケージ設定・最小依存定義（バイナリ名: fidel）
├── LICENSE                    # Apache License, Version 2.0 原文
├── README.md                  # 概要・クイックスタート・フォルダ構造
├── skills/                    # LLM エージェント向け Skill 定義
│   └── fidel/                 # FIDEL 用 Skill ディレクトリ
│       └── SKILL.md           # Implementer / 独立 Reviewer の手順・比較規則
├── src/                       # Rust CLI ソースコード
│   ├── main.rs                # CLI エントリポイント（begin / amend / collect / check / path）
│   ├── model.rs               # データモデルおよび 1 ファイル保存（fidel/<WORK_ID>.json）
│   ├── report.rs              # Markdown / JSON レポート生成
│   ├── review.rs              # 検証結果の整合性確認・セッション分離・完了判定
│   └── snapshot.rs            # Git 差分・テキスト成果物取得および SHA-256 ハッシュ計算
└── tests/                     # 統合テスト
    └── integration.rs         # 必須テスト 18 項目の統合テスト
```
