// 提出の前の検査の注意の下に添える出典の行（SubmissionPanel.tsx。小さな作業 1 の件 3）

// 出典（src-tauri/src/submit.rs の JUDGE_CRATES_NOTE と同じ）
export const JUDGE_CRATES_NOTE = "ジャッジのクレートは、AtCoder の 2025/10 版の言語の一覧（2026-10-14 に確認）のものです";

// 送ろうとしたファイル file の注意に添える出典。ジャッジのクレートの出典なので、Rust（.rs）の提出のときだけ。
// C++・Python の注意には添えない（なければ null）
export function judgeNoteFor(file: string): string | null {
  return file.toLowerCase().endsWith(".rs") ? JUDGE_CRATES_NOTE : null;
}
