import { test } from "node:test";
import assert from "node:assert/strict";
import {
  canClear,
  cellMatches,
  filterCountText,
  filterRows,
  NO_MATCH_TEXT,
  PAST_FILTER_DEFAULT,
  readBound,
  resolveFilter,
  STATUS_FILTERS,
  statusDisabled,
  tableHasDifficulty,
  type PastFilter,
} from "../src/past/pastFilter.ts";
import type { PastCell, PastView } from "../src/ipc/atcoderProblems.ts";
import type { Marks } from "../src/ipc/problemMarks.ts";

// 過去問の表の絞り込み（Phase 40。元の版の D-264。docs/windows-features-plan.md 23 章・F27）。問題 ID は偽のもの

function cell(problem: string, difficulty: number | null, status: PastCell["status"], experimental = false): PastCell {
  return { problem, difficulty: difficulty === null ? null : { value: difficulty, experimental }, status, index: problem.slice(-1).toUpperCase() };
}

// ABC の表（AC 状況を出している）と、AC 状況のない場合・JOI の場合
const ABC = { hasDifficulty: true, showStatus: true };
const ABC_NO_STATUS = { hasDifficulty: true, showStatus: false };
// 表の名前（name）は、diff がない表の知らせに使う（小さな作業 2 の件 6 で足した）
const JOI = { hasDifficulty: false, showStatus: true, name: "JOI" };
const AWC = { hasDifficulty: false, showStatus: true, name: "AWC" };

function filter(status: PastFilter["status"], min = "", max = ""): PastFilter {
  return { status, min, max };
}

const marks: Marks = {
  abc999_a: { solved: "self" },
  abc999_b: { solved: "editorial" },
  abc999_c: { retry: "2026-12-01" },
  abc999_d: { solved: "editorial", retry: "2026-12-02" },
};

const acSelf = cell("abc999_a", 100, "ac");
const acEditorial = cell("abc999_b", 400, "ac");
const tried = cell("abc999_c", 1400, "tried");
const triedEditorial = cell("abc999_d", 1600, "tried");
const untouched = cell("abc999_e", 2000, null);
const noDiff = cell("abc999_f", null, null);
const acNoMark = cell("abc999_g", 1500, "ac");

test("状況は 6 つで、AC 状況が要るのは 4 つ。AC 状況を出していないときは、その 4 つを押せない", () => {
  assert.deepEqual(
    STATUS_FILTERS.map(({ value, label }) => [value, label]),
    [
      ["all", "すべて"],
      ["notAc", "AC していない"],
      ["untouched", "手を付けていない"],
      ["editorial", "解説 AC"],
      ["self", "自力 AC"],
      ["retry", "解き直し"],
    ],
  );
  assert.deepEqual(
    STATUS_FILTERS.filter(({ value }) => statusDisabled(value, false)).map(({ value }) => value),
    ["notAc", "untouched", "editorial", "self"],
  );
  assert.deepEqual(STATUS_FILTERS.filter(({ value }) => statusDisabled(value, true)), []);
  assert.deepEqual(PAST_FILTER_DEFAULT, { status: "all", min: "", max: "" });
});

test("diff の欄の読み方：前後の空白を除き、全角の数字も読む。0 以上の整数だけ", () => {
  assert.equal(readBound(""), null);
  assert.equal(readBound("   "), null);
  assert.equal(readBound("\u3000"), null);
  assert.equal(readBound("1400"), 1400);
  assert.equal(readBound(" 1400 "), 1400);
  assert.equal(readBound("１４００"), 1400);
  assert.equal(readBound("\u3000１６００\u3000"), 1600);
  assert.equal(readBound("0"), 0);
  assert.equal(readBound("0400"), 400);
  for (const bad of ["14OO", "1400.5", "-5", "+5", "1,400", "1e3", "abc", "1 400", "99999999999999999999"]) {
    assert.equal(readBound(bad), "unreadable", bad);
  }
});

