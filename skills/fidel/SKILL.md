---
name: fidel
description: Verify fidelity between user instructions and actual deliverables by separating Expected, Actual, and Proposal items with mandatory independent Implementer and Reviewer sessions.
---

# FIDEL Skill

FIDEL（Fidelity）は、指示された内容と実際の成果物を比較し、要求の不足、過剰実装、未承認の仕様決定、無関係な情報の混入を検出するための作業規則と検証手順を定義する。

FIDELは以下の3種類の項目を明確に分離して扱う。

- **Expected**: 指示原本および対象範囲の正式仕様から導かれる想定実装項目
- **Actual**: 実際の成果物（Git差分・テキスト成果物）に含まれる実装項目
- **Proposal**: 未承認・未実装の改善提案項目

技術的に合理的な変更であっても、指示された内容を逸脱していれば不適合（`unauthorized`）とする。

---

## 作業ファイルの置き場と一時ファイル

- 検証データ本体（`<WORK_ID>.json`）は対象リポジトリ外の OS 標準データ領域へ保存される。
  - Linux / WSL: `${XDG_DATA_HOME:-$HOME/.local/share}/fidel/<WORK_ID>.json`
  - macOS: `~/Library/Application Support/fidel/<WORK_ID>.json`
  - Windows: `%LOCALAPPDATA%\fidel\<WORK_ID>.json`
