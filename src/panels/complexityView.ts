// 計算量の見当（Phase 43。docs/windows-features-plan.md 27 章・F33）の、表・まとめの文・グラフの形。
// 計算（指数・見積もり・使う段）は Rust 側（src-tauri/src/complexity.rs）で行い、ここでは見せ方だけを決める。
// tests/complexityView.test.ts で確かめるために、@tauri-apps/api を読まない
import type { ComplexityStep, ComplexitySummary } from "../ipc/run";

// 今どの段の何回目か。run が 0 なら入力を作っている
export type ComplexityProgress = { denominator: number; run: number; runs: number };

export type ComplexityState = {
  steps: ComplexityStep[];
  progress: ComplexityProgress | null;
  // 測り終わったら（止めたときも）入る
  summary: ComplexitySummary | null;
};

export const COMPLEXITY_NOTES = [
  "手元の時間なので、目安です。AtCoder での時間とは違います。",
  "O(N) と O(N log N) はほとんど見分けられません。縦と横の両方を大きくするので、O(HW) は「N² くらい」と出ます。",
];

export function ratioText(denominator: number): string {
  return denominator === 1 ? "1" : `1/${denominator}`;
}

export function progressText({ denominator, run, runs }: ComplexityProgress): string {
  const ratio = ratioText(denominator);
  return run === 0 ? `割合 ${ratio} の入力を作っています…` : `割合 ${ratio} の ${run} / ${runs} 回目を実行中…`;
}

const HOUR = 3_600_000;

export function formatMs(ms: number): string {
  if (ms < 10_000) {
    return `${ms} ms`;
  }
  if (ms < HOUR) {
    return `${Math.round(ms / 1000)} 秒`;
  }
  return ms < 365 * 24 * HOUR ? `${(ms / HOUR).toFixed(1)} 時間` : "1 年以上";
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  return bytes < 1024 * 1024 ? `${(bytes / 1024).toFixed(1)} KiB` : `${(bytes / 1024 / 1024).toFixed(1)} MiB`;
}

const source = (fromProblem: boolean) => (fromProblem ? "問題の値" : "compare.json の値");

export function growthLine(summary: ComplexitySummary): string | null {
  return summary.exponent === null ? null : `伸び方：指数 ${summary.exponent.toFixed(2)}（${summary.word ?? ""}）`;
}

// over は、制限を超えたときの文
export type LimitLine = { text: string; over: string | null };

export function fullLine(summary: ComplexitySummary): LimitLine {
  const { fullMs, estimated, limits } = summary;
  const time =
    fullMs === null ? "分かりません" : estimated ? `約 ${formatMs(fullMs)}（伸び方からの見積もり）` : formatMs(fullMs);
  const over = fullMs !== null && fullMs > limits.timeMs;
  return {
    text: `割合 1 の大きさ（生成器の頭の定数で決まる）での時間：${time} ／ 時間の制限 ${limits.timeMs} ms（${source(limits.timeFromProblem)}）`,
    over: over ? (estimated ? "制限を超える見込みです" : "制限を超えています") : null,
  };
}

export function memoryLine(summary: ComplexitySummary): LimitLine {
  const { memoryKib, memoryDenominator, limits } = summary;
  const memory =
    memoryKib === null || memoryDenominator === null
      ? "分かりません"
      : `${formatBytes(memoryKib * 1024)}（割合 ${ratioText(memoryDenominator)} のとき）`;
  return {
    text: `メモリ：${memory} ／ メモリの制限 ${limits.memoryMib} MiB（${source(limits.memoryFromProblem)}）`,
    over: memoryKib !== null && memoryKib > limits.memoryMib * 1024 ? "制限を超えています" : null,
  };
}

// 履歴と実行ログの 1 行
export function describeMeasured(summary: ComplexitySummary): string {
  if (summary.interrupted) {
    return "計算量を測るのを止めました";
  }
  const growth =
    summary.exponent === null
      ? (summary.note ?? "伸び方は分かりません")
      : `指数 ${summary.exponent.toFixed(2)}（${summary.word ?? ""}）`;
  const full =
    summary.fullMs === null
      ? ""
      : `。割合 1 の大きさで ${summary.estimated ? "約 " : ""}${formatMs(summary.fullMs)}${summary.estimated ? "（見積もり）" : ""}`;
  return `計算量：${growth}${full}`;
}

