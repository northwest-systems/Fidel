# FIDEL エージェント運用ルール（追記用テンプレート）

以下の内容を、FIDEL を適用したい対象プロジェクトの `AGENTS.md`（または利用する LLM エージェントのシステム指示ファイル）へ追記してください。これにより、エージェントが作業時に必ず `skills/fidel/SKILL.md` を使用します。

---

## FIDEL による指示適合性検証（必須）

実装・ドキュメント作成・PR 本文作成を行う際は、必ず `fidel` Skill（`skills/fidel/SKILL.md`）に従って作業すること。

1. **指示原本と想定実装項目の事前確定**: 作業開始前にユーザー依頼原文・対象 Ticket/Job 定義・承認済み回答をリポジトリ外の指示原本ファイルへ保存し、その正本範囲から想定実装項目（Expected）を具体化してユーザーに提示し、`fidel begin` で固定してから作業を開始する（並走セッション時は `--path <PATH>` で対象パスを限定する）。未決定の仕様や追加要求は独自に決定せず承認を求める。
2. **想定実装項目の改変禁止**: 作業開始後に実装内容を正当化する目的で想定実装項目を書き換えない。追加指示は新しい検証単位として扱う。
3. **範囲遵守と Proposal 分離**: 指示された内容のみを実装する。指示されていない改善案は実装せず Proposal として分離する。
4. **実差分の取得**: 作業後に `fidel collect` で実際の差分・成果物を取得する。検証データは対象リポジトリ外の OS 標準データ領域（`fidel path --work <WORK_ID>` で確認、Linux/WSL は `${XDG_DATA_HOME:-$HOME/.local/share}/fidel/<WORK_ID>.json`、Windows は `%LOCALAPPDATA%\fidel\<WORK_ID>.json`）に保存され、成果物へ自動追記しない。
5. **独立 Reviewer セッションによる検証と後片付け**: Implementer とは別の独立した LLM セッションで Reviewer を起動し、`<WORK_ID>.json` と未実装 Proposal のみを渡す（Implementer の会話履歴・推論過程・自己評価は渡さない）。同一セッションでの自己レビューによる代替を禁止する。完了後は Reviewer セッションと一時入力ファイルを後片付けする。
6. **完了条件**: 独立 Reviewer が `review.json` を作成し、`fidel check` が PASS（終了コード `0`）となるまで作業完了としない。
