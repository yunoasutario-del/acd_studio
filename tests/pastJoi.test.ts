import { test } from "node:test";
import assert from "node:assert/strict";
import { JOI_KINDS, joiKindOf, joiKindsShown, restorePastJoi } from "../src/past/pastJoi.ts";
import { cellText, cellTitle, countText, PAST_CATEGORIES } from "../src/past/pastTab.ts";
import type { PastView } from "../src/ipc/atcoderProblems.ts";

// ---- JOI の過去問の表（Phase 36。元の版の D-260。docs/windows-features-plan.md 19 章。偽の問題 ID） ----

// F22 の 1：切り替えは ABC・ARC・AGC・AWC・JOI（その右に「解き直し」）。AWC は F28 で入れた
test("表の種類の切り替えは ABC・ARC・AGC・AWC・JOI。AWC は F28 で入れた", () => {
  assert.deepEqual(
    PAST_CATEGORIES.map(({ value, label }) => [value, label]),
    [
      ["abc", "ABC"],
      ["arc", "ARC"],
      ["agc", "AGC"],
      ["awc", "AWC"],
      ["joi", "JOI"],
    ],
  );
});

// AC36-01 と F22 の 2：小分けの並びと名前。「その他」は、あるときだけ出す
test("小分けは 一次予選・予選・二次予選・本選・春合宿・JOI Open・JOIG（その他はあるときだけ）", () => {
  assert.deepEqual(
    JOI_KINDS.map(({ value, label }) => [value, label]),
    [
      ["yo1", "一次予選"],
      ["yo", "予選・二次予選"],
      ["ho", "本選"],
      ["sc", "春合宿"],
      ["open", "JOI Open"],
      ["joig", "JOIG"],
      ["other", "その他"],
    ],
  );
  assert.deepEqual(
    joiKindsShown(false).map(({ value }) => value),
    ["yo1", "yo", "ho", "sc", "open", "joig"],
  );
  assert.deepEqual(
    joiKindsShown(true).map(({ value }) => value),
    ["yo1", "yo", "ho", "sc", "open", "joig", "other"],
  );
});

// AC36-01 と F22 の 4：state.json の pastJoi を読む。知らない値・形の違う値は一次予選
test("残した小分け：知らない値・ないときは一次予選", () => {
  for (const value of ["yo1", "yo", "ho", "sc", "open", "joig", "other"]) {
    assert.equal(joiKindOf(value), value);
  }
  for (const value of [undefined, null, "", "HO", "abc", "ho ", 5, true, {}, ["ho"], "constructor", "toString"]) {
    assert.equal(joiKindOf(value), "yo1", String(value));
  }
  // state.json から戻す値は、文字列ならそのまま残す（利用者が選び直すまで変えない）。ほかは null
  assert.equal(restorePastJoi({ pastJoi: "ho" }), "ho");
  assert.equal(restorePastJoi({ pastJoi: "zzz" }), "zzz");
  assert.equal(restorePastJoi({}), null);
  assert.equal(restorePastJoi({ pastJoi: null }), null);
  assert.equal(restorePastJoi({ pastJoi: 5 as unknown as string }), null);
});

const joiCell = { problem: "joisc2007_anagra", difficulty: null, status: "ac" as const, index: "anagram" };

// AC36-03：JOI の表のますには記号。説明には問題 ID と記号（diff の行はない）。AC 状況・記録・解き直しの行はほかの表と同じ
test("JOI のますは記号、説明は問題 ID と記号", () => {
  assert.equal(cellText(joiCell, "joi"), "anagram");
  assert.equal(cellTitle(joiCell, true, undefined, undefined, "joi"), "joisc2007_anagra\n記号 anagram\nAC（自力・解説の記録なし）");
  assert.equal(
    cellTitle({ ...joiCell, status: null }, false, "editorial", "2026-12-01", "joi"),
    "joisc2007_anagra\n記号 anagram\n記録：解説\n解き直す（2026-12-01 から）",
  );
  // ABC などの表は今までどおり（記号があっても diff を出す）
  const abcCell = { problem: "abc999_d", difficulty: { value: 581, experimental: false }, status: "ac" as const, index: "D" };
  assert.equal(cellText(abcCell, "abc"), "581");
  assert.equal(cellText(abcCell), "581");
  assert.equal(cellTitle(abcCell, true, undefined, undefined, "abc"), "abc999_d\ndiff 581\nAC（自力・解説の記録なし）");
});

// AC36-04：表の上の数は、JOI の表でも同じ形（countText は変えない）
test("JOI の表の上の数", () => {
  const view: PastView = {
    category: "joi",
    columns: ["1", "2"],
    rows: [],
    acCount: 1,
    problemCount: 2,
    userSource: "settings",
    errors: [],
    truncated: false,
    joiKind: "sc",
    joiOther: false,
  };
  assert.equal(countText(view), "AC 1 / 2 問");
  assert.equal(countText(view, { joisc2007_anagra: { solved: "editorial" } }), "AC 1 / 2 問");
});