export type ComplexityRow = {
  ratio: string;
  bytes: string;
  min: string;
  max: string;
  memory: string;
  note: string;
};

export function rowsOf(steps: ComplexityStep[], summary: ComplexitySummary | null): ComplexityRow[] {
  const orDash = <T>(value: T | null, format: (value: T) => string) => (value === null ? "—" : format(value));
  return steps.map((step) => ({
    ratio: ratioText(step.denominator),
    bytes: orDash(step.inputBytes, formatBytes),
    min: orDash(step.minMs, formatMs),
    max: orDash(step.maxMs, formatMs),
    memory: orDash(step.memoryKib, (kib) => formatBytes(kib * 1024)),
    note: step.sameInput
      ? "前の段と同じ入力なので、動かしていません"
      : (step.end ?? (summary?.used.includes(step.denominator) ? "伸び方に使った" : "")),
  }));
}

// ---- グラフ（両対数。横は割合、縦は時間） ----

export const CHART = { width: 520, height: 260, left: 64, right: 16, top: 16, bottom: 40 };

const DENOMINATORS = [128, 64, 32, 16, 8, 4, 2, 1];

export type ChartPoint = { x: number; y: number; denominator: number; ms: number; used: boolean };

export type Chart = {
  points: ChartPoint[];
  // 測った点をつなぐ線（点が 1 つなら空）
  line: string;
  // 割合 1 の見積もり（測った最後の点から点線でつなぐ）
  estimate: { x: number; y: number; ms: number; line: string } | null;
  limitY: number;
  xTicks: { x: number; label: string }[];
  yTicks: { y: number; label: string }[];
};

// 測れた点がなければ null
export function chartOf(steps: ComplexityStep[], summary: ComplexitySummary): Chart | null {
  const timed = steps.flatMap(({ denominator, minMs }) => (minMs === null ? [] : [{ denominator, ms: minMs }]));
  if (timed.length === 0) {
    return null;
  }
  const estimateMs = summary.estimated ? summary.fullMs : null;
  // 0 ms は対数にできないので、1 ms の所に置く
  const log = (ms: number) => Math.log10(Math.max(ms, 1));
  const values = [...timed.map((point) => point.ms), summary.limits.timeMs, ...(estimateMs === null ? [] : [estimateMs])];
  const low = Math.floor(Math.min(...values.map(log)));
  const high = Math.max(Math.ceil(Math.max(...values.map(log))), low + 1);
  const { width, height, left, right, top, bottom } = CHART;
  const xOf = (denominator: number) =>
    left + 12 + ((width - left - right - 24) * (7 - Math.log2(denominator))) / 7;
  const yOf = (ms: number) => top + ((height - top - bottom) * (high - log(ms))) / (high - low);

  const points = timed.map(({ denominator, ms }) => ({
    x: xOf(denominator),
    y: yOf(ms),
    denominator,
    ms,
    used: summary.used.includes(denominator),
  }));
  const path = (from: { x: number; y: number }[]) =>
    from.map(({ x, y }, index) => `${index === 0 ? "M" : "L"}${x.toFixed(1)} ${y.toFixed(1)}`).join(" ");
  const last = points[points.length - 1];
  const full = estimateMs === null ? null : { x: xOf(1), y: yOf(estimateMs), ms: estimateMs };
  // 目盛りは 10 倍ごと。多すぎるときは間引く
  const every = Math.ceil((high - low) / 6);
  const yTicks: Chart["yTicks"] = [];
  for (let power = low; power <= high; power += every) {
    const label = formatMs(10 ** power);
    // 同じ文字（「1 年以上」）の目盛りは、いちばん下の 1 つだけにする
    if (!yTicks.some((tick) => tick.label === label)) {
      yTicks.push({ y: yOf(10 ** power), label });
    }
  }
  return {
    points,
    line: points.length > 1 ? path(points) : "",
    estimate: full && { ...full, line: path([last, full]) },
    limitY: yOf(summary.limits.timeMs),
    xTicks: DENOMINATORS.map((denominator) => ({ x: xOf(denominator), label: ratioText(denominator) })),
    yTicks,
  };
}
