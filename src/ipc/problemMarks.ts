// 自力・解説の記録（Phase 33。元の版の D-257。docs/windows-features-plan.md 16 章）と、
// 解き直しの印（Phase 34。元の版の D-258。17 章）。Rust 側は src-tauri/src/problem_marks.rs
import { invoke } from "@tauri-apps/api/core";

// self は自力 AC、editorial は解説 AC
export type Solved = "self" | "editorial";

// 問題ごとの入れ物（Phase 34 で retry を足した。F20 の 1）。retry は解き直しの印を付けた日（"YYYY-MM-DD"）。
// solvedOn は「自力」「解説」を付けた日（"YYYY-MM-DD"。Phase 37 で足した。F23。Phase 36 までに付けた記録にはない）。
// memo は問題ごとのメモ、memoOn はメモを最後に書いた日（"YYYY-MM-DD"。Phase 39 で足した。F26）
export type Mark = { solved?: Solved; solvedOn?: string; retry?: string; memo?: string; memoOn?: string };

// 問題 ID → 記録（記録も印もメモもない問題は入らない）
export type Marks = Record<string, Mark>;

// 全部の記録（読むだけ。読めず退避したときは、Rust 側が 1 回だけ知らせる）
export function problemMarks(): Promise<Marks> {
  return invoke<Marks>("problem_marks");
}

// problem の記録を solved にする（null なら外す。印は残す）。on は付けた日（"YYYY-MM-DD"。記録が変わったときに Rust 側が使う）。
// 変えたあとの全部を返す。失敗したら reject（ファイルは今のまま）
export function setProblemMark(problem: string, solved: Solved | null, on: string): Promise<Marks> {
  return invoke<Marks>("set_problem_mark", { problem, solved, on });
}

// problem の解き直しの印を、on の日（"YYYY-MM-DD"）にする（null なら外す。記録は残す）。変えたあとの全部を返す
export function setProblemRetry(problem: string, on: string | null): Promise<Marks> {
  return invoke<Marks>("set_problem_retry", { problem, on });
}

// problem のメモを memo にする（空・空白だけなら消す。ほかの値は残す）。on は書いた日（"YYYY-MM-DD"。中身が変わったときに Rust 側が使う）。
// memo は 10,000 文字まで（画面が切ってから送る）。変えたあとの全部を返す。失敗したら reject（ファイルは今のまま。Phase 39。F26）
export function setProblemMemo(problem: string, memo: string, on: string): Promise<Marks> {
  return invoke<Marks>("set_problem_memo", { problem, memo, on });
}
