// 問題文の欄の「白紙から解き直す」（Phase 34。元の版の D-258。docs/windows-features-plan.md 17 章）の、押せるかと文字。
// tests/restart.test.ts で確かめるために、ここに置く
import type { ProblemId } from "../ipc/problem";
import type { Language, Target } from "../ipc/workspace";

// Rust 側の白紙から解き直した結果（scaffold.rs の Restarted）
export type Restarted = { main: string; old: string; input: string | null };

// パッケージの main の、パッケージからの相対の場所（Rust 側の scaffold::main_relative と同じ）
export function mainRelative(language: Language): string {
  return language === "rust" ? "src/main.rs" : language === "cpp" ? "main.cpp" : "main.py";
}

// 対象のパッケージの main の、作業領域のルートからの場所（タブの名前と同じ形）
export function mainPath(target: Target): string {
  const main = mainRelative(target.language);
  return target.package === "" ? main : `${target.package}/${main}`;
}

const same = (a: ProblemId, b: ProblemId) => a.contest === b.contest && a.task === b.task;

// 押せない理由。押せるなら null（AC34-11。元の版の画面の確かめの直し〔STATUS 595〕を初めから入れる：
// 紐付けを外していても、問題文の欄の問題がフォルダの問題と同じなら押せる）。
// target は実行の対象、folder はそのパッケージのフォルダから決まる問題、shown は問題文の欄の問題
export function restartBlocked(target: Target | null, folder: ProblemId | null, shown: ProblemId | null): string | null {
  if (target === null) {
    return "問題のパッケージの main（src/main.rs・main.cpp・main.py）を開いてください";
  }
  if (folder === null) {
    return "開いているパッケージのフォルダから問題が決まらないので使えません（「コンテストを作る」「この問題を作る」で作った <コンテスト>/<問題 ID>/ のフォルダで使えます）";
  }
  if (shown === null || !same(folder, shown)) {
    return `問題文の欄の問題（${shown?.task ?? "なし"}）が、開いているパッケージの問題（${folder.task}）と違うので使えません`;
  }
  return null;
}

// 手元の日時（"YYYYMMDD-HHMMSS"）。退避したファイルの名前に使う（F20 の 2。Rust 側が形を確かめる）
export function localStamp(date: Date): string {
  const pad = (value: number, width = 2) => String(value).padStart(width, "0");
  return `${pad(date.getFullYear(), 4)}${pad(date.getMonth() + 1)}${pad(date.getDate())}-${pad(date.getHours())}${pad(date.getMinutes())}${pad(date.getSeconds())}`;
}

// 解き直したあとの知らせ
export function restartNotice(result: Restarted): string {
  const text = `${result.main} を白紙から書き直しました（前の中身は同じフォルダの ${result.old}）`;
  return result.input ? `${text}。${result.input}` : text;
}
