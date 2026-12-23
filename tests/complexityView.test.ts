// 計算量の表・まとめ・グラフの形（src/panels/complexityView.ts）と、ボタンの状態・ツールバーの段（Phase 43。AC43-01・06〜08・13・14）のテスト。
// 動かし方は logLinks.test.ts と同じ（node --test。依存は足さない）
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  CHART,
  COMPLEXITY_NOTES,
  chartOf,
  describeMeasured,
  formatBytes,
  formatMs,
  fullLine,
  growthLine,
  memoryLine,
  progressText,
  rowsOf,
} from "../src/panels/complexityView.ts";
import { runButtons, tipSide } from "../src/panels/runState.ts";

type Step = Parameters<typeof rowsOf>[0][number];
type Summary = Parameters<typeof describeMeasured>[0];

const step = (denominator: number, minMs: number | null, more: Partial<Step> = {}): Step => ({
  denominator,
  inputBytes: 1000 / denominator,
  runs: minMs === null ? 0 : 3,
  minMs,
  maxMs: minMs === null ? null : minMs + 5,
  memoryKib: minMs === null ? null : 2048,
  sameInput: false,
  end: null,
  ...more,
});

const summary = (more: Partial<Summary> = {}): Summary => ({
  exponent: 2.008,
  word: "N² くらい",
  used: [4, 2, 1],
  startupMs: 10,
  note: null,
  fullMs: 1600,
  estimated: false,
  memoryKib: 2048,
  memoryDenominator: 1,
  limits: { timeMs: 2000, timeFromProblem: true, memoryMib: 1024, memoryFromProblem: true },
  interrupted: false,
  ...more,
});

test("時間とバイト数を読みやすく書く", () => {
  assert.equal(formatMs(0), "0 ms");
  assert.equal(formatMs(9999), "9999 ms");
  assert.equal(formatMs(60_400), "60 秒");
  assert.equal(formatMs(7_200_000), "2.0 時間");
  assert.equal(formatMs(Number.MAX_VALUE), "1 年以上");
  assert.equal(formatBytes(512), "512 B");
  assert.equal(formatBytes(2048), "2.0 KiB");
  assert.equal(formatBytes(3 * 1024 * 1024), "3.0 MiB");
});

test("伸び方・時間・メモリの行。測った値と見積もり、制限と、どこの値かを書く", () => {
  assert.equal(growthLine(summary()), "伸び方：指数 2.01（N² くらい）");
  assert.equal(growthLine(summary({ exponent: null, word: null })), null);
  assert.deepEqual(fullLine(summary()), {
    text: "割合 1 の大きさ（生成器の頭の定数で決まる）での時間：1600 ms ／ 時間の制限 2000 ms（問題の値）",
    over: null,
  });
  assert.deepEqual(fullLine(summary({ fullMs: 8100, estimated: true })), {
    text: "割合 1 の大きさ（生成器の頭の定数で決まる）での時間：約 8100 ms（伸び方からの見積もり） ／ 時間の制限 2000 ms（問題の値）",
    over: "制限を超える見込みです",
  });
  assert.equal(fullLine(summary({ fullMs: 2001 })).over, "制限を超えています");
  assert.match(fullLine(summary({ fullMs: null })).text, /分かりません ／ 時間の制限/);
  const limits = { timeMs: 2500, timeFromProblem: false, memoryMib: 1, memoryFromProblem: false };
  assert.match(fullLine(summary({ limits })).text, /時間の制限 2500 ms（compare\.json の値）/);
  assert.deepEqual(memoryLine(summary({ limits, memoryDenominator: 4 })), {
    text: "メモリ：2.0 MiB（割合 1/4 のとき） ／ メモリの制限 1 MiB（compare.json の値）",
    over: "制限を超えています",
  });
  assert.equal(memoryLine(summary()).over, null);
});

test("履歴と全体の結果の 1 行", () => {
  assert.equal(describeMeasured(summary()), "計算量：指数 2.01（N² くらい）。割合 1 の大きさで 1600 ms");
  assert.equal(
    describeMeasured(summary({ fullMs: 8100, estimated: true, note: "割合 1/2 で、10 秒を超えたので打ち切りました" })),
    "計算量：指数 2.01（N² くらい）。割合 1 の大きさで 約 8100 ms（見積もり）",
  );
  assert.equal(
    describeMeasured(summary({ exponent: null, word: null, fullMs: 12, note: "速すぎて伸び方は分かりません" })),
    "計算量：速すぎて伸び方は分かりません。割合 1 の大きさで 12 ms",
  );
  assert.equal(
    describeMeasured(summary({ exponent: null, word: null, fullMs: null, note: null, interrupted: true })),
    "計算量を測るのを止めました",
  );
});

test("表の行：使った段・使わない段・同じ入力・終わった理由", () => {
  const rows = rowsOf(
    [step(128, 10), step(64, null, { sameInput: true }), step(4, 110), step(2, null, { end: "10 秒を超えたので打ち切りました" })],
    summary({ used: [4] }),
  );
  assert.deepEqual(
    rows.map((row) => [row.ratio, row.min, row.max, row.memory, row.note]),
    [
      ["1/128", "10 ms", "15 ms", "2.0 MiB", ""],
      ["1/64", "—", "—", "—", "前の段と同じ入力なので、動かしていません"],
      ["1/4", "110 ms", "115 ms", "2.0 MiB", "伸び方に使った"],
      ["1/2", "—", "—", "—", "10 秒を超えたので打ち切りました"],
    ],
  );
  // 測っている間は、使う段がまだ決まっていない
  assert.equal(rowsOf([step(4, 110)], null)[0].note, "");
});

