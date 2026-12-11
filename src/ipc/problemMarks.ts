// 自力・解説の記録（Phase 33。元の版の D-257。docs/windows-features-plan.md 16 章。src-tauri/src/problem_marks.rs）
import { invoke } from "@tauri-apps/api/core";

// self は自力 AC、editorial は解説 AC
export type Solved = "self" | "editorial";

// 問題 ID → 記録（記録のない問題は入らない）
export type Marks = Record<string, Solved>;

// 全部の記録（読むだけ。読めず退避したときは、Rust 側が 1 回だけ知らせる）
export function problemMarks(): Promise<Marks> {
  return invoke<Marks>("problem_marks");
}

// problem の記録を solved にする（null なら外す）。変えたあとの全部を返す。失敗したら reject（ファイルは今のまま）
export function setProblemMark(problem: string, solved: Solved | null): Promise<Marks> {
  return invoke<Marks>("set_problem_mark", { problem, solved });
}
