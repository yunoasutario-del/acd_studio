// 「過去問」の「解き直し」の一覧（Phase 34。元の版の D-258。docs/windows-features-plan.md 17 章）の出し方。
// 問題 ID・コンテスト ID はどれも偽のもの（17 章の足す条件 h）
import { test } from "node:test";
import assert from "node:assert/strict";
import { localDate, placeText, retryProblemIds, retryRows, rowProblem, solvedText, statusText } from "../src/past/retryRows.ts";
import type { Marks } from "../src/ipc/problemMarks.ts";
import type { RetryView } from "../src/ipc/atcoderProblems.ts";

// F20 の 2：付けた日は手元の時刻の年月日（"YYYY-MM-DD"。月と日は 2 桁）
test("付けた日は手元の日付", () => {
  assert.equal(localDate(new Date(2026, 0, 5, 23, 59, 59)), "2026-01-05");
  assert.equal(localDate(new Date(2026, 11, 31, 0, 0, 0)), "2026-12-31");
  assert.equal(localDate(new Date(999, 8, 9, 12, 0, 0)), "0999-09-09");
});

const marks: Marks = {
  abc990_b: { solved: "editorial", retry: "2026-11-12" },
  arc980_a: { retry: "2026-11-13" },
  fakeyo_1_a: { retry: "2026-11-12" },
  abc989_z: { solved: "self" },
  abc988_q: { retry: "2026-11-10" },
};

const view: RetryView = {
  problems: [
    { problem: "abc988_q", places: [], difficulty: null, status: null },
    {
      problem: "abc990_b",
      places: [{ contest: "abc990", index: "B" }],
      difficulty: { value: 1234, experimental: true },
      status: "tried",
    },
    {
      problem: "arc980_a",
      places: [
        { contest: "abc990", index: "C" },
        { contest: "arc980", index: "C" },
      ],
      difficulty: null,
      status: "ac",
    },
    { problem: "fakeyo_1_a", places: [{ contest: "fakeyo_1", index: "A" }], difficulty: null, status: null },
  ],
  hasPlaces: true,
  hasStatus: true,
};

// AC34-03：印のある問題だけを、付けた日の新しい順（同じ日は問題 ID の順）に並べる。記録（自力／解説）も出す
test("一覧は付けた日の新しい順", () => {
  assert.deepEqual(retryProblemIds(marks), ["abc988_q", "abc990_b", "arc980_a", "fakeyo_1_a"]);
  const rows = retryRows(marks, view);
  assert.deepEqual(
    rows.map((row) => [row.problem, row.retry, row.solved ?? null]),
    [
      ["arc980_a", "2026-11-13", null],
      ["abc990_b", "2026-11-12", "editorial"],
      ["fakeyo_1_a", "2026-11-12", null],
      ["abc988_q", "2026-11-10", null],
    ],
  );
  assert.equal(rows[1].info?.difficulty?.value, 1234);
  // 一覧の情報がまだ届いていなくても、行は出す（情報なし）
  assert.deepEqual(
    retryRows(marks, null).map((row) => [row.problem, row.info]),
    [
      ["arc980_a", null],
      ["abc990_b", null],
      ["fakeyo_1_a", null],
      ["abc988_q", null],
    ],
  );
  assert.deepEqual(retryRows({}, view), []);
});

// AC34-05：2 つのコンテストにある問題は 1 行に「ABC990 C / ARC980 C」。場所がなければ問題 ID（足す条件 g）
test("問題の場所の文字", () => {
  assert.equal(placeText(view.problems[2].places, "arc980_a"), "ABC990 C / ARC980 C");
  assert.equal(placeText(view.problems[1].places, "abc990_b"), "ABC990 B");
  assert.equal(placeText([], "abc988_q"), "abc988_q");
});

// AC 状況・記録の文字。AC 状況の保存がなければ「—」（足す条件 g）
test("AC 状況と記録の文字", () => {
  assert.equal(statusText("ac", true), "AC");
  assert.equal(statusText("tried", true), "提出あり");
  assert.equal(statusText(null, true), "未提出");
  assert.equal(statusText(null, false), "—");
  assert.equal(statusText(undefined, false), "—");
  assert.equal(solvedText("self"), "自力");
  assert.equal(solvedText("editorial"), "解説");
  assert.equal(solvedText(undefined), "—");
});

// AC34-03：行を押したときに出す問題。場所があれば最初の場所、なければ問題 ID の最後の _ より前をコンテストにする
test("行を押したときの問題", () => {
  const rows = retryRows(marks, view);
  assert.deepEqual(rowProblem(rows[0]), { contest: "abc990", task: "arc980_a" });
  assert.deepEqual(rowProblem(retryRows(marks, null)[0]), { contest: "arc980", task: "arc980_a" });
  assert.deepEqual(rowProblem({ problem: "fakeyo_1_a", retry: "2026-11-12", info: null }), { contest: "fakeyo_1", task: "fakeyo_1_a" });
  assert.equal(rowProblem({ problem: "nounderscore", retry: "2026-11-12", info: null }), null);
  assert.equal(rowProblem({ problem: "_a", retry: "2026-11-12", info: null }), null);
  assert.equal(rowProblem({ problem: "abc_", retry: "2026-11-12", info: null }), null);
});
