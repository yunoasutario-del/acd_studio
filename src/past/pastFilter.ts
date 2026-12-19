// 過去問の表の絞り込み（Phase 40。元の版の D-264。docs/windows-features-plan.md 23 章・F27）。
// 状況（6 つ）と diff の範囲（下限・上限を数で入れる）で、表のますが合うかを決める。合わないますは薄くし、合うますのない回は隠す。
// 画面（PastProblems.tsx）に頼らない純粋な関数だけを置き、tests/pastFilter.test.ts で確かめる。通信はしない
import type { PastCell, PastRow, PastView } from "../ipc/atcoderProblems";
import type { Marks } from "../ipc/problemMarks";
// node のテストからも読めるように、拡張子を付ける（tsconfig の allowImportingTsExtensions）
import { markOf, retryOf } from "./pastTab.ts";

// 状況。all すべて・notAc AC していない・untouched 手を付けていない・editorial 解説 AC・self 自力 AC・retry 解き直し
export type StatusFilter = "all" | "notAc" | "untouched" | "editorial" | "self" | "retry";

// 選択欄に出す順。needsStatus は、判定に AC 状況が要るもの（AC 状況を出していないときは押せない。F27 の 2）
export const STATUS_FILTERS: readonly { value: StatusFilter; label: string; needsStatus: boolean }[] = [
  { value: "all", label: "すべて", needsStatus: false },
  { value: "notAc", label: "AC していない", needsStatus: true },
  { value: "untouched", label: "手を付けていない", needsStatus: true },
  { value: "editorial", label: "解説 AC", needsStatus: true },
  { value: "self", label: "自力 AC", needsStatus: true },
  { value: "retry", label: "解き直し", needsStatus: false },
];

// 絞り込み（App.tsx が持ち、アプリを開いている間だけ覚える。表の種類によらず 1 つ。F27 の 4）。
// min・max は欄に入れた文字のまま（JOI の表でも消さない。足す条件 c）
export type PastFilter = { status: StatusFilter; min: string; max: string };

export const PAST_FILTER_DEFAULT: PastFilter = { status: "all", min: "", max: "" };

// 合う問題が 1 つもないとき、表の代わりに出す
export const NO_MATCH_TEXT = "絞り込みに合う問題がありません。";

// diff の欄の読み方。null は空（決めない）、"unreadable" は整数として読めない
export type Bound = number | null | "unreadable";

// 前後の空白を除き、全角の数字も読む（NFKC）。0 以上の整数（数字だけ）を使う（F27 の 3）
export function readBound(text: string): Bound {
  const trimmed = text.normalize("NFKC").trim();
  if (trimmed === "") {
    return null;
  }
  if (!/^[0-9]+$/.test(trimmed)) {
    return "unreadable";
  }
  const value = Number(trimmed);
  return Number.isSafeInteger(value) ? value : "unreadable";
}

function needsStatus(status: StatusFilter): boolean {
  return STATUS_FILTERS.some((item) => item.value === status && item.needsStatus);
}

// 選択欄の項目を押せないか（AC 状況を出していないとき、AC 状況が要る 4 つ）
export function statusDisabled(status: StatusFilter, showStatus: boolean): boolean {
  return !showStatus && needsStatus(status);
}

// diff のある表か（JOI の表は diff の代わりに問題の記号を出し、AWC の表は AtCoder Problems に diff がないので、
// diff の絞り込みは使わない。AC40-04。AWC は小さな作業 2 の件 6）
export function tableHasDifficulty(category: string): boolean {
  return category !== "joi" && category !== "awc";
}

// 今の表のこと（diff があるか・AC 状況を出しているか・表の名前〔diff がない表の知らせに使う。小さな作業 2 の件 6〕）
export type FilterTable = { hasDifficulty: boolean; showStatus: boolean; name?: string };

// 今の表で使う絞り込み
export type ResolvedFilter = {
  // 絞っているか（false なら、すべてのますが合い、「絞り込み：N 問」は出さない）
  active: boolean;
  // 状況で絞るもの（絞らないなら null）
  status: StatusFilter | null;
  // diff の下限・上限（決めないなら null）
  min: number | null;
  max: number | null;
  // 下限が上限より大きく、合う問題がない
  none: boolean;
  // 表の上に出す知らせ
  notices: string[];
};