test("AC40-01・02・03：状況ごと・diff の範囲・両方の判定", () => {
  const all = [acSelf, acEditorial, tried, triedEditorial, untouched, noDiff, acNoMark];
  const matched = (f: PastFilter) =>
    all.filter((c) => cellMatches(c, marks, resolveFilter(f, ABC))).map((c) => c.problem);
  assert.deepEqual(matched(filter("all")), all.map((c) => c.problem));
  // AC していない：提出あり・なしの両方
  assert.deepEqual(matched(filter("notAc")), ["abc999_c", "abc999_d", "abc999_e", "abc999_f"]);
  // 手を付けていない：提出のないもの（記録は見ない）
  assert.deepEqual(matched(filter("untouched")), ["abc999_e", "abc999_f"]);
  // 解説 AC：AC で「解説」（AC していない「解説」の記録は合わない）
  assert.deepEqual(matched(filter("editorial")), ["abc999_b"]);
  assert.deepEqual(matched(filter("self")), ["abc999_a"]);
  // 解き直し：印があれば AC 状況によらない
  assert.deepEqual(matched(filter("retry")), ["abc999_c", "abc999_d"]);
  // diff は両端を含む。diff のない問題は合わない
  assert.deepEqual(matched(filter("all", "1400", "1600")), ["abc999_c", "abc999_d", "abc999_g"]);
  // 片方だけ
  assert.deepEqual(matched(filter("all", "1500")), ["abc999_d", "abc999_e", "abc999_g"]);
  assert.deepEqual(matched(filter("all", "", "400")), ["abc999_a", "abc999_b"]);
  // 両方
  assert.deepEqual(matched(filter("notAc", "1400", "1600")), ["abc999_c", "abc999_d"]);
  assert.deepEqual(matched(filter("retry", "1500", "")), ["abc999_d"]);
  // 試験的な推定（2400?）も同じ数で比べる
  const experimental = cell("abc999_h", 2400, null, true);
  assert.equal(cellMatches(experimental, marks, resolveFilter(filter("all", "2400", "2400"), ABC)), true);
  assert.equal(cellMatches(experimental, marks, resolveFilter(filter("all", "2401"), ABC)), false);
});

test("constructor などのもとからある名前の問題 ID でも、記録を取り違えない", () => {
  const odd = cell("constructor", 100, "ac");
  assert.equal(cellMatches(odd, {}, resolveFilter(filter("self"), ABC)), false);
  assert.equal(cellMatches(odd, {}, resolveFilter(filter("retry"), ABC)), false);
});

test("知らせ：読めない側は使わない・下限が上限より大きいと合う問題がない", () => {
  const lower = resolveFilter(filter("all", "abc", "1600"), ABC);
  assert.deepEqual(lower.notices, ["diff の下限は整数として読めないので、使っていません"]);
  assert.equal(lower.active, true);
  assert.equal(cellMatches(untouched, marks, lower), false);
  assert.equal(cellMatches(tried, marks, lower), true);
  assert.deepEqual(resolveFilter(filter("all", "1400", "x"), ABC).notices, ["diff の上限は整数として読めないので、使っていません"]);
  assert.deepEqual(resolveFilter(filter("all", "x", "y"), ABC).notices, ["diff の下限と上限は整数として読めないので、使っていません"]);
  const reversed = resolveFilter(filter("all", "1600", "1400"), ABC);
  assert.deepEqual(reversed.notices, ["diff の下限が上限より大きいので、合う問題はありません"]);
  assert.equal(reversed.active, true);
  for (const c of [acSelf, tried, triedEditorial, untouched, noDiff]) {
    assert.equal(cellMatches(c, marks, reversed), false, c.problem);
  }
  // 同じ数なら合う
  assert.deepEqual(resolveFilter(filter("all", "1400", "1400"), ABC).notices, []);
  assert.equal(cellMatches(tried, marks, resolveFilter(filter("all", "1400", "1400"), ABC)), true);
});

