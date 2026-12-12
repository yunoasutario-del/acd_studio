// 中央の「過去問」のタブ（Phase 24。元の版の D-236・D-242。docs/windows-features-plan.md 7 章）の、表のますの出し方。
// tests/pastTab.test.ts で確かめるために、ここに置く。
// タブの開く・閉じる・手前かは、Phase 26 で設定のタブと一緒に editor/centerTabs.ts へ移した
import type { PastCell, PastView } from "../ipc/atcoderProblems";
import type { Marks, Solved } from "../ipc/problemMarks";
// node のテスト（tests/pastTab.test.ts）からも読めるように、拡張子を付ける（tsconfig の allowImportingTsExtensions）
import { difficultyLabel, EXPERIMENTAL_TIP } from "./difficulty.ts";
import { userSourceLabel } from "./pastUser.ts";

// 表の種類（Phase 24 は ABC・ARC・AGC。AWC・JOI などは、元の版と同じく後のフェーズで足す）
export const PAST_CATEGORIES = [
  { value: "abc", label: "ABC" },
  { value: "arc", label: "ARC" },
  { value: "agc", label: "AGC" },
] as const;

// ますの文字：diff（試験的な推定は「?」）。なければ「—」
export function cellText(cell: PastCell): string {
  return cell.difficulty ? difficultyLabel(cell.difficulty) : "—";
}

// ますの背景：AC は緑、提出したが AC していないものは黄（AC 状況を出していなければ、色なし）。
// AC のうち「解説」と記録した問題（解説 AC）だけは紫（Phase 33。D-257）。mark はその問題の自力・解説の記録
export function cellClass(cell: PastCell, mark?: Solved): string {
  if (cell.status === "ac") {
    return mark === "editorial" ? "past-editorial" : "past-ac";
  }
  return cell.status === "tried" ? "past-tried" : "";
}

// problem の記録（なければ undefined）。constructor などのもとからあるものに当たらないように、自分の項目だけを見る
export function markOf(marks: Marks, problem: string): Solved | undefined {
  return Object.hasOwn(marks, problem) ? marks[problem] : undefined;
}

// 記録の名前（AC していないますの説明の行に使う）
const MARK_LABEL: Record<Solved, string> = { self: "自力", editorial: "解説" };

// ますの説明（マウスを乗せたとき）：問題 ID・diff・AC 状況。showStatus は AC 状況を出しているか（ID があるか）。
// AC は「自力 AC」「解説 AC」「AC（自力・解説の記録なし）」。AC していないますに記録があれば「記録：自力」などの行を足す
// （ID がなく AC 状況を出していないときも足す。F19 の 6）
export function cellTitle(cell: PastCell, showStatus: boolean, mark?: Solved): string {
  const lines = [cell.problem];
  lines.push(cell.difficulty ? `diff ${difficultyLabel(cell.difficulty)}` : "diff なし");
  if (cell.difficulty?.experimental) {
    lines.push(EXPERIMENTAL_TIP);
  }
  const ac = showStatus && cell.status === "ac";
  if (ac) {
    lines.push(mark ? `${MARK_LABEL[mark]} AC` : "AC（自力・解説の記録なし）");
  } else if (showStatus) {
    lines.push(cell.status === "tried" ? "提出あり（AC なし）" : "未提出");
  }
  if (!ac && mark) {
    lines.push(`記録：${MARK_LABEL[mark]}`);
  }
  return lines.join("\n");
}

// 今の表の、解説 AC のますの数（AC で「解説」と記録したもの。2 つのコンテストにある問題は、表に出たますの数だけ数える）
export function editorialCount(view: PastView, marks: Marks): number {
  return view.rows
    .flatMap((row) => row.cells)
    .filter((cell) => cell !== null && cell.status === "ac" && markOf(marks, cell.problem) === "editorial").length;
}

// 表の上の数：ID があれば「AC 3 / 120 問」（解説 AC があれば「AC 3 / 120 問（解説 1）」）、なければ「120 問」
export function countText(view: PastView, marks: Marks = {}): string {
  if (view.userSource === "none") {
    return `${view.problemCount} 問`;
  }
  const editorial = editorialCount(view, marks);
  const suffix = editorial > 0 ? `（解説 ${editorial}）` : "";
  return `AC ${view.acCount} / ${view.problemCount} 問${suffix}`;
}

// 問題文の欄の「自力」「解説」を押したときの次の記録。押されているものをもう一度押すと記録なし（null）
export function nextMark(current: Solved | undefined, pressed: Solved): Solved | null {
  return current === pressed ? null : pressed;
}

// 表の上の、AC 状況に使った ID の出どころ（ID は出さない）と、読み切れなかったときの知らせ
export function sourceText(view: PastView): string {
  const truncated = view.truncated ? "（提出が多いので、続きは次の「更新」で読みます）" : "";
  return `${userSourceLabel(view.userSource)}${truncated}`;
}
