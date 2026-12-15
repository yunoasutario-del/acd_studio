// 問題文の欄の「生成器と愚直解を作る」（Phase 35。元の版の D-259。docs/windows-features-plan.md 18 章・F21）の、押せるかと知らせの文。
// tests/randomPrograms.test.ts で確かめるために、ここに置く（@tauri-apps/api を読まない）
import type { ProblemId } from "../ipc/problem";
import type { Target } from "../ipc/workspace";
import { restartBlocked } from "./restart.ts";

// Rust 側の結果（scaffold.rs の RandomPrograms）。パスは作業領域のルートからの相対パス
export type RandomPrograms = {
  // 新しく作ったファイル（examples/gen.*・naive.*）
  created: string[];
  // すでにあったので、そのままにしたファイル（上書きしない）
  existed: string[];
  // 置けなかった理由
  error: string | null;
  // 生成器についての知らせ（問題文がない・形式を読めなかった）
  note: string | null;
};

// 押せない理由。押せるなら null。「白紙から解き直す」と同じ条件（F21 の 8：フォルダから決まる問題を、問題文の欄に出しているとき）
export function randomBlocked(target: Target | null, folder: ProblemId | null, shown: ProblemId | null): string | null {
  return restartBlocked(target, folder, shown);
}

const fileName = (path: string) => path.slice(path.lastIndexOf("/") + 1);

// 置いた結果を短く説明する。何もなければ null（古い形の結果で random がないときも）
export function describeRandom(random: RandomPrograms | null | undefined): string | null {
  if (!random) {
    return null;
  }
  if (random.error !== null) {
    return `生成器と愚直解は置けませんでした：${random.error}`;
  }
  const parts: string[] = [];
  if (random.created.length > 0) {
    parts.push(`examples/ に ${random.created.map(fileName).join("・")} を作りました`);
  }
  if (random.existed.length > 0) {
    parts.push(`examples/ の ${random.existed.map(fileName).join("・")} はすでにあるので変えていません`);
  }
  if (random.note !== null) {
    parts.push(random.note);
  }
  return parts.length > 0 ? parts.join("。") : null;
}

// 「…」の「生成器と愚直解を作る」のあとの知らせ
export function randomNotice(random: RandomPrograms): string {
  return describeRandom(random) ?? "生成器と愚直解は作っていません";
}
