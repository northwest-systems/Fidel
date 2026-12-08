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

### 1. 事前定義：曖昧さの解消・計画策定・人間の承認（`fidel begin` の前に必須）

手戻りや差し戻しループの最大の原因は、定義時の曖昧さを残したまま実装を始めることにある。作業開始前（`fidel begin` の実行前）に以下を必ず実施する。

1. **曖昧な点の洗い出しと質問**: ユーザー指示・対象チケット・関連仕様を読み、対象範囲（変更してよいファイル／変更してはいけない除外事項）、期待する挙動、境界条件、エラー処理、既存仕様との整合、完了条件に**あいまいな点や未決定事項がないか**を確認する。あいまいな点が 1 つでもある場合は、LLM が推測・補完して決め打ちせず、**必ず人間に質問してあいまいな点をすべてなくす**。
2. **計画の提示と承認取得**: 曖昧さを解消したら、実装前に以下の計画を簡潔にまとめて人間へ提示し、**明示的な承認を求める**。
   - 想定実装項目（Expected：`id`・具体的な実装内容・根拠・確認方法）
   - 対象パス（`--path`）および除外事項（触らない範囲・やらないこと）
   - 影響範囲と検証手順
3. **承認内容の固定**: 人間から計画の承認を得てから、ユーザー依頼原文・承認済み回答・確定計画を指示原本ファイル（`instruction.md`）および `expected.json` に記録し、`fidel begin` で固定して実装を開始する。AI が想定実装項目に追加しただけでは、新しい仕様を決定する根拠にはならない。

### 2. 指示原本（`--instruction`）に入れる内容

`--instruction` に渡す指示原本ファイルには以下を原文のまま記録する。

- **必ず入れるもの**:
  - ユーザーからの依頼文の原文（要約・言い換えしない）
  - 外部のチケット／タスク管理を併用する場合は、対象チケットの確定内容（ID・タイトル・対象パス・除外事項・達成条件・手順等）
  - 事前質問で得た人間の確定回答および承認済みの計画内容
- **入れないもの**:
  - Implementer 自身の未承認の推論・設計メモ・自己解釈・追加案
  - 無関係な会話ログや別 Ticket の内容

### 3. 想定実装項目（Expected）を拾う元と粒度の決まり

Implementer と Reviewer の判断基準がズレて差し戻しが繰り返されるのを防ぐため、Expected の抽出元を以下に固定する。

- **拾う元（正本）**:
  1. 指示原本（ユーザー依頼原文・事前質問の確定回答・承認済み計画）に明記された要求事項
  2. 対象チケットの達成条件・手順・除外事項（やらないことの遵守）
  3. `--spec` で渡した正式仕様のうち、今回の指示原本・対象チケットが直接適用対象として指定した要件のみ
- **拾わないもの**:
  - `--spec` 内のうち今回の指示・対象チケットに関係しない節
  - 要求を実現するための純粋な内部実装手段（補助関数の分割、変数名、内部構造の整理など。ただし「テスト追加」等の明示要求は項目に含める）
  - 未承認の改善案（Proposal へ分離する）
- **記載ルール**:
  - 原則として 1 要求／1 達成条件につき 1 項目とし、各項目に以下を含める。
    - `id`: 項目ID（例: `E-001`）
    - `description`: 具体的な実装内容
    - `basis`: 指示原本または対象仕様内の確認可能な出典（例: `instruction.md: 箇条書き2`, `Ticket #123 達成条件1`）
    - `verification`: 確認方法
  - 事前承認を得た内容で `expected.json` を作成し、`fidel begin` で保存してから実装を開始する。

### 4. 想定実装項目の改変禁止とユーザーによる途中変更・追加（`fidel amend`）

- 実装開始後に、実装内容を正当化する目的で元の想定実装項目を上書き・削除してはならない。
- ユーザーから途中での要件追加・仕様変更・取り消しの指示があった場合は、元の指示と元の想定実装項目を保持したまま `fidel amend` で追記する（未コミット作業の途中でも基準コミットを保ったまま追記でき、既存のスナップショット／レビューは自動失効する）。
  ```sh
  fidel amend --work "$WORK_ID" \
    --instruction /tmp/fidel-work/amend-1.md \
    --expected /tmp/fidel-work/amend-1-expected.json \
    --supersede E-001 \
    --path src/extra.rs
  ```
  - `--instruction` にはユーザーからの追加・変更指示の原文を必ず入れる。
  - 仕様変更や取り消しで不要になった旧項目は `--supersede <ID>` で置換済みとし、新しい要件には新しい ID（例: `E-002`）を振る。
  - `--path` によるスコープ拡張は、最初から `--path` で開始した作業にのみ追加できる（リポジトリ全体対象で開始した作業のスコープを後から狭めることはできない）。
  - 独立 Reviewer は初回指示だけでなく `work.amendments[]` の各改訂指示原文と追加／置換 Expected の根拠も必ず検査し、ユーザー指示に根拠がない改訂は `unauthorized` と判定する。

