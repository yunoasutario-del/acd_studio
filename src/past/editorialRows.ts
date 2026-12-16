// 「過去問」の「解説 AC」の一覧（Phase 37。元の版の D-261。docs/windows-features-plan.md 20 章）の出し方。
// tests/editorialRows.test.ts で確かめるために、ここに置く
import type { RetryInfo, RetryView } from "../ipc/atcoderProblems";
import type { Marks } from "../ipc/problemMarks";

// 一覧の 1 行。solvedOn は「解説」を付けた日（前の版の記録は null）、retry は解き直しの印を付けた日（なければ null）。
// info は Rust 側から届いた場所・diff・AC 状況（まだ届いていなければ null）
export type EditorialRow = { problem: string; solvedOn: string | null; retry: string | null; info: RetryInfo | null };

// 並べ方：付けた日（入れた順）・問題（問題 ID の順）・diff
export type EditorialSortKey = "date" | "problem" | "diff";
export type EditorialSort = { key: EditorialSortKey; descending: boolean };

// 最初の並べ方：付けた日の降順（D-261）
export const EDITORIAL_SORT_DEFAULT: EditorialSort = { key: "date", descending: true };

// 「解説」を付けた問題の ID（ID の順。自分の項目だけ）。一覧の情報を読み直すかを決めるのに使う
export function editorialProblemIds(marks: Marks): string[] {
  return Object.keys(marks)
    .filter((problem) => marks[problem].solved === "editorial")
    .sort();
}

const compareText = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

// 並べ方の値（付けた日・diff は、ないこともある）
function sortValue(row: EditorialRow, key: EditorialSortKey): string | number | null {
  if (key === "date") {
    return row.solvedOn;
  }
  if (key === "problem") {
    return row.problem;
  }
  return row.info?.difficulty?.value ?? null;
}

// 一覧の行：「解説」を付けた問題を、sort の順に並べる。値のないもの（日付のない記録・diff のない問題）は、どちらの向きでも後ろ。
// 同じ値は問題 ID の昇順（F23 の 8）
export function editorialRows(marks: Marks, view: RetryView | null, sort: EditorialSort): EditorialRow[] {
  const infos = new Map(view?.problems.map((info) => [info.problem, info]) ?? []);
  const rows = editorialProblemIds(marks).map((problem) => ({
    problem,
    solvedOn: marks[problem].solvedOn ?? null,
    retry: marks[problem].retry ?? null,
    info: infos.get(problem) ?? null,
  }));
  return rows.sort((a, b) => {
    const x = sortValue(a, sort.key);
    const y = sortValue(b, sort.key);
    if (x !== null && y !== null && x !== y) {
      const order = typeof x === "number" && typeof y === "number" ? x - y : compareText(String(x), String(y));
      return sort.descending ? -order : order;
    }
    if (x === null && y !== null) {
      return 1;
    }
    if (x !== null && y === null) {
      return -1;
    }
    return compareText(a.problem, b.problem);
  });
}

// 見出しを押したときの次の並べ方。同じ見出しなら向きを入れ替える。ほかの見出しなら、付けた日は降順（新しい順）、問題と diff は昇順から（T3 で決めた）
export function nextSort(current: EditorialSort, pressed: EditorialSortKey): EditorialSort {
  if (current.key === pressed) {
    return { key: pressed, descending: !current.descending };
  }
  return { key: pressed, descending: pressed === "date" };
}

// 見出しの印：今の並べ方の見出しに ▲（昇順）か ▼（降順）
export function sortMark(sort: EditorialSort, key: EditorialSortKey): string {
  if (sort.key !== key) {
    return "";
  }
  return sort.descending ? "▼" : "▲";
}

// 付けた日の文字（前の版の記録は日付がないので「—」）
export function dayText(on: string | null): string {
  return on ?? "—";
}

// 「解き直し」の列：印があれば押された見た目と付けた日。記録を読めていない・保存している間は押せない（F23 の 10）
export function retryCell(row: EditorialRow, busy: boolean): { pressed: boolean; date: string; disabled: boolean } {
  return { pressed: row.retry !== null, date: row.retry ?? "", disabled: busy };
}
