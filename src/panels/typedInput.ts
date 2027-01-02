// 「自分で入力して実行」（Phase 45。docs/windows-features-plan.md 29 章・F36）の、画面の計算。入力欄の部品は ManualInputBar.tsx。
// tests/typedInput.test.ts で確かめるために、ここに置く
import type { RunEvent } from "../ipc/run";

// 「実行」の動かし方。「実行」の横の ▾ で選ぶ（Windows だけ）
export type RunMode = "input" | "manual";

export const RUN_MODES: readonly { mode: RunMode; label: string }[] = [
  { mode: "input", label: "input.txt で実行" },
  { mode: "manual", label: "自分で入力して実行" },
];

// state.json の layout の runMode を戻す。macOS には ▾ がないので、いつも input.txt（F36 の 9）
export function restoreRunMode(layout: { runMode?: string | null }, mac: boolean): RunMode {
  return !mac && layout.runMode === "manual" ? "manual" : "input";
}

// state.json の layout に書く形。input.txt なら書かない
export function runModeLayout(mode: RunMode): { runMode?: string } {
  return mode === "manual" ? { runMode: mode } : {};
}

// 「実行」のツールチップ
export function runHint(mode: RunMode, hint: string | undefined): string | undefined {
  return mode === "manual" && hint !== undefined ? `自分で入力して実行します。${hint}` : hint;
}

// 動いている「自分で入力して実行」。id は入力を送るときの番号
export type TypedRun = {
  id: number;
  // 入力の所で待っている
  waiting: boolean;
  // 入力を終えた（もう送れない）
  ended: boolean;
};

// 届いた知らせのあとの形。null なら入力欄を出さない
export function typedRunAfter(run: TypedRun | null, event: RunEvent): TypedRun | null {
  switch (event.type) {
    case "manualStarted":
      return { id: event.id, waiting: false, ended: false };
    case "manualWaiting":
      return run && { ...run, waiting: true };
    case "manualInputEnded":
      return run && { ...run, waiting: false, ended: true };
    case "finished":
      return null;
    default:
      return run;
  }
}

// このキーで送るか。日本語の変換を決める Enter は送らない（isComposing と、変換中を表す 229）。
// Shift+Enter は欄の中の改行。押し続けた Enter は、次の入力の所に空の行を送らないように、送らない
export function sendsInput(event: {
  key: string;
  shiftKey: boolean;
  repeat: boolean;
  isComposing: boolean;
  keyCode: number;
}): boolean {
  return event.key === "Enter" && !event.shiftKey && !event.repeat && !event.isComposing && event.keyCode !== 229;
}

// 1 回に送れる大きさ（UTF-8 のバイト数。F36 の 11。Rust 側の manual.rs の INPUT_LIMIT と同じ）
const INPUT_LIMIT = 256 * 1024;

// 大きすぎて送れない理由。送れるなら null
export function tooLarge(text: string): string | null {
  return new TextEncoder().encode(text).length > INPUT_LIMIT
    ? "1 回に送れるのは 256 KiB までです。大きい入力は input.txt を使ってください"
    : null;
}

// 送ったあとの欄の中身。送る間に続きを打っていたら、それを残す
export function afterSent(draft: string, sent: string): string {
  return draft.startsWith(sent) ? draft.slice(sent.length) : draft;
}

// 「実行」の終わり方に出す時間。自分で入力したときは、ふつうの実行時間に見えない形にする（F36 の 6）
export function ranTime(elapsedMs: number, manual: boolean | undefined): string {
  return manual
    ? `入力を待った時間を含めて ${(elapsedMs / 1000).toFixed(1)} 秒`
    : `実行時間 ${elapsedMs} ms（ローカルの計測）`;
}

// 履歴の時間の欄
export function ranTimeCell(elapsedMs: number, manual: boolean | undefined): string {
  return manual ? "—" : `${elapsedMs} ms`;
}

export const NOT_WAITING = "まだ入力の所ではありません";
export const FLUSH_HINT = "出力が出ないときは、endl か flush を付けてください";