test("足す条件 a：読めない文字だけで状況が「すべて」なら、絞らず知らせだけ（数も出さない）", () => {
  const r = resolveFilter(filter("all", "abc", ""), ABC);
  assert.equal(r.active, false);
  assert.deepEqual(r.notices, ["diff の下限は整数として読めないので、使っていません"]);
  assert.equal(cellMatches(noDiff, marks, r), true);
  assert.equal(filterCountText(r, 0), "");
  // 空白だけは何も入れていないのと同じ（知らせもない）
  const blank = resolveFilter(filter("all", "  ", "\u3000"), ABC);
  assert.equal(blank.active, false);
  assert.deepEqual(blank.notices, []);
});

test("AC 状況を出していないとき：要る 4 つは絞らずに知らせ、選んだものは覚えたまま。解き直しは使える", () => {
  const f = filter("notAc");
  const r = resolveFilter(f, ABC_NO_STATUS);
  assert.equal(r.active, false);
  assert.deepEqual(r.notices, ["AC 状況を出していないので、状況では絞り込んでいません"]);
  assert.equal(cellMatches(cell("abc999_a", 100, null), marks, r), true);
  // 渡したものは変えない（AC 状況が出る表に戻ると効く）
  assert.deepEqual(f, { status: "notAc", min: "", max: "" });
  assert.equal(resolveFilter(f, ABC).active, true);
  // diff は使える
  const both = resolveFilter(filter("self", "1400"), ABC_NO_STATUS);
  assert.equal(both.active, true);
  assert.equal(cellMatches(cell("abc999_a", 100, null), marks, both), false);
  assert.equal(cellMatches(cell("abc999_e", 2000, null), marks, both), true);
  // 解き直しは使える
  const retry = resolveFilter(filter("retry"), ABC_NO_STATUS);
  assert.equal(retry.active, true);
  assert.deepEqual(retry.notices, []);
  assert.equal(cellMatches(cell("abc999_c", 1400, null), marks, retry), true);
  assert.equal(cellMatches(cell("abc999_e", 2000, null), marks, retry), false);
});

test("AC40-04・足す条件 c：JOI の表では diff を使わず、入れた文字は消さない。ABC の表に戻ると、また効く", () => {
  assert.equal(tableHasDifficulty("joi"), false);
  for (const category of ["abc", "arc", "agc"]) {
    assert.equal(tableHasDifficulty(category), true, category);
  }
  const f = filter("all", "1400", "1600");
  const joi = resolveFilter(f, JOI);
  assert.equal(joi.active, false);
  assert.deepEqual(joi.notices, ["JOI の表には diff がないので、diff では絞り込んでいません"]);
  const joiCell = { problem: "joi9999yo1a_a", difficulty: null, status: null, index: "A" };
  assert.equal(cellMatches(joiCell, marks, joi), true);
  // 入れた文字は残っている
  assert.deepEqual(f, { status: "all", min: "1400", max: "1600" });
  // ABC の表に戻ると効く
  const abc = resolveFilter(f, ABC);
  assert.equal(abc.active, true);
  assert.deepEqual(abc.notices, []);
  assert.equal(cellMatches(untouched, marks, abc), false);
  // JOI でも状況は使える
  const joiStatus = resolveFilter(filter("untouched", "x"), JOI);
  assert.equal(joiStatus.active, true);
  assert.deepEqual(joiStatus.notices, ["JOI の表には diff がないので、diff では絞り込んでいません"]);
  assert.equal(cellMatches(joiCell, marks, joiStatus), true);
  assert.equal(cellMatches({ ...joiCell, status: "tried" }, marks, joiStatus), false);
  // JOI で欄が空なら知らせはない
  assert.deepEqual(resolveFilter(filter("retry"), JOI).notices, []);
});

