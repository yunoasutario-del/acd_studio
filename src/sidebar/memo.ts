// 問題ごとのメモ（Phase 39。元の版の D-263。docs/windows-features-plan.md 22 章。F26）の、画面の決まり。
// tests/memo.test.ts で確かめるために、ここに置く（MemoPanel.tsx・App.tsx・一覧・過去問の表のますの説明が使う）
import type { RetryInfo, RetryView } from "../ipc/atcoderProblems";
import type { Mark, Marks } from "../ipc/problemMarks";

// メモの長さの上限（Unicode の文字〔コードポイント〕の数。src-tauri/src/problem_marks.rs の MEMO_MAX_CHARS と同じ。F26 の 3）
export const MEMO_MAX_CHARS = 10_000;

// メモの長さ：Unicode の文字（コードポイント）の数。絵文字 1 つも 1 文字、改行も 1 文字（Rust の chars().count() と同じ。
// UTF-16 の数〔text.length・textarea の maxLength〕とは違う）
export function memoLength(text: string): number {
  return [...text].length;
}

// 保存する分：頭から MEMO_MAX_CHARS 文字（絵文字を半分にしない）と、超えた文字の数
export function cutMemo(text: string): { saved: string; over: number } {
  const chars = [...text];
  if (chars.length <= MEMO_MAX_CHARS) {
    return { saved: text, over: 0 };
  }
  return { saved: chars.slice(0, MEMO_MAX_CHARS).join(""), over: chars.length - MEMO_MAX_CHARS };
}

const count = (value: number) => value.toLocaleString("en-US");

// 欄の下にいつも出す数（例：「1,234 / 10,000」）
export function memoCountText(text: string): string {
  return `${count(memoLength(text))} / ${count(MEMO_MAX_CHARS)}`;
}

// 超えている間に出す知らせ（超えていなければ null。F26 の 3）
export function memoOverText(text: string): string | null {
  const { over } = cutMemo(text);
  return over > 0 ? `${count(MEMO_MAX_CHARS)} 文字を超えています。超えた ${count(over)} 文字は保存していません` : null;
}

// 1 行目：空白だけの行を飛ばした最初の行の、頭と終わりの空白を除いたもの（なければ空。F26 の 8）
export function memoFirstLine(memo: string | undefined): string {
  for (const line of (memo ?? "").split(/\r\n|\r|\n/)) {
    const trimmed = line.trim();
    if (trimmed !== "") {
      return trimmed;
    }
  }
  return "";
}

// 過去問の表のますの説明に出す 1 行目（max 文字を超えたら切って「…」。F26 の 8）
export function memoTip(memo: string | undefined, max = 100): string {
  const chars = [...memoFirstLine(memo)];
  return chars.length > max ? `${chars.slice(0, max).join("")}…` : chars.join("");
}

// problem の入れ物（なければ undefined）。constructor などのもとからあるものに当たらないように、自分の項目だけを見る
function entryOf(marks: Marks, problem: string): Mark | undefined {
  return Object.hasOwn(marks, problem) ? marks[problem] : undefined;
}

// problem のメモ（なければ undefined。記録を読めていなければ undefined）
export function memoOf(marks: Marks | null, problem: string): string | undefined {
  return marks === null ? undefined : entryOf(marks, problem)?.memo;
}

// メモのある問題の ID（ID の順）。一覧の情報（場所・diff）を読み直すかを決めるのに使う
export function memoProblemIds(marks: Marks): string[] {
  return Object.keys(marks)
    .filter((problem) => memoOf(marks, problem) !== undefined)
    .sort();
}

// サイドバーの「メモ」の一覧の 1 行。info は Rust 側から届いた場所・diff（まだ届いていなければ null）
export type MemoRow = { problem: string; memo: string; memoOn: string | null; info: RetryInfo | null };

const compareText = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

// 一覧の行：メモのある問題を、最後に書いた日の新しい順に並べる。同じ日は問題 ID の順、日のないものは後ろ（F26 の 9）
export function memoRows(marks: Marks, view: RetryView | null): MemoRow[] {
  const infos = new Map(view?.problems.map((info) => [info.problem, info]) ?? []);
  return memoProblemIds(marks)
    .map((problem) => ({
      problem,
      memo: marks[problem].memo ?? "",
      memoOn: marks[problem].memoOn ?? null,
      info: infos.get(problem) ?? null,
    }))
    .sort((a, b) => {
      if (a.memoOn !== b.memoOn) {
        if (a.memoOn === null) {
          return 1;
        }
        if (b.memoOn === null) {
          return -1;
        }
        return -compareText(a.memoOn, b.memoOn);
      }
      return compareText(a.problem, b.problem);
    });
}

// 保存が要るか：保存する分（頭から 10,000 文字）が保存してあるメモと違うときだけ。空白だけはメモなしと同じ（Rust 側が消す。F26 の 4・5）
export function needsSave(text: string, saved: string | undefined): boolean {
  const { saved: cut } = cutMemo(text);
  if (cut === (saved ?? "")) {
    return false;
  }
  if (cut.trim() === "" && saved === undefined) {
    return false;
  }
  return true;
}

// 欄の中身。problem は書いている問題、loaded は記録を読めてから中身を決めたか
export type MemoDraft = { problem: string | null; text: string; loaded: boolean };

// 問題文の欄の問題・記録が変わったときの欄の中身。同じ問題で、記録を読めてから決めた中身は、
// 保存の結果が届いても書き換えない（足す条件 c）。問題を切り替えたら、その問題のメモにする（AC39-02）
export function nextDraft(draft: MemoDraft, problem: string | null, marks: Marks | null): MemoDraft {
  if (draft.problem === problem && draft.loaded) {
    return draft;
  }
  if (draft.problem === problem && marks === null) {
    return draft;
  }
  return { problem, text: problem === null ? "" : (memoOf(marks, problem) ?? ""), loaded: marks !== null };
}

// problem-marks.json への保存の列（F26 の 5・足す条件 c）。前の保存が終わってから次を動かし、送った順に結果を apply に渡す。
// 失敗した保存は apply に渡さず、呼んだ所に失敗を返す（そのあとの保存は続ける）
export function createSaveQueue<T>(apply: (result: T) => void): (task: () => Promise<T>) => Promise<T> {
  let tail: Promise<unknown> = Promise.resolve();
  return (task) => {
    const run = tail.then(task).then((result) => {
      apply(result);
      return result;
    });
    tail = run.catch(() => undefined);
    return run;
  };
}