test("グラフ：両対数。割合が 2 倍ずつ同じ幅で並び、N² の傾きがまっすぐになる", () => {
  const steps = [step(8, 10), step(4, 40), step(2, 160), step(1, 640)];
  const chart = chartOf(steps, summary());
  assert.ok(chart);
  assert.equal(chart.points.length, 4);
  const [a, b, c, d] = chart.points;
  for (const [p, q] of [[a, b], [b, c], [c, d]]) {
    assert.ok(Math.abs(q.x - p.x - (b.x - a.x)) < 1e-6);
    assert.ok(Math.abs(q.y - p.y - (b.y - a.y)) < 1e-6 && q.y < p.y);
  }
  assert.deepEqual(chart.points.map((point) => point.used), [false, true, true, true]);
  assert.equal(chart.estimate, null);
  // どれも枠の中
  for (const y of [...chart.points.map((point) => point.y), chart.limitY, ...chart.yTicks.map((tick) => tick.y)]) {
    assert.ok(y >= CHART.top - 1e-6 && y <= CHART.height - CHART.bottom + 1e-6, String(y));
  }
  assert.equal(chart.xTicks.length, 8);
});

test("グラフ：点が 0〜2 個・0 ms でも崩れない。見積もりは割合 1 の所に点線で足す", () => {
  assert.equal(chartOf([], summary()), null);
  assert.equal(chartOf([step(128, null, { end: "止めました" })], summary()), null);
  const one = chartOf([step(128, 0)], summary({ fullMs: null, used: [] }));
  assert.ok(one && one.points.length === 1 && one.line === "");
  assert.ok(Number.isFinite(one.points[0].y));
  const two = chartOf([step(128, 10), step(64, 100)], summary({ fullMs: 600_000, estimated: true, used: [64] }));
  assert.ok(two?.estimate);
  assert.ok(two.estimate.x > two.points[1].x && two.estimate.y < two.points[1].y);
  assert.ok(two.estimate.y >= CHART.top);
  assert.doesNotMatch(two.line, /NaN|Infinity/);
  // 途方もなく大きい見積もりでも、目盛りは多くならない
  const huge = chartOf([step(128, 10), step(64, 100)], summary({ fullMs: 1e19, estimated: true }));
  assert.ok(huge && huge.yTicks.length <= 8);
  // 同じ文字の目盛り（「1 年以上」）は 1 つだけ（文字を key に使うため）
  const labels = huge.yTicks.map((tick) => tick.label);
  assert.deepEqual(labels, [...new Set(labels)]);
  assert.ok(labels.includes("1 年以上"));
});

test("目安であることと、見分けられないものが画面に出る", () => {
  const text = COMPLEXITY_NOTES.join("");
  assert.match(text, /手元の時間なので、目安です/);
  assert.match(text, /O\(N\) と O\(N log N\) はほとんど見分けられません/);
  assert.match(text, /O\(HW\) は「N² くらい」/);
  assert.equal(progressText({ denominator: 64, run: 0, runs: 3 }), "割合 1/64 の入力を作っています…");
  assert.equal(progressText({ denominator: 1, run: 2, runs: 3 }), "割合 1 の 2 / 3 回目を実行中…");
});

test("「計算量」のボタン：測っている間は「停止」になり、ほかは押せない。信頼していないフォルダでは押せない", () => {
  assert.deepEqual(runButtons("idle", true, true).complexity, { label: "計算量", disabledReason: null });
  const measuring = runButtons("measuring", true, true);
  assert.deepEqual(measuring.complexity, { label: "停止", disabledReason: null });
  assert.equal(measuring.random.disabledReason, "別の処理を実行中です");
  assert.equal(runButtons("testing", true, true).complexity.disabledReason, "別の処理を実行中です");
  assert.match(runButtons("idle", true, false).complexity.disabledReason ?? "", /信頼していない/);
  assert.match(runButtons("idle", false, true).complexity.disabledReason ?? "", /対象のファイルがありません/);
});

test("ツールチップは、窓の右半分のボタンでは左へ伸ばす（窓の外に出ないように）", () => {
  assert.equal(tipSide(340, 800), "left");
  assert.equal(tipSide(400, 800), "right");
  assert.equal(tipSide(700, 800), "right");
});

test("ツールバーは、入りきらないときに段を増やす。ボタンの字は折り返さない", () => {
  const css = readFileSync(new URL("../src/App.css", import.meta.url), "utf8");
  const rule = (selector: string) => {
    const start = css.indexOf(`\n${selector} {\n`);
    assert.ok(start >= 0, selector);
    return css.slice(start, css.indexOf("\n}", start));
  };
  assert.match(rule(".app"), /grid-template-rows: auto minmax\(0, 1fr\);/);
  assert.match(rule(".toolbar"), /flex-wrap: wrap;[^]*min-height: var\(--toolbar-height\);/);
  for (const selector of [".run-buttons", ".debug-buttons", ".problem-selector"]) {
    assert.match(rule(selector), /flex-wrap: wrap;/, selector);
  }
  assert.match(rule(".run-button"), /white-space: nowrap;/);
  // 予約も残り時間もないときは、空のまま次の段に落ちて、すき間を作らない
  assert.match(rule(".toolbar-end:empty"), /display: none;/);
});