### 5. 並走セッションでの作業スコープ分離（`--path`）

- 同じ Git 作業ツリーで別セッションが並行作業している場合、または変更対象が特定パスに決まっている場合は、`fidel begin` に `--path <PATH>`（ファイルまたはディレクトリ、複数指定可。対象パスが事前に指定されている場合はそのパスと一致させる）を必ず指定する。
- `--path` を指定すると、`begin` のクリーン確認・`collect` の差分／未追跡収集・`check` の失効判定がすべて指定パス配下だけに閉じるため、別セッションがスコープ外を変更しても停止・混入・失効しない。
- `--path` を省略した場合は従来通り作業ツリー全体が対象となる。未コミット変更がある場合は自動 stash / reset / 削除を行わず、ユーザーと状態を確認するか `--path` で対象を絞る。

### 6. セッション識別子の取り方

- Implementer と Reviewer は必ず異なる LLM セッションとし、同一セッション内での役割変更・自己レビューを禁止する。
- セッション識別子は以下の優先順で取得する。
  1. 実行環境が提供するセッション／会話 ID（環境変数やホストが発行する会話・サブエージェント ID 等）。
  2. 環境変数等が取得できない場合は、セッションごとに一意な識別子を役割別プレフィックス付きで採番する（例: Implementer は `impl-<ticket_or_topic>-<YYYYMMDDTHHMMSSZ>`、Reviewer は `rev-<WORK_ID>-<attempt>`）。
- 同一セッション内で別名を捏造して Reviewer を名乗ってはならない。独立レビューが実行できない場合は未検証として扱い、自己レビューへフォールバックしない。

### 7. Reviewer へ渡すコンテキストと権限

Reviewer には原則として以下のみを渡す。

- `fidel path --work <WORK_ID>` で得た `<WORK_ID>.json`（`work` に指示原本・対象 Ticket ID・正式仕様・固定済み Expected・`scope_paths`、`snapshot` に実差分・成果物が入る）
- 未実装の Proposal 一覧（存在する場合）
- `review.json` の書き出し先パス（対象リポジトリ外の一時パス）

Implementer の会話履歴、推論過程、自己評価は原則として渡さない。
検証に必要な既存コードや関連仕様は、Reviewer が追加で読み取ってよい。
Reviewer は検証と報告のみを担当し、検証対象の成果物を変更してはならない。

### 8. Reviewer の立て方・終わりの待ち方・後片付け

`fidel` CLI 自身は LLM を起動しないため、利用環境に応じて以下の手順で Reviewer セッションを運用する。

- **立て方（Launch）**:
  - サブエージェントや別セッション起動機能を持つ実行環境では、Implementer とは別の独立セッション（可能なら読み取り専用権限）を新規起動し、上記コンテキストと Role 2 手順（または `fidel` Skill の読み込み指示）を渡す。
  - 自動起動機能がない環境では、別ターミナルまたは別会話で独立セッションを開き、`work_file` パスと `review.json` 出力先パスを渡す。
- **終わりの待ち方（Wait）**:
  - 実行環境の完了通知、または Reviewer からの完了報告で `fidel check` の完了（終了コード `0` または `1`）とレポート返却を確認する（無意味な連続ポーリングは行わない）。
- **後片付け（Cleanup）**:
  - `fidel check` が PASS（終了コード `0`）となったら、起動した Reviewer 用セッション／サブエージェントを終了・解放する。
  - リポジトリ外に作成した一時入力ファイル（`instruction.md`、`expected.json`、`review.json` 等）を削除する。データ領域の `<WORK_ID>.json` は検証記録として残してよい。

### 9. 提案（Proposal）の分離

- 指示されていない改善案は Proposal として記録し、承認されるまで実装しない。
- Proposal の出力は必須ではない。存在しない場合は空配列 `[]` とする。
- 報告項目を埋めるための提案を生成してはならない。
- Proposal の存在自体は FAIL 条件としない。

### 10. 手戻り時の「必要な差（Required Delta）」のみ修正とループ防止

FIDEL の手戻りは、成果物を全面的に作り直すためではなく、**「何が足りなくて、今何が多いか」の必要な差分だけを解消して最短で収束させる**ために行う。

