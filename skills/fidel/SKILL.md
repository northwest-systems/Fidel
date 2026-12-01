---
name: fidel
description: Verify fidelity between user instructions and actual deliverables by separating Expected, Actual, and Proposal items with mandatory independent Implementer and Reviewer sessions.
---

# FIDEL Skill

FIDEL（Fidelity）は、指示された内容と実際の成果物を比較し、要求の不足、過剰実装、未承認の仕様決定、無関係な情報の混入を検出するための作業規則と検証手順を定義する。

FIDELは以下の3種類の項目を明確に分離して扱う。

- **Expected**: 指示原本および正式仕様から導かれる想定実装項目
- **Actual**: 実際の成果物（Git差分・テキスト成果物）に含まれる実装項目
- **Proposal**: 未承認・未実装の改善提案項目

技術的に合理的な変更であっても、指示された内容を逸脱していれば不適合（`unauthorized`）とする。

---

## 必須ルール

### 1. 想定実装項目の事前確定

- Implementerは作業開始前に、指示原本、対象Ticket、適用される正式仕様を確認する。
- 想定される実装内容を具体的な項目に分解し、ユーザーに提示する。各項目には以下を含める。
  - `id`: 項目ID（例: `E-001`）
  - `description`: 具体的な実装内容
  - `basis`: 指示原本または正式仕様内の確認可能な根拠
  - `verification`: 確認方法
- `expected.json` を作成し、`fidel begin` で保存してから実装を開始する。
- 想定実装項目の提示は必須とするが、明確な指示に対する毎回の承認待ちは不要とする。
- 未決定の仕様や追加要求については、独自に決定せずユーザーに承認を求める。
- AIが想定実装項目に追加しただけでは、新しい仕様を決定する根拠にはならない。

### 2. 想定実装項目の改変禁止

- 実装開始後に、実装内容を正当化する目的で想定実装項目を書き換えてはならない。
- ユーザーによる追加指示がある場合は、元の指示および想定実装項目を保持したうえで、新しい検証単位として `fidel begin` から扱う。

### 3. ImplementerとReviewerのセッション分離

- ImplementerとReviewerは必ず異なるLLMセッションとする。
- 同一セッション内での役割変更および自己レビューによる代替を禁止する。
- 同じモデルを使用することは許可する。
- Implementerによる事前の自己確認は許可するが、正式なレビューとして扱わない。
- 独立したReviewerによる検証が終了し、`fidel check` がPASS（終了コード `0`）となるまで作業完了としてはならない。
- Reviewerの起動は利用環境またはユーザーが担当する（`fidel` CLI自身はLLMを起動しない）。
- 独立レビューが実行できない場合は未検証として扱い、自己レビューへフォールバックしてはならない。
- CLIでのセッション識別子比較は記録・照合のための整合性検査であり、厳密なセッション認証・権限制御は外部の実行環境に委ねる。

### 4. Reviewerへ渡すコンテキスト

Reviewerには原則として以下のみを渡す。

- ユーザー指示の原本
- 対象Ticket（外部参照IDを含む）
- 適用される正式仕様
- 作業前に固定した想定実装項目（`fidel/<WORK_ID>.json` の `work`）
- 実際のGit差分・成果物（`fidel/<WORK_ID>.json` の `snapshot`）
- 未実装の提案項目（存在する場合）

Implementerの会話履歴、推論過程、自己評価は原則として渡さない。
検証に必要な既存コードや関連仕様は、Reviewerが追加で読み取ってよい。

### 5. Reviewerの権限

- Reviewerは検証と報告のみを担当する。
- 検証対象の成果物を変更してはならない。
- 問題を発見した場合はImplementerへ差し戻し、修正後に更新された成果物を再検証する。

### 6. 提案（Proposal）の分離

- 指示されていない改善案はProposalとして記録し、承認されるまで実装しない。
- Proposalの出力は必須ではない。存在しない場合は空配列 `[]` とする。
- 報告項目を埋めるための提案を生成してはならない。
- Proposalの存在自体はFAIL条件としない。

---

## Role 1: Implementer 手順

