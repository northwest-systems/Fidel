# FIDEL

FIDEL（Fidelity）は、指示された内容と実際の成果物を比較し、要求の不足、過剰実装、未承認の仕様決定、無関係な情報の混入を検出するワンショットCLIツールです。

- **Expected**: 指示から導かれる想定実装項目
- **Actual**: 実際の成果物に含まれる実装項目
- **Proposal**: 未承認・未実装の提案項目

FIDEL自身はネットワーク通信やLLM API呼び出しを行わず、ローカルJSONと既存のGit CLIのみを用いて機械的なスナップショット取得・整合性検証・レポート生成・完了可否判定を行います。意味的な比較検査およびImplementer / Reviewerの独立セッション運用は同梱のSkill（`skills/fidel/SKILL.md`）で定義します。

## 要件

- Rust（ビルド時）
- Git CLI（Gitリポジトリを対象にする場合）
- OS: Windows / macOS / Linux

## ビルド・テスト

```sh
cargo build
cargo test
cargo fmt --check
```

## CLIコマンド

### 1. `fidel begin`

作業開始前の指示原本・想定実装項目・任意の正式仕様・基準状態をローカルデータ領域へ保存し、`WORK_ID` を発行します。

```sh
fidel begin \
  --instruction instruction.md \
  --expected expected.json \
  --spec specification.md \
  --session session-a \
  --external-ref REF-001
```

- Git管理下ではクリーンなworktreeを要求します。未コミット変更がある場合はエラーで終了し、自動stash・reset・削除は行いません。
- Gitを使用しないテキスト成果物の場合は `--artifact <PATH>` を指定して開始時点の内容を保存できます。

### 2. `fidel collect`

基準状態から現在までの実際の成果物（committed・staged・unstaged・新規・削除・untrackedファイルおよび指定テキスト成果物）を取得し、差分IDとSHA-256スナップショットハッシュを計算して `snapshot.json` を出力します。

```sh
fidel collect --work <WORK_ID>
```

PR本文などのテキスト成果物を追加する場合:

```sh
fidel collect \
  --work <WORK_ID> \
  --artifact pr-body.md
```

バイナリファイル等、意味的な確認が困難な成果物は黙って除外せず `unverified` として明示します。

### 3. `fidel check`

独立したReviewerが作成した `review.json` を読み込み、整合性・網羅性・参照IDの有効性・セッション分離・検証後の成果物変更を確認したうえでMarkdownおよびJSON形式のレポートを生成し、完了可否を判定します。

```sh
fidel check \
  --work <WORK_ID> \
  --review review.json
```

JSON形式で標準出力へ表示する場合:

```sh
fidel check \
  --work <WORK_ID> \
  --review review.json \
  --format json
```

#### 終了コード

- `0`: PASS
- `1`: FAIL / 未検証 / 検証結果の失効
- `2`: CLI実行エラー

## データ保存場所

検証データは対象リポジトリの外にあるOS標準のローカルデータ領域へ保存されます。レポートを対象プロジェクトのコード、ドキュメント、PR本文へ自動追記しません。

- Windows: `%LOCALAPPDATA%\fidel\<WORK_ID>\`
- macOS: `~/Library/Application Support/fidel/<WORK_ID>/`
- Linux: `$XDG_DATA_HOME/fidel/<WORK_ID>/`（未設定時は `~/.local/share/fidel/<WORK_ID>/`）

保存されるファイル:

- `work.json`
- `snapshot.json`
- `review.json`
- `report.md`
- `report.json`

## セッション分離について

ImplementerとReviewerの独立セッション分離は `skills/fidel/SKILL.md` の必須規則です。CLIでは渡されたセッション識別子の欠落および一致を拒否しますが、CLI単体で実行環境上の独立セッションを暗号的に証明するものではありません。厳密な認証・権限制御は外部の実行環境に委ねます。

## ライセンス

Apache-2.0（詳細は `LICENSE` を参照してください）