- **必要な差分だけを扱う**:
  - `fidel check` が FAIL の場合は、レポート先頭の `## Required Delta`（または `fidel check --work <WORK_ID> --review <FILE> --format delta`）に表示される以下の差分だけを確認する。
    - **不足（追加が必要）**: 未達の Expected 項目について最小限の実装のみ追加する。
    - **過剰（削除・Proposal分離・または amend）**: 指摘されたファイル／差分のみを元に戻すか Proposal へ分離する（ユーザーからの途中追加指示であれば `fidel amend` で追記する）。
    - **充足済み（変更不要）**: すでに PASS している項目には触れない（無関係なリファクタリングや再編集で新たな不適合を生まない）。
- **作業ループの防止（上限と停止基準）**:
  - 明確な実装漏れや意図しない余計な差分など機械的に直せるものだけをピンポイントで修正し、再収集・再検証する。
  - 以下のいずれかに該当したら、**自動で試行錯誤のループを続けず即座に停止し、不足・過剰の差分一覧（Required Delta）だけを人間へ提示して判断（追加修正 / `fidel amend` / 取り消し）を仰ぐ**。
    1. 要件の解釈ズレ・仕様の曖昧さがある、または過剰と判定された変更を削るべきか `fidel amend` で正式化すべきか判断できない場合
    2. 同じ原因で 2 回以上 FAIL した場合
    3. 1 作業内での自動手戻り再検証が **最大 2 回** に達しても PASS しない場合

---

## Role 1: Implementer 手順

1. 指示原本・対象 Ticket・正式仕様を読み、必須ルール 1 に従って**あいまいな点や未決定事項がないか洗い出す**。あいまいな点がある場合は、実装前に人間に質問してすべて解消する。
2. 必須ルール 1・3 に従い、想定実装項目（`id`, `description`, `basis`, `verification`）・対象パス・除外事項・確認方法を含む**計画を立てて人間へ提示し、明示的な承認を得る**。
3. 承認された内容に基づき、リポジトリ外の一時ディレクトリに指示原本ファイル（`instruction.md`：必須ルール 2）と `expected.json` を作成する。
4. セッション識別子を必須ルール 6 に従って取得し、`fidel begin` で固定する。各サブコマンドの詳細は `fidel begin --help` 等で確認できる。
   ```sh
   WORK_ID=$(fidel begin \
     --instruction /tmp/fidel-work/instruction.md \
     --expected /tmp/fidel-work/expected.json \
     --spec specification.md \
     --path src/target.rs \
     --external-ref TICKET-123 \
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
8. 必須ルール 7・8 に従い、`$WORK_FILE` と未実装 Proposal のみを独立した Reviewer セッションへ渡して起動し、完了を待つ。
9. FAIL の場合は必須ルール 10 に従い、`## Required Delta`（または `--format delta`）に示された**不足・過剰の差分だけ**に対処し、充足済み項目には触れずに `fidel collect` と再レビューを行う（`expected.json` を都合よく書き換えない）。自動手戻りは最大 2 回までとし、解釈ズレや 2 回超過時はループせず Required Delta を人間へ提示して判断を仰ぐ。
10. `fidel check` が PASS（終了コード `0`）となったら、必須ルール 8 の後片付けを行って作業完了とする。

---

## Role 2: Reviewer 手順

Reviewer は通常のコード品質レビューと混同せず、指示に対する成果物の忠実性のみを検査する。成果物を変更してはならない。

1. Implementer とは別の独立したセッションで開始し、必須ルール 6 に従って自身の `reviewer_session` を確定する。
2. 渡された `<WORK_ID>.json`（`fidel path --work <WORK_ID>`）の `work` から指示原本・対象 Ticket・正式仕様・`scope_paths`・`amendments[]`（途中変更・追加履歴）を確認する。
3. `work.expected` および `work.amendments[]` を指示原本・各改訂指示原文・対象仕様と照合する（**指示原本 → Expected**）。必須ルール 3 の正本基準に照らし、以下を確認する。
   - 正本（初回指示および各 `amendment.instruction`）に明記された要求がすべて有効な Expected に含まれているか
   - 正本に根拠のない仕様拡張や、ユーザー指示に裏付けのない改訂が含まれていないか（含まれていれば `unauthorized`）
   - `--supersede` された旧項目が正当な改訂指示に基づく置換／取り消しか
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
   # 不足・過剰の必要な差分のみを短く確認する場合:
   fidel check --work <WORK_ID> --review /tmp/fidel-work/review.json --format delta
   ```
9. 生成されたレポート（FAIL 時は `## Required Delta` を含む不足・過剰の差分）と終了コード（`0`: PASS / `1`: FAIL）を Implementer へ返却する。レポートを対象プロジェクトのコード、ドキュメント、PR 本文へ自動追記してはならない。