1. 指示原本・対象Ticket・正式仕様を読む。
2. 想定実装項目（`id`, `description`, `basis`, `verification`）を具体化する。
3. 想定実装項目をユーザーに提示する。
4. `expected.json` を作成し、`fidel begin` で指示原本・正式仕様・想定実装項目・セッション識別子・基準状態を固定する。
   ```sh
   fidel begin \
     --instruction instruction.md \
     --expected expected.json \
     --spec specification.md \
     --session <IMPLEMENTER_SESSION_ID>
   ```
   - 外部参照IDがある場合は `--external-ref <TICKET_ID>` を指定する。
   - Gitを使用しないテキスト成果物の場合は `--artifact <PATH>` で対象ファイルを指定し開始時点の内容を保存する。
   - Git管理下ではクリーンなworktreeが必要。未コミット変更がある場合は自動stash/reset/削除を行わず、ユーザーと状態を確認する。
5. 指示された内容のみを実装する。未承認の機能、制約、バリデーション、UI項目、デフォルト値、不要なリファクタリング、無関係な文言や他プロジェクト情報を混入させない。
6. 追加の改善案があれば実装せず、Proposalとして分離して記録する。
7. 実装完了後、`fidel collect` で実際の差分・成果物を取得する。
   ```sh
   fidel collect --work <WORK_ID>
   # PR本文などを追加する場合:
   fidel collect --work <WORK_ID> --artifact pr-body.md
   ```
8. `fidel/<WORK_ID>.json`（`work`・`snapshot`）と未実装のProposalのみを独立したReviewerセッションへ渡す（会話履歴・推論過程・自己評価は渡さない）。
9. 独立したReviewerの検証結果を待つ。
10. FAILの場合は指摘事項を修正し、再度 `fidel collect` を実行する（`expected.json` を都合よく書き換えない）。
11. 修正後のスナップショットに対して再度独立レビューを受ける。
12. `fidel check` がPASS（終了コード `0`）となった場合のみ作業完了とする。

---

## Role 2: Reviewer 手順

Reviewerは通常のコード品質レビューと混同せず、指示に対する成果物の忠実性のみを検査する。成果物を変更してはならない。

1. Implementerとは別の独立したセッションで開始する。
2. `fidel/<WORK_ID>.json` の `work` から指示原本・対象Ticket・正式仕様を確認する。
3. `fidel/<WORK_ID>.json` の `work.expected` を指示原本・正式仕様と照合する（**指示原本 → Expected**）。
   - 指示内容がすべて含まれているか
   - 指示されていない項目が含まれていないか（含まれていれば `unauthorized`）
   - 正式仕様を無断で拡張していないか
4. `fidel/<WORK_ID>.json` の `snapshot`（実際の差分・テキスト成果物）から実実装項目（Actual）を意味単位で抽出する。
   - ファイル単位だけでなく、機能・動作・制約・UI項目・入出力・デフォルト値・文言・主張・テストで固定される仕様ごとに分離して評価する。
   - 要求実現に不可欠な内部実装は許可するが、新しい外部仕様の決定を内部実装として正当化してはならない。
5. 以下の4方向の比較を必ず実施する。
   - **指示原本 → Expected**: 抽出漏れや未承認仕様の混入がないか
   - **Expected → Actual**: 想定実装が存在し達成条件を満たしているか（漏れがあれば `missing`）
   - **Actual → 指示原本**: 実装内容に正当な根拠があるか、不要な機能・制約・既存仕様変更・無関係な情報がないか（根拠がなければ `unauthorized`）
   - **Proposal → Actual**: 提案が無断で実装・混入していないか
6. 検証対象外の未取得・バイナリ差分（`snapshot.unverified`）がないか確認し、全差分ID（`D-001` 等）を漏れなく `actual[].evidence` でカバーする。
7. `review.json` を生成する。
   ```json
   {
     "snapshot": "sha256:...",
     "reviewer_session": "session-b",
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
   fidel check --work <WORK_ID> --review review.json
   ```
9. 生成されたレポートと終了コード（`0`: PASS / `1`: FAIL）を提出する。レポートを対象プロジェクトのコード、ドキュメント、PR本文へ自動追記してはならない。