test("AC40-04 の AWC（小さな作業 2 の件 6。S2-06）：AWC の表でも diff を使わず、状況は使える", () => {
  assert.equal(tableHasDifficulty("awc"), false);
  const f = filter("all", "1400", "");
  const awc = resolveFilter(f, AWC);
  assert.equal(awc.active, false);
  assert.deepEqual(awc.notices, ["AWC の表には diff がないので、diff では絞り込んでいません"]);
  assert.deepEqual(f, { status: "all", min: "1400", max: "" });
  const awcCell = { problem: "awc9999_a", difficulty: null, status: null, index: "A" };
  assert.equal(cellMatches(awcCell, marks, awc), true);
  const untouchedAwc = resolveFilter(filter("untouched"), AWC);
  assert.equal(untouchedAwc.active, true);
  assert.deepEqual(untouchedAwc.notices, []);
  assert.equal(cellMatches(awcCell, marks, untouchedAwc), true);
  assert.equal(cellMatches({ ...awcCell, status: "ac" }, marks, untouchedAwc), false);
});

function view(rows: PastView["rows"]): PastView {
  return {
    category: "abc",
    columns: ["A", "B", "C"],
    rows,
    acCount: 0,
    problemCount: 0,
    userSource: "settings",
    errors: [],
    truncated: false,
    joiKind: null,
    joiOther: false,
  };
}

test("AC40-01：合うますのない回は隠し、「絞り込み：N 問」は合うますの数（2 回出る問題はますの数だけ）", () => {
  const v = view([
    { contest: "abc999", cells: [acSelf, tried, untouched] },
    // 全問 AC の回
    { contest: "abc998", cells: [cell("abc998_a", 100, "ac"), cell("abc998_b", 200, "ac"), null] },
    // 2 つのコンテストにある問題（同じ問題 ID）
    { contest: "arc999", cells: [null, cell("abc999_e", 2000, null), null] },
  ]);
  const r = resolveFilter(filter("notAc"), ABC);
  const result = filterRows(v, marks, r);
  assert.deepEqual(
    result.rows.map(({ row, matches }) => [row.contest, matches]),
    [
      ["abc999", [false, true, true]],
      ["arc999", [false, true, false]],
    ],
  );
  assert.equal(result.count, 3);
  assert.equal(filterCountText(r, result.count), "絞り込み：3 問");
  // 合うものがない
  const none = filterRows(v, marks, resolveFilter(filter("all", "1600", "1400"), ABC));
  assert.deepEqual(none.rows, []);
  assert.equal(none.count, 0);
  assert.equal(filterCountText(resolveFilter(filter("all", "1600", "1400"), ABC), 0), "絞り込み：0 問");
  assert.equal(NO_MATCH_TEXT, "絞り込みに合う問題がありません。");
});

test("AC40-06：「すべて」で欄が空なら、表は元のまま（回もますも全部、数は出さない）", () => {
  const v = view([
    { contest: "abc999", cells: [acSelf, tried, null] },
    { contest: "abc998", cells: [cell("abc998_a", 100, "ac"), null, null] },
  ]);
  const r = resolveFilter(PAST_FILTER_DEFAULT, ABC);
  assert.equal(r.active, false);
  assert.deepEqual(r.notices, []);
  const result = filterRows(v, marks, r);
  assert.deepEqual(
    result.rows.map(({ row, matches }) => [row, matches]),
    [
      [v.rows[0], [true, true, false]],
      [v.rows[1], [true, false, false]],
    ],
  );
  assert.equal(filterCountText(r, result.count), "");
});

test("足す条件 b：「解除」は、状況が「すべて」でないか、欄に文字があれば押せる（読めない文字でも）", () => {
  assert.equal(canClear(PAST_FILTER_DEFAULT), false);
  assert.equal(canClear(filter("retry")), true);
  assert.equal(canClear(filter("all", "abc")), true);
  assert.equal(canClear(filter("all", "", " ")), true);
  assert.equal(canClear(filter("all", "", "1600")), true);
});
