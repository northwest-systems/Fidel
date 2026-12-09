---
name: fidel
description: Verify fidelity between user instructions and actual deliverables by separating Expected, Actual, and Proposal items with mandatory independent Implementer and Reviewer sessions.
---

# FIDEL Skill

指示と実成果物を比較し、不足・過剰実装・未承認仕様・無関係混入を検出する独立チェッカー手順。技術的に合理的でも指示逸脱は `unauthorized`。

- **Expected**: 指示原本・対象仕様から確定した想定実装項目
- **Actual**: 実差分・テキスト成果物の実装項目
- **Proposal**: 未承認・未実装の改善提案（存在自体は FAIL にしない。空配列可、無理に生成しない）

## コアルール

1. **事前定義（曖昧さ解消→計画承認→`begin`）**:
   - 外部挙動・スコープ（対象/除外パス）・境界条件・既存仕様変更の有無に曖昧さがあれば推測せず、**1 ターンに番号付きで人間へ質問**して解消する（既存規約で一意な内部詳細は質問不要）。
   - 解消後（曖昧さゼロ時も）、Expected・`--path`・除外事項・確認方法の計画を簡潔に提示し、**人間の承認**を得てから `fidel begin` で固定する。AI の独自追加は仕様決定根拠にならない。
2. **正本と Expected**:
   - `--instruction` には依頼原文・確定チケット内容・事前承認済み回答のみを原文記載（未承認の推論・無関係ログは入れない）。
   - Expected は指示原本・達成条件/除外事項・該当節の `--spec` から 1 要求 1 項目で抽出（純粋な内部実装手段は除く）。
3. **改変禁止と途中変更（`fidel amend`）**:
   - 元の指示・Expected の上書き禁止。ユーザーからの途中追加・変更は `fidel amend` で追記する（`--instruction` 必須、旧項目は `--supersede <ID>`、新規 ID 採番、`--path` は初回スコープ済み作業の拡張のみ）。既存 snapshot/review は自動失効。
4. **並走分離（`--path`）と保存先**:
   - 並走作業や対象固定時は `fidel begin` に `--path <PATH>`（複数可）を指定し、`begin`/`collect`/`check` を指定パス配下に限定する。未コミット変更の自動 stash/reset 禁止。
   - 検証データ `<WORK_ID>.json` はリポジトリ外の OS データ領域（`fidel path --work <WORK_ID>` で確認）。一時入力ファイル（`instruction.md`/`expected.json`/`review.json`）も**必ずリポジトリ外**に置く。
5. **独立セッション分離**:
   - Implementer と Reviewer は必ず別 LLM セッション（自己レビュー・別名捏造禁止）。
   - セッション ID は環境提供 ID を優先し、無ければ `impl-<topic>-<ts>` / `rev-<WORK_ID>-<n>` で採番。
6. **手戻りは最小差分のみ＋ループ防止**:
   - FAIL 時は `--format delta`（またはレポート先頭 `## Required Delta`）の **不足**・**過剰**・**未確定** だけに対処し、**充足済み（変更不要）には触れない**。
   - 要求実現に不可欠な周辺追従（型・import・対象テスト追従）は許可。改善意見は `findings` でなく `proposals` へ分離する。
   - **停止基準**: 解釈ズレ・判断不能・同一差分の再発・自動手戻り 2 回超過（機械的警告が出た場合含む）はループせず即停止し、Required Delta を人間へ提示して判断（修正 / `fidel amend` / 取り消し）を仰ぐ。

## Role 1: Implementer

1. 曖昧さ解消→計画承認→リポジトリ外に `instruction.md` と `expected.json`（`{"items":[{"id","description","basis","verification"}]}`）を作成。
2. `fidel begin` で固定（詳細は `fidel <subcmd> --help`）:
   ```sh
   WORK_ID=$(fidel begin --instruction /tmp/f/inst.md --expected /tmp/f/exp.json --path src/target.rs --session "$IMPL_SID")
   WORK_FILE=$(fidel path --work "$WORK_ID")
   # 途中変更時: fidel amend --work "$WORK_ID" --instruction /tmp/f/amd.md --expected /tmp/f/amd-exp.json --supersede E-001
   ```
3. 指示範囲のみ実装（改善案は未実装 Proposal として記録）→ `fidel collect --work "$WORK_ID" --test-note "<実行済みテスト要約>"`（テキスト成果物は `--artifact <FILE>`）。
4. 独立 Reviewer セッション（可能なら読み取り専用）を起動し、**`$WORK_ID`（または `$WORK_FILE`）・未実装 Proposal・`review.json` 出力先パスのみ**を渡す（Implementer 会話履歴・推論過程・自己評価は渡さない）。完了通知を待つ。
5. FAIL 時はコアルール 6 に従い不足・過剰のみ修正して `collect`→再レビュー（`--since-last` 利用を案内）。PASS（終了コード `0`）後に Reviewer セッションと一時入力ファイルを後片付けして完了。表 UI が必要な場合は `--format html` で出力可。

## Role 2: Reviewer（読み取り専用・成果物編集禁止・低トークン原則）

1. 別セッションで自身の `reviewer_session` を確定し、`fidel show --work <WORK_ID> --compact`（同一 Reviewer 継続の再レビュー時のみ `--since-last`）を 1 回実行して指示・Expected・差分・`test_notes` を取得する（巨大な `<WORK_ID>.json` を直接丸読みしない）。
2. **原則 `fidel show` の差分のみで 4 方向の忠実性を検査する**（検出力を維持しつつコンテキスト浪費を防止）:
   - **追加読込は最小限**: diff 内の未定義参照・型不整合・既存規約との整合に具体的疑義がある箇所のみ、対象箇所の前後 ±30 行またはキーワード検索に限定して確認する（ファイル丸読み禁止）。
   - **テスト再実行は原則禁止**: `test_notes` とテスト差分を確認するのみ（未記録・明確な不審時のみ最小範囲で確認）。
   - 検査 4 方向: 指示原本・`amendments[]` → Expected（漏れ・根拠無し改訂は `unauthorized`）／Expected → Actual（未達は `missing`）／Actual → 指示原本（根拠無し・無関係混入は `unauthorized`、不可欠な周辺追従は許可）／Proposal → Actual（無断実装は `unauthorized`）。
3. `snapshot.diffs` の全 ID を `actual[].evidence` で網羅し、`review.json` をリポジトリ外へ出力（充足項目の `reason` は 1 文以内で簡潔にし、ブロッカーのみ具体的に記述。初回 2〜4 ターン・再レビュー 1〜2 ターンを目安に完結させる）:
   ```json
   {
     "snapshot": "sha256:...",
     "reviewer_session": "rev-...",
     "expected": [{"id":"E-001","verdict":"satisfied|missing|unauthorized|uncertain","actual_ids":["A-001"],"reason":"..."}],
     "actual": [{"id":"A-001","description":"...","evidence":["D-001"],"expected_ids":["E-001"],"basis":"E-001","verdict":"authorized|unauthorized|uncertain"}],
     "proposals": [{"description":"...","reason":"..."}],
     "findings": []
   }
   ```
   - `superseded` 項目は通常 `expected` に含めない（改訂自体が根拠無しのときのみ `unauthorized`）。`authorized` の Actual は有効な `expected_ids` と必ず紐づける。`findings` にはブロッカーのみ記載（改善案は `proposals`）。
4. `fidel check --work <WORK_ID> --review /tmp/f/review.json --format delta`（全体表は `--format markdown` / `--format html`）を実行し、結果と終了コード（`0`=PASS / `1`=FAIL）を Implementer へ返却する（成果物や PR 本文へ自動追記しない）。