// 欄の文字と今の表から、使う絞り込みを決める。渡した filter は変えない
export function resolveFilter(filter: PastFilter, table: FilterTable): ResolvedFilter {
  const notices: string[] = [];
  let status: StatusFilter | null = filter.status === "all" ? null : filter.status;
  if (status !== null && statusDisabled(status, table.showStatus)) {
    // 選んだものは覚えたまま、この表では状況で絞らない
    notices.push("AC 状況を出していないので、状況では絞り込んでいません");
    status = null;
  }
  let min: number | null = null;
  let max: number | null = null;
  let none = false;
  const low = readBound(filter.min);
  const high = readBound(filter.max);
  if (!table.hasDifficulty) {
    if (low !== null || high !== null) {
      notices.push(`${table.name ? `${table.name} の表` : "この表"}には diff がないので、diff では絞り込んでいません`);
    }
  } else {
    const lowBad = low === "unreadable";
    const highBad = high === "unreadable";
    if (lowBad || highBad) {
      const side = lowBad && highBad ? "下限と上限" : lowBad ? "下限" : "上限";
      notices.push(`diff の${side}は整数として読めないので、使っていません`);
    }
    min = typeof low === "number" ? low : null;
    max = typeof high === "number" ? high : null;
    if (min !== null && max !== null && min > max) {
      notices.push("diff の下限が上限より大きいので、合う問題はありません");
      none = true;
    }
  }
  const active = status !== null || min !== null || max !== null;
  return { active, status, min, max, none, notices };
}

function statusMatches(cell: PastCell, marks: Marks, status: StatusFilter): boolean {
  switch (status) {
    case "all":
      return true;
    case "notAc":
      return cell.status !== "ac";
    case "untouched":
      return cell.status === null;
    case "editorial":
    case "self":
      return cell.status === "ac" && markOf(marks, cell.problem) === status;
    case "retry":
      return retryOf(marks, cell.problem) !== undefined;
  }
}

// ますが絞り込みに合うか。diff で絞っているとき、diff のない問題は合わない。比べるのはますに出している数（試験的な推定も同じ数）
export function cellMatches(cell: PastCell, marks: Marks, resolved: ResolvedFilter): boolean {
  if (!resolved.active) {
    return true;
  }
  if (resolved.none) {
    return false;
  }
  if (resolved.status !== null && !statusMatches(cell, marks, resolved.status)) {
    return false;
  }
  if (resolved.min !== null || resolved.max !== null) {
    const value = cell.difficulty?.value;
    if (value === undefined) {
      return false;
    }
    if (resolved.min !== null && value < resolved.min) {
      return false;
    }
    if (resolved.max !== null && value > resolved.max) {
      return false;
    }
  }
  return true;
}

// 表の 1 回と、ますごとの合う・合わない（columns と同じ並び。ますのない所は false）
export type FilteredRow = { row: PastRow; matches: boolean[] };

// 合うますのある回だけ（絞っていなければ全部の回）と、合うますの数（2 回出る問題は、ますの数だけ数える）
export function filterRows(view: PastView, marks: Marks, resolved: ResolvedFilter): { rows: FilteredRow[]; count: number } {
  let count = 0;
  const rows: FilteredRow[] = [];
  for (const row of view.rows) {
    const matches = row.cells.map((cell) => cell !== null && cellMatches(cell, marks, resolved));
    const matched = matches.filter(Boolean).length;
    count += matched;
    if (!resolved.active || matched > 0) {
      rows.push({ row, matches });
    }
  }
  return { rows, count };
}

// 表の上の「絞り込み：N 問」（絞っていなければ出さない）
export function filterCountText(resolved: ResolvedFilter, count: number): string {
  return resolved.active ? `絞り込み：${count} 問` : "";
}

// 「解除」を押せるか：状況が「すべて」でないか、下限・上限のどちらかに文字がある（読めない文字・空白でも。足す条件 b）
export function canClear(filter: PastFilter): boolean {
  return filter.status !== "all" || filter.min !== "" || filter.max !== "";
}
