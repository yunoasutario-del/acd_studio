// 「コンテストを作る」の予約（src/sidebar/reserveView.ts）のテスト（Windows 版の Phase 41。AC41-01・02・04 の表示と決め方）。
// 動かし方は logLinks.test.ts と同じ（node --test）。コンテストの ID は偽のもの
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  badgeView,
  decideCreate,
  lateText,
  reservableText,
  reserveStep,
  scaffoldStep,
  startReservation,
  tooFarText,
  WINDOW_SECONDS,
} from "../src/sidebar/reserveView.ts";

// 2026-10-26 21:00 日本時間（12:00 UTC）から 100 分
const START = Date.UTC(2026, 9, 26, 12, 0, 0) / 1000;
const period = { contest: "abc999", name: "AtCoder Beginner Contest 999", start: START, end: START + 6000 };

test("作るか予約か：開始まで 24 時間以内なら予約、ちょうど 24 時間も予約、それより先は先すぎる", () => {
  assert.deepEqual(decideCreate(period, START - 1), { kind: "reserve", start: START });
  assert.deepEqual(decideCreate(period, START - WINDOW_SECONDS), { kind: "reserve", start: START });
  assert.deepEqual(decideCreate(period, START - WINDOW_SECONDS - 1), { kind: "tooFar", start: START });
});

test("作るか予約か：始まっている・終わった・開催期間が読めないときは、今までどおり作る", () => {
  assert.deepEqual(decideCreate(period, START), { kind: "create" });
  assert.deepEqual(decideCreate(period, START + 100), { kind: "create" });
  assert.deepEqual(decideCreate(period, START + 99999), { kind: "create" });
  assert.deepEqual(decideCreate(null, START - 10), { kind: "create" });
});

test("段の文：開始前と、24 時間より先（開始の日時は日本時間）", () => {
  assert.equal(reservableText("abc999", START), "abc999 は開始前です（開始は 2026-10-26 21:00、日本時間）");
  assert.equal(
    tooFarText("abc999", START),
    "abc999 の開始は 2026-10-26 21:00（日本時間）です。予約できるのは開始の 24 時間前からです",
  );
});

test("ツールバー：待っている間は、コンテストと開始までの残り時間と「取り消す」", () => {
  const reserved = startReservation({ generation: 1, contest: "abc999", start: START });
  assert.deepEqual(badgeView(reserved, START - 754), { text: "予約 abc999：開始まで 12:34", button: "cancel" });
  assert.deepEqual(badgeView(reserved, START - 3 * 3600), { text: "予約 abc999：開始まで 3:00:00", button: "cancel" });
  // 開始を過ぎて、作り始める前
  assert.deepEqual(badgeView(reserved, START), { text: "予約 abc999：まもなく作り始めます", button: "cancel" });
});

test("ツールバー：開始のあとの経過（番待ち・一覧・読み直し・作っている途中）", () => {
  let reserved = startReservation({ generation: 1, contest: "abc999", start: START });
  reserved = reserveStep(reserved, { type: "due", late: 0 });
  reserved = reserveStep(reserved, { type: "busy" });
  assert.deepEqual(badgeView(reserved, START + 2), {
    text: "abc999：ほかのコンテストを作り終えるのを待っています",
    button: "cancel",
  });
  reserved = reserveStep(reserved, { type: "listing", attempt: 1 });
  assert.deepEqual(badgeView(reserved, START + 2), { text: "abc999 の問題の一覧を読んでいます", button: "cancel" });
  reserved = reserveStep(reserved, { type: "retrying", attempt: 2, of: 4, wait: 10, error: "偽の理由" });
  assert.deepEqual(badgeView(reserved, START + 8), {
    text: "abc999：一覧をまだ読めません。10 秒あとに読み直します（2 / 4）",
    button: "cancel",
  });
  reserved = reserveStep(reserved, { type: "listing", attempt: 3 });
  assert.deepEqual(badgeView(reserved, START + 18), {
    text: "abc999 の問題の一覧を読んでいます（3 回目）",
    button: "cancel",
  });
  // 一覧を読めたら、作っている途中（「止める」）
  reserved = scaffoldStep(reserved, { type: "listed", total: 7 });
  assert.deepEqual(badgeView(reserved, START + 19), { text: "abc999 を作っています 0 / 7", button: "stop" });
  reserved = scaffoldStep(reserved, { type: "started", index: 1, total: 7, task: "abc999_b" });
  assert.deepEqual(badgeView(reserved, START + 20), { text: "abc999 を作っています 2 / 7", button: "stop" });
});

test("遅れて作ったとき：1 分以上なら何分過ぎてからかを出す", () => {
  assert.equal(lateText(0), null);
  assert.equal(lateText(59), null);
  assert.equal(lateText(60), "開始を 1 分過ぎてから作りました");
  assert.equal(lateText(12 * 60 + 30), "開始を 12 分過ぎてから作りました");
});
