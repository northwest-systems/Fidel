# FIDEL エージェント運用ルール（追記用テンプレート）

以下の内容を、FIDEL を適用したい対象プロジェクトの `AGENTS.md`（または利用する LLM エージェントのシステム指示ファイル）へ追記してください。これにより、エージェントが作業時に必ず `skills/fidel/SKILL.md` を使用します。

---

## FIDEL による指示適合性検証（必須）

実装・ドキュメント作成・PR 本文作成を行う際は、必ず `fidel` Skill（`skills/fidel/SKILL.md`）に従って作業すること。

1. **曖昧さの解消・計画策定・事前承認と固定**: 作業開始前に指示・仕様のあいまいな点や未決定事項を洗い出し、推測せず人間に質問してすべて解消する。そのうえで想定実装項目（Expected）・対象パス・除外事項・確認方法の計画を提示して人間の承認を得てから、指示原本と `expected.json` をリポジトリ外へ保存し `fidel begin` で固定する（並走セッション時は `--path <PATH>` で対象パスを限定する）。
2. **想定実装項目の改変禁止と途中改訂（`fidel amend`）**: 作業開始後に実装内容を正当化する目的で元の想定実装項目を上書き・削除しない。ユーザーから途中での要件追加・変更指示があった場合は、元の履歴を保持したまま `fidel amend` でユーザー指示原文と追加／置換 Expected を追記し、再収集・独立レビューを行う。
3. **範囲遵守と Proposal 分離**: 指示された内容のみを実装する。指示されていない改善案は実装せず Proposal として分離する。
4. **実差分の取得**: 作業後に `fidel collect` で実際の差分・成果物を取得する。検証データは対象リポジトリ外の OS 標準データ領域（`fidel path --work <WORK_ID>` で確認、Linux/WSL は `${XDG_DATA_HOME:-$HOME/.local/share}/fidel/<WORK_ID>.json`、Windows は `%LOCALAPPDATA%\fidel\<WORK_ID>.json`）に保存され、成果物へ自動追記しない。
5. **独立 Reviewer セッションによる検証と後片付け**: Implementer とは別の独立した LLM セッションで Reviewer を起動し、`<WORK_ID>.json` と未実装 Proposal のみを渡す（Implementer の会話履歴・推論過程・自己評価は渡さない）。同一セッションでの自己レビューによる代替を禁止する。完了後は Reviewer セッションと一時入力ファイルを後片付けする。
6. **最小差分による手戻りとループ防止**: FAIL 時は `## Required Delta`（または `fidel check --format delta`）に示された「不足（追加が必要）」と「過剰（削除・Proposal 分離・または amend）」の差分だけに対処し、充足済み箇所には触れない。解釈のズレ・判断不能・同一原因での再発・自動手戻り 2 回超過時はループせず即座に停止し、Required Delta を人間へ提示して判断を仰ぐ。
7. **完了条件**: 独立 Reviewer が `review.json` を作成し、`fidel check` が PASS（終了コード `0`）となるまで作業完了としない。
