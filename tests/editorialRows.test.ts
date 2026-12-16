// 「過去問」の「解説 AC」の一覧（Phase 37。元の版の D-261。docs/windows-features-plan.md 20 章）の出し方。
// 問題 ID・コンテスト ID はどれも偽のもの
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  dayText,
  EDITORIAL_SORT_DEFAULT,
  editorialProblemIds,
  editorialRows,
  nextSort,
  retryCell,
  sortMark,
  type EditorialSort,
} from "../src/past/editorialRows.ts";
import { placeText, rowProblem, statusText } from "../src/past/retryRows.ts";
import type { Marks } from "../src/ipc/problemMarks.ts";
import type { RetryView } from "../src/ipc/atcoderProblems.ts";

const marks: Marks = {
  abc990_b: { solved: "editorial", solvedOn: "2026-11-12", retry: "2026-11-13" },
  arc980_a: { solved: "editorial", solvedOn: "2026-11-14" },
  abc990_a: { solved: "editorial", solvedOn: "2026-11-12" },
  // 前の版で付けた記録（日付なし）
  agc970_c: { solved: "editorial" },
  fakejoi_1_a: { solved: "editorial" },
  // 「自力」と、印だけの問題は入らない
  abc989_z: { solved: "self", solvedOn: "2026-11-15" },
  abc988_q: { retry: "2026-11-10" },
};

const view: RetryView = {
  problems: [
    { problem: "abc990_a", places: [{ contest: "abc990", index: "A" }], difficulty: { value: 100, experimental: false }, status: "ac" },
    {
      problem: "abc990_b",
      places: [{ contest: "abc990", index: "B" }],
      difficulty: { value: 1234, experimental: true },
      status: "tried",
    },
    { problem: "agc970_c", places: [{ contest: "agc970", index: "C" }], difficulty: { value: 2400, experimental: false }, status: null },
    {
      problem: "arc980_a",
      places: [
        { contest: "abc991", index: "C" },
        { contest: "arc980", index: "A" },
      ],
      difficulty: null,
      status: "ac",
    },
    { problem: "fakejoi_1_a", places: [{ contest: "fakejoi_1", index: "A" }], difficulty: null, status: null },
  ],
  hasPlaces: true,
  hasStatus: true,
};

const order = (sort: EditorialSort, source: RetryView | null = view) => editorialRows(marks, source, sort).map((row) => row.problem);

// AC37-01：「解説」を付けた問題だけ（AC 状況は問わない）。「自力」・印だけの問題は入らない
test("一覧に入るのは「解説」を付けた問題だけ", () => {
  assert.deepEqual(editorialProblemIds(marks), ["abc990_a", "abc990_b", "agc970_c", "arc980_a", "fakejoi_1_a"]);
  assert.deepEqual(editorialProblemIds({}), []);
  const rows = editorialRows(marks, view, EDITORIAL_SORT_DEFAULT);
  assert.equal(rows.length, 5);
  const b = rows.find((row) => row.problem === "abc990_b");
  assert.deepEqual(
    b && { solvedOn: b.solvedOn, retry: b.retry, difficulty: b.info?.difficulty?.value },
    { solvedOn: "2026-11-12", retry: "2026-11-13", difficulty: 1234 },
  );
  // 一覧の情報がまだ届いていなくても、行は出す（情報なし）
  assert.deepEqual(
    editorialRows(marks, null, EDITORIAL_SORT_DEFAULT).map((row) => row.info),
    [null, null, null, null, null],
  );
});

// AC37-02：最初は付けた日の降順。同じ日は問題 ID の昇順（F23 の 8）。日付のない記録は後ろ
test("最初の並べ方は付けた日の降順で、日付のない記録は後ろ", () => {
  assert.deepEqual(EDITORIAL_SORT_DEFAULT, { key: "date", descending: true });
  assert.deepEqual(order(EDITORIAL_SORT_DEFAULT), ["arc980_a", "abc990_a", "abc990_b", "agc970_c", "fakejoi_1_a"]);
});

