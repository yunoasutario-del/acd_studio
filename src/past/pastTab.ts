// 中央の「過去問」のタブ（Phase 24。元の版の D-236・D-242。docs/windows-features-plan.md 7 章）の、表のますの出し方。
// tests/pastTab.test.ts で確かめるために、ここに置く。
// タブの開く・閉じる・手前かは、Phase 26 で設定のタブと一緒に editor/centerTabs.ts へ移した
import type { PastCell, PastView } from "../ipc/atcoderProblems";
import type { Mark, Marks, Solved } from "../ipc/problemMarks";
// node のテスト（tests/pastTab.test.ts）からも読めるように、拡張子を付ける（tsconfig の allowImportingTsExtensions）
import { difficultyLabel, EXPERIMENTAL_TIP } from "./difficulty.ts";
import { userSourceLabel } from "./pastUser.ts";
import { memoTip } from "../sidebar/memo.ts";

// 表の種類（Phase 24 は ABC・ARC・AGC。Phase 36 で JOI、小さな作業 2 の件 6 で AWC〔元の版の D-255〕を足した。F28）
export const PAST_CATEGORIES = [
  { value: "abc", label: "ABC" },
  { value: "arc", label: "ARC" },
  { value: "agc", label: "AGC" },
  { value: "awc", label: "AWC" },
  { value: "joi", label: "JOI" },
] as const;

// ますの文字：diff（試験的な推定は「?」）。なければ「—」。JOI の表は diff の代わりに問題の記号（Phase 36。D-260）
export function cellText(cell: PastCell, category?: string): string {
  if (category === "joi") {
    return cell.index;
  }
  return cell.difficulty ? difficultyLabel(cell.difficulty) : "—";
}

// ますの背景：AC は緑、提出したが AC していないものは黄（AC 状況を出していなければ、色なし）。
// AC のうち「解説」と記録した問題（解説 AC）だけは紫（Phase 33。D-257）。mark はその問題の自力・解説の記録。
// 解き直しの印（retry。付けた日）があれば、右上の印のクラス past-retry を足す（Phase 34。D-258）
export function cellClass(cell: PastCell, mark?: Solved, retry?: string): string {
  const color = cell.status === "ac" ? (mark === "editorial" ? "past-editorial" : "past-ac") : cell.status === "tried" ? "past-tried" : "";
  return retry ? [color, "past-retry"].filter(Boolean).join(" ") : color;
}

// problem の入れ物（なければ undefined）。constructor などのもとからあるものに当たらないように、自分の項目だけを見る
function entryOf(marks: Marks, problem: string): Mark | undefined {
  return Object.hasOwn(marks, problem) ? marks[problem] : undefined;
}

// problem の自力・解説の記録（なければ undefined）
export function markOf(marks: Marks, problem: string): Solved | undefined {
  return entryOf(marks, problem)?.solved;
}

// problem の解き直しの印を付けた日（なければ undefined。Phase 34）
export function retryOf(marks: Marks, problem: string): string | undefined {
  return entryOf(marks, problem)?.retry;
}

// 記録の名前（AC していないますの説明の行に使う）
const MARK_LABEL: Record<Solved, string> = { self: "自力", editorial: "解説" };

// ますの説明（マウスを乗せたとき）：問題 ID・diff・AC 状況。showStatus は AC 状況を出しているか（ID があるか）。
// AC は「自力 AC」「解説 AC」「AC（自力・解説の記録なし）」。AC していないますに記録があれば「記録：自力」などの行を足す
// （ID がなく AC 状況を出していないときも足す。F19 の 6）。解き直しの印があれば、最後に「解き直す（付けた日 から）」（Phase 34）。
// JOI の表は、diff の行の代わりに「記号 anagram」の形で記号の全部を出す（Phase 36。AC36-03）。
// メモがあれば、最後に「メモ：<1 行目>」（100 文字を超えたら切って「…」。Phase 39。F26 の 8）
export function cellTitle(
  cell: PastCell,
  showStatus: boolean,
  mark?: Solved,
  retry?: string,
  category?: string,
  memo?: string,
): string {
  const lines = [cell.problem];
  if (category === "joi") {
    lines.push(`記号 ${cell.index}`);
  } else {
    lines.push(cell.difficulty ? `diff ${difficultyLabel(cell.difficulty)}` : "diff なし");
    if (cell.difficulty?.experimental) {
      lines.push(EXPERIMENTAL_TIP);
    }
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
  if (retry) {
    lines.push(`解き直す（${retry} から）`);
  }
  const tip = memoTip(memo);
  if (tip !== "") {
    lines.push(`メモ：${tip}`);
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