- 実パスは `fidel path --work <WORK_ID>`（ディレクトリ自体は `fidel path`）で確認できる。`fidel collect` の出力 JSON の `work_file` にも実パスが入る。
- 入力用の一時ファイル（`instruction.md`、`expected.json`、`review.json` 等）は**必ず対象 Git リポジトリの外**（例: `/tmp/fidel-<id>/` や `%TEMP%\fidel-<id>\`）に作成し、リポジトリの未追跡差分へ混入させない。

---

## 必須ルール

### 1. 指示原本（`--instruction`）に入れる内容

`--instruction` に渡す指示原本ファイルには以下を原文のまま記録する。

- **必ず入れるもの**:
  - ユーザーからの依頼文の原文（要約・言い換えしない）
  - TTJ 等のチケット管理を併用する場合は、対象 Ticket / Job の確定内容（`id`・`title`・`paths`・`exclusions`・`criteria`・`instructions`）
  - 作業開始前にユーザー確認で得た承認済み回答（仕様の確定事項）
- **入れないもの**:
  - Implementer 自身の推論・設計メモ・自己解釈・未承認の追加案
  - 無関係な会話ログや別 Ticket の内容

### 2. 想定実装項目（Expected）を拾う元と粒度の決まり

Implementer と Reviewer の判断基準がズレて差し戻しが繰り返されるのを防ぐため、Expected の抽出元を以下に固定する。

- **拾う元（正本）**:
  1. 指示原本（ユーザー依頼原文・承認済み回答）に明記された要求事項
  2. 対象 Ticket / Job の `criteria`・`instructions`・`exclusions`（除外事項の遵守）
  3. `--spec` で渡した正式仕様のうち、今回の指示原本・Ticket が直接適用対象として指定した要件のみ
- **拾わないもの**:
  - `--spec` 内のうち今回の指示・Ticket に関係しない節
  - 要求を実現するための純粋な内部実装手段（補助関数の分割、変数名、内部構造の整理など。ただし「テスト追加」等の明示要求は項目に含める）
  - 未承認の改善案（Proposal へ分離する）
- **記載ルール**:
  - 原則として 1 要求／1 達成条件（`criteria`）につき 1 項目とし、各項目に以下を含める。
    - `id`: 項目ID（例: `E-001`）
    - `description`: 具体的な実装内容
    - `basis`: 指示原本または対象仕様内の確認可能な出典（例: `instruction.md: 箇条書き2`, `Ticket tkt-xxx Job criteria[0]`）
    - `verification`: 確認方法
  - `expected.json` を作成し、`fidel begin` で保存してから実装を開始する。
  - 想定実装項目の提示は必須とするが、明確な指示に対する毎回の承認待ちは不要とする。
  - 未決定の仕様や追加要求については、独自に決定せずユーザーに承認を求める。AI が想定実装項目に追加しただけでは、新しい仕様を決定する根拠にはならない。

### 3. 想定実装項目の改変禁止

- 実装開始後に、実装内容を正当化する目的で想定実装項目を書き換えてはならない。
- ユーザーによる追加指示がある場合は、元の指示および想定実装項目を保持したうえで、新しい検証単位として `fidel begin` から扱う。

### 4. 並走セッションでの作業スコープ分離（`--path`）

- 同じ Git 作業ツリーで別セッションが並行作業している場合、または変更対象が特定パスに決まっている場合は、`fidel begin` に `--path <PATH>`（ファイルまたはディレクトリ、複数指定可。TTJ 併用時は `Ticket.paths` / `Job.paths` と一致させる）を必ず指定する。
- `--path` を指定すると、`begin` のクリーン確認・`collect` の差分／未追跡収集・`check` の失効判定がすべて指定パス配下だけに閉じるため、別セッションがスコープ外を変更しても停止・混入・失効しない。
- `--path` を省略した場合は従来通り作業ツリー全体が対象となる。未コミット変更がある場合は自動 stash / reset / 削除を行わず、ユーザーと状態を確認するか `--path` で対象を絞る。

### 5. セッション識別子の取り方

- Implementer と Reviewer は必ず異なる LLM セッションとし、同一セッション内での役割変更・自己レビューを禁止する。
- セッション識別子は以下の優先順で取得する。
  1. 実行環境が提供するセッション／会話 ID 環境変数またはホスト発行 ID（例: `GYUMU_SESSION_ID`、`ANTIGRAVITY_CONVERSATION_ID`、`CODEX_THREAD_ID`、`CLAUDE_SESSION_ID`、サブエージェントの conversationId 等）。
  2. 環境変数等が取得できない場合は、セッションごとに一意な識別子を役割別プレフィックス付きで採番する（例: Implementer は `impl-<ticket_or_topic>-<YYYYMMDDTHHMMSSZ>`、Reviewer は `rev-<WORK_ID>-<attempt>`）。
- 同一セッション内で別名を捏造して Reviewer を名乗ってはならない。独立レビューが実行できない場合は未検証として扱い、自己レビューへフォールバックしない。

### 6. Reviewer へ渡すコンテキストと権限

Reviewer には原則として以下のみを渡す。

- `fidel path --work <WORK_ID>` で得た `<WORK_ID>.json`（`work` に指示原本・対象 Ticket ID・正式仕様・固定済み Expected・`scope_paths`、`snapshot` に実差分・成果物が入る）
- 未実装の Proposal 一覧（存在する場合）
- `review.json` の書き出し先パス（対象リポジトリ外の一時パス）

Implementer の会話履歴、推論過程、自己評価は原則として渡さない。
検証に必要な既存コードや関連仕様は、Reviewer が追加で読み取ってよい。
Reviewer は検証と報告のみを担当し、検証対象の成果物を変更してはならない。

### 7. Reviewer の立て方・終わりの待ち方・後片付け

`fidel` CLI 自身は LLM を起動しないため、利用環境に応じて以下の手順で Reviewer セッションを運用する。

- **立て方（Launch）**:
  - **サブエージェント対応環境（Antigravity 等）**: Implementer とは別のサブエージェント（読み取り専用ロールまたは独立レビュー用サブエージェント）を起動し、上記コンテキストと Role 2 手順（または `fidel` Skill の読み込み指示）を渡す。
  - **GYUMU 環境**: `gyumu split` 等で別 LLM セッションを起動し、成果物変更禁止・`work_file` パス・`review.json` 出力先パスを初期コンテキストとして渡す。
  - **手動環境**: 別ターミナル／別会話で Reviewer セッションを開き、`work_file` パスを渡す。
- **終わりの待ち方（Wait）**:
  - サブエージェント環境ではシステムからの完了通知を待つ（ポーリングループで待たない）。
  - GYUMU 等ではメッセージ通知（`gyumu msg list`）や状態確認（`gyumu ps` / `gyumu peek`）で、Reviewer の `fidel check` 実行完了（終了コード `0` または `1`）とレポート返却を確認する。
- **後片付け（Cleanup）**:
  - `fidel check` が PASS（終了コード `0`）となったら、起動した Reviewer 用セッション／サブエージェントが不要であれば終了・解放する。
  - リポジトリ外に作成した一時入力ファイル（`instruction.md`、`expected.json`、`review.json` 等）を削除する。データ領域の `<WORK_ID>.json` は検証記録として残してよい。

### 8. 提案（Proposal）の分離

- 指示されていない改善案は Proposal として記録し、承認されるまで実装しない。
- Proposal の出力は必須ではない。存在しない場合は空配列 `[]` とする。
- 報告項目を埋めるための提案を生成してはならない。
- Proposal の存在自体は FAIL 条件としない。

---

## Role 1: Implementer 手順

1. 指示原本・対象 Ticket・正式仕様を読む。
2. リポジトリ外の一時ディレクトリに指示原本ファイル（`instruction.md`）を作成する（必須ルール 1 に従う）。
3. 必須ルール 2 の正本基準で想定実装項目（`id`, `description`, `basis`, `verification`）を具体化し、ユーザーへ提示して `expected.json`（リポジトリ外）を作成する。
4. セッション識別子を必須ルール 5 に従って取得し、`fidel begin` で固定する。各サブコマンドの詳細は `fidel begin --help` 等で確認できる。
   ```sh
   WORK_ID=$(fidel begin \
     --instruction /tmp/fidel-work/instruction.md \
     --expected /tmp/fidel-work/expected.json \
     --spec specification.md \
     --path src/target.rs \
     --external-ref tkt-xxxxxxxx-1 \
     --session "$IMPLEMENTER_SESSION_ID")
   WORK_FILE=$(fidel path --work "$WORK_ID")
   ```
   - 並走セッションがある場合や対象ファイルが定まっている場合は `--path <PATH>`（複数可）を指定する。
   - Git を使用しないテキスト成果物の場合は `--artifact <PATH>` を指定する。
5. 指示された内容のみを実装する。未承認の機能、制約、バリデーション、UI 項目、デフォルト値、不要なリファクタリング、無関係な文言や他プロジェクト情報を混入させない。
6. 追加の改善案があれば実装せず、Proposal として分離して記録する。
7. 実装完了後、`fidel collect` で実際の差分・成果物を取得する。
   ```sh
   fidel collect --work "$WORK_ID"
   # PR 本文などを追加する場合:
   fidel collect --work "$WORK_ID" --artifact /tmp/fidel-work/pr-body.md
   ```
8. 必須ルール 6・7 に従い、`$WORK_FILE` と未実装 Proposal のみを独立した Reviewer セッションへ渡して起動し、完了を待つ。
9. FAIL の場合は指摘事項を修正し、再度 `fidel collect` を実行して再レビューを受ける（`expected.json` を都合よく書き換えない）。
10. `fidel check` が PASS（終了コード `0`）となったら、必須ルール 7 の後片付けを行って作業完了とする。

---

## Role 2: Reviewer 手順

Reviewer は通常のコード品質レビューと混同せず、指示に対する成果物の忠実性のみを検査する。成果物を変更してはならない。

1. Implementer とは別の独立したセッションで開始し、必須ルール 5 に従って自身の `reviewer_session` を確定する。
2. 渡された `<WORK_ID>.json`（`fidel path --work <WORK_ID>`）の `work` から指示原本・対象 Ticket・正式仕様・`scope_paths` を確認する。
3. `work.expected` を指示原本・対象仕様と照合する（**指示原本 → Expected**）。必須ルール 2 の正本基準に照らし、以下を確認する。
   - 正本に明記された要求がすべて含まれているか
   - 正本に根拠のない仕様拡張が含まれていないか（含まれていれば `unauthorized`）
   - 正式仕様の無関係な拡張をしていないか
4. `snapshot`（実際の差分・テキスト成果物）から実実装項目（Actual）を意味単位で抽出する。
   - ファイル単位だけでなく、機能・動作・制約・UI 項目・入出力・デフォルト値・文言・主張・テストで固定される仕様ごとに分離して評価する。
   - 要求実現に不可欠な内部実装は許可するが、新しい外部仕様の決定を内部実装として正当化してはならない。
5. 以下の 4 方向の比較を必ず実施する。
   - **指示原本 → Expected**: 抽出漏れや未承認仕様の混入がないか
   - **Expected → Actual**: 想定実装が存在し達成条件を満たしているか（漏れがあれば `missing`）
   - **Actual → 指示原本**: 実装内容に正当な根拠があるか、不要な機能・制約・既存仕様変更・無関係な情報がないか（根拠がなければ `unauthorized`）
   - **Proposal → Actual**: 提案が無断で実装・混入していないか
6. 検証対象外の未取得・バイナリ差分（`snapshot.unverified`）がないか確認し、全差分 ID（`D-001` 等）を漏れなく `actual[].evidence` でカバーする。
7. リポジトリ外の一時ファイルとして `review.json` を生成する。
   ```json
   {
     "snapshot": "sha256:...",
     "reviewer_session": "rev-work-...-1",
     "expected": [
       {
         "id": "E-001",
         "verdict": "satisfied",
         "actual_ids": ["A-001"],
         "reason": "指示された動作を確認"
       }
     ],
     "actual": [
       {
         "id": "A-001",
         "description": "既存のコピー処理を修正",
         "evidence": ["D-001"],
         "expected_ids": ["E-001"],
         "basis": "E-001",
         "verdict": "authorized"
       }
     ],
     "proposals": [],
     "findings": []
   }
   ```
   - `expected[].verdict`: `satisfied` | `missing` | `unauthorized` | `uncertain`
   - `actual[].verdict`: `authorized` | `unauthorized` | `uncertain`
   - `findings`: 想定実装項目に含まれない要求漏れ、情報混入、提案の無断実装等を記録する（文字列、または `{ "issue", "basis", "target", "action" }` 形式）。
8. `fidel check` を実行する。
   ```sh
   fidel check --work <WORK_ID> --review /tmp/fidel-work/review.json
   ```
9. 生成されたレポートと終了コード（`0`: PASS / `1`: FAIL）を Implementer へ返却する。レポートを対象プロジェクトのコード、ドキュメント、PR 本文へ自動追記してはならない。