// AC37-07：3 つの並べ方 × 2 つの向き。日付のない記録・diff のない問題は、どちらの向きでも後ろ。同じ値は問題 ID の昇順
test("見出しの並べ方と向き", () => {
  assert.deepEqual(order({ key: "date", descending: false }), ["abc990_a", "abc990_b", "arc980_a", "agc970_c", "fakejoi_1_a"]);
  assert.deepEqual(order({ key: "problem", descending: false }), ["abc990_a", "abc990_b", "agc970_c", "arc980_a", "fakejoi_1_a"]);
  assert.deepEqual(order({ key: "problem", descending: true }), ["fakejoi_1_a", "arc980_a", "agc970_c", "abc990_b", "abc990_a"]);
  assert.deepEqual(order({ key: "diff", descending: false }), ["abc990_a", "abc990_b", "agc970_c", "arc980_a", "fakejoi_1_a"]);
  assert.deepEqual(order({ key: "diff", descending: true }), ["agc970_c", "abc990_b", "abc990_a", "arc980_a", "fakejoi_1_a"]);
  // 情報が届いていなければ diff はどれもないので、問題 ID の昇順
  assert.deepEqual(order({ key: "diff", descending: true }, null), ["abc990_a", "abc990_b", "agc970_c", "arc980_a", "fakejoi_1_a"]);
});

// AC37-07：同じ見出しをもう一度押すと向きが入れ替わる。ほかの見出しを押すと、付けた日は降順、問題と diff は昇順から（T3 で決めた）
test("見出しを押したときの並べ方と印", () => {
  assert.deepEqual(nextSort(EDITORIAL_SORT_DEFAULT, "date"), { key: "date", descending: false });
  assert.deepEqual(nextSort({ key: "date", descending: false }, "date"), { key: "date", descending: true });
  assert.deepEqual(nextSort(EDITORIAL_SORT_DEFAULT, "problem"), { key: "problem", descending: false });
  assert.deepEqual(nextSort({ key: "problem", descending: false }, "problem"), { key: "problem", descending: true });
  assert.deepEqual(nextSort({ key: "problem", descending: true }, "diff"), { key: "diff", descending: false });
  assert.deepEqual(nextSort({ key: "diff", descending: false }, "date"), { key: "date", descending: true });
  assert.equal(sortMark(EDITORIAL_SORT_DEFAULT, "date"), "▼");
  assert.equal(sortMark({ key: "date", descending: false }, "date"), "▲");
  assert.equal(sortMark(EDITORIAL_SORT_DEFAULT, "problem"), "");
  assert.equal(sortMark({ key: "diff", descending: false }, "diff"), "▲");
  assert.equal(sortMark({ key: "diff", descending: false }, "date"), "");
});

// AC37-02：付けた日の文字。前の版の記録（日付なし）は「—」
test("付けた日の文字", () => {
  assert.equal(dayText("2026-11-12"), "2026-11-12");
  assert.equal(dayText(null), "—");
});

// AC37-05：「解き直し」の列。印があれば押された見た目で付けた日も出す。記録を読めていない・保存している間は押せない
test("解き直しの列", () => {
  const rows = editorialRows(marks, view, EDITORIAL_SORT_DEFAULT);
  const b = rows.find((row) => row.problem === "abc990_b")!;
  const a = rows.find((row) => row.problem === "abc990_a")!;
  assert.deepEqual(retryCell(b, false), { pressed: true, date: "2026-11-13", disabled: false });
  assert.deepEqual(retryCell(a, false), { pressed: false, date: "", disabled: false });
  assert.deepEqual(retryCell(a, true), { pressed: false, date: "", disabled: true });
});

// AC37-01・04・F23 の 3・4・6：場所・AC 状況・押したときの問題は、解き直しの一覧と同じ関数で出す
// （保存があって提出のない問題は「未提出」。元の版の AC37-04 は「—」）
test("場所・AC 状況・押したときの問題は解き直しの一覧と同じ", () => {
  const rows = editorialRows(marks, view, EDITORIAL_SORT_DEFAULT);
  const arc = rows.find((row) => row.problem === "arc980_a")!;
  const agc = rows.find((row) => row.problem === "agc970_c")!;
  assert.equal(placeText(arc.info?.places ?? [], arc.problem), "ABC991 C / ARC980 A");
  assert.deepEqual(rowProblem(arc), { contest: "abc991", task: "arc980_a" });
  assert.equal(statusText(arc.info?.status, view.hasStatus), "AC");
  assert.equal(statusText(agc.info?.status, view.hasStatus), "未提出");
  assert.equal(statusText(agc.info?.status, false), "—");
  const waiting = editorialRows(marks, null, EDITORIAL_SORT_DEFAULT)[0];
  assert.deepEqual(rowProblem(waiting), { contest: "arc980", task: "arc980_a" });
});
