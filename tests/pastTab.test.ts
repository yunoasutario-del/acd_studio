import { test } from "node:test";
import assert from "node:assert/strict";
import { cellClass, cellText, cellTitle, countText, editorialCount, markOf, nextMark, retryOf, sourceText } from "../src/past/pastTab.ts";
import type { Marks } from "../src/ipc/problemMarks.ts";
import type { PastView } from "../src/ipc/atcoderProblems.ts";

// 過去問のタブの開く・閉じる・Ctrl+W・Ctrl+S・state.json は、設定のタブ（Phase 26）と一緒に tests/centerTabs.test.ts で確かめる

// AC24-05・07：ますの文字・色・説明（偽の問題 ID）
test("ますは diff（なければ —）、AC は緑・提出ありは黄、説明に問題 ID・diff・AC 状況", () => {
  const ac = { problem: "abc999_d", difficulty: { value: 581, experimental: false }, status: "ac" as const };
  const tried = { problem: "abc999_g", difficulty: { value: 2400, experimental: true }, status: "tried" as const };
  const none = { problem: "abc999_h", difficulty: null, status: null };
  assert.equal(cellText(ac), "581");
  assert.equal(cellText(tried), "2400?");
  assert.equal(cellText(none), "—");
  assert.equal(cellClass(ac), "past-ac");
  assert.equal(cellClass(tried), "past-tried");
  assert.equal(cellClass(none), "");
  // 自力・解説の記録のない AC（Phase 33。AC33-03）
  assert.equal(cellTitle(ac, true), "abc999_d\ndiff 581\nAC（自力・解説の記録なし）");
  assert.match(cellTitle(tried, true), /^abc999_g\ndiff 2400\?\n.*試験的な推定.*\n提出あり（AC なし）$/);
  assert.equal(cellTitle(none, true), "abc999_h\ndiff なし\n未提出");
  // ID がなければ、AC 状況は出さない
  assert.equal(cellTitle(none, false), "abc999_h\ndiff なし");
});

// 小さな作業 2 の件 6（元の版の D-255。S2-06）：AWC のますは diff がないので「—」（切り替えの並びは tests/pastJoi.test.ts）
test("AWC のますは「—」と AC 状況", () => {
  const awc = { problem: "awc9999_a", difficulty: null, status: "ac" as const, index: "A" };
  assert.equal(cellText(awc, "awc"), "—");
  assert.equal(cellClass(awc), "past-ac");
  assert.equal(cellTitle(awc, true, undefined, undefined, "awc"), "awc9999_a\ndiff なし\nAC（自力・解説の記録なし）");
});

test("表の上の数と、使った ID の出どころ（ID は出さない）", () => {
  const view: PastView = {
    category: "abc",
    columns: [],
    rows: [],
    acCount: 3,
    problemCount: 120,
    userSource: "login",
    errors: [],
    truncated: false,
  };
  assert.equal(countText(view), "AC 3 / 120 問");
  assert.equal(sourceText(view), "AC 状況：（ログインしているアカウント）");
  assert.equal(countText({ ...view, userSource: "none", acCount: 0 }), "120 問");
  assert.match(sourceText({ ...view, truncated: true }), /続きは次の「更新」で読みます/);
});

// ---- 自力・解説の記録（Phase 33。元の版の D-257。docs/windows-features-plan.md 16 章。偽の問題 ID） ----

const acCell = { problem: "abc999_d", difficulty: { value: 581, experimental: false }, status: "ac" as const };
const triedCell = { problem: "abc999_e", difficulty: null, status: "tried" as const };
const noneCell = { problem: "abc999_f", difficulty: null, status: null };

// AC33-02・03・04：AC のうち解説 AC だけ紫。自力 AC と記録なしの AC は緑。AC していないますの色は変わらない
test("ますの色：解説 AC だけ紫、ほかは今のまま", () => {
  assert.equal(cellClass(acCell, "editorial"), "past-editorial");
  assert.equal(cellClass(acCell, "self"), "past-ac");
  assert.equal(cellClass(acCell, undefined), "past-ac");
  assert.equal(cellClass(triedCell, "editorial"), "past-tried");
  assert.equal(cellClass(triedCell, "self"), "past-tried");
  assert.equal(cellClass(noneCell, "editorial"), "");
});

// AC33-02・03・04 と F19 の 6：説明の AC 状況の行。AC していないますは「記録：…」の行を足す（ID がないときも）
test("ますの説明：自力 AC・解説 AC・記録なしの AC、AC していないますの記録", () => {
  assert.equal(cellTitle(acCell, true, "self"), "abc999_d\ndiff 581\n自力 AC");
  assert.equal(cellTitle(acCell, true, "editorial"), "abc999_d\ndiff 581\n解説 AC");
  assert.equal(cellTitle(acCell, true, undefined), "abc999_d\ndiff 581\nAC（自力・解説の記録なし）");
  assert.equal(cellTitle(triedCell, true, "editorial"), "abc999_e\ndiff なし\n提出あり（AC なし）\n記録：解説");
  assert.equal(cellTitle(noneCell, true, "self"), "abc999_f\ndiff なし\n未提出\n記録：自力");
  assert.equal(cellTitle(triedCell, true, undefined), "abc999_e\ndiff なし\n提出あり（AC なし）");
  // ID がない（AC 状況を出していない）ときも、記録があれば出す
  assert.equal(cellTitle(noneCell, false, "editorial"), "abc999_f\ndiff なし\n記録：解説");
  assert.equal(cellTitle(noneCell, false, undefined), "abc999_f\ndiff なし");
});

function pastView(category: string, rows: PastView["rows"], acCount: number, problemCount: number): PastView {
  return { category, columns: ["A", "B", "C"], rows, acCount, problemCount, userSource: "settings", errors: [], truncated: false };
}

// AC33-05・06：表の上の数の k は、今の表の解説 AC のますの数。2 つのコンテストにある問題（同じ問題 ID）は、両方の表で数える
test("表の上の数：解説 AC のますの数を添える", () => {
  const marks: Marks = {
    abc998_a: { solved: "editorial" },
    abc998_b: { solved: "editorial" },
    abc998_c: { solved: "self" },
    arc997_a: { solved: "editorial" },
    abc996_a: { solved: "editorial" },
  };
  const abc = pastView(
    "abc",
    [
      {
        contest: "abc998",
        cells: [
          { problem: "abc998_a", difficulty: null, status: "ac" },
          { problem: "abc998_b", difficulty: null, status: "tried" },
          { problem: "abc998_c", difficulty: null, status: "ac" },
        ],
      },
      { contest: "abc997", cells: [null, null, { problem: "arc997_a", difficulty: null, status: "ac" }] },
      { contest: "abc996", cells: [{ problem: "abc996_a", difficulty: null, status: null }, null, null] },
    ],
    3,
    5,
  );
  assert.equal(editorialCount(abc, marks), 2);
  assert.equal(countText(abc, marks), "AC 3 / 5 問（解説 2）");
  // 解説 AC がなければ、今までどおり
  assert.equal(countText(abc, {}), "AC 3 / 5 問");
  assert.equal(countText(abc, { abc998_a: { solved: "self" } }), "AC 3 / 5 問");
  // ID がなければ、問題数だけ
  assert.equal(countText({ ...abc, userSource: "none" }, marks), "5 問");
  // 同じ問題 ID が ARC の表にもあれば、そちらでも数える
  const arc = pastView("arc", [{ contest: "arc997", cells: [{ problem: "arc997_a", difficulty: null, status: "ac" }, null, null] }], 1, 1);
  assert.equal(countText(arc, marks), "AC 1 / 1 問（解説 1）");
  assert.equal(cellClass(arc.rows[0].cells[0]!, markOf(marks, "arc997_a")), cellClass(abc.rows[1].cells[2]!, markOf(marks, "arc997_a")));
});

// AC33-01・03：押したときの次の記録。押されているものをもう一度押すと記録なし
test("「自力」「解説」を押したときの次の記録", () => {
  assert.equal(nextMark(undefined, "editorial"), "editorial");
  assert.equal(nextMark(undefined, "self"), "self");
  assert.equal(nextMark("editorial", "editorial"), null);
  assert.equal(nextMark("self", "self"), null);
  assert.equal(nextMark("self", "editorial"), "editorial");
  assert.equal(nextMark("editorial", "self"), "self");
});

// 記録を引くときは、自分の項目だけを見る（constructor などに当たらない）
test("記録の引き方", () => {
  const marks: Marks = { abc999_a: { solved: "self" } };
  assert.equal(markOf(marks, "abc999_a"), "self");
  assert.equal(markOf(marks, "abc999_b"), undefined);
  assert.equal(markOf(marks, "constructor"), undefined);
  assert.equal(markOf(marks, "toString"), undefined);
});

// ---- 解き直しの印（Phase 34。元の版の D-258。docs/windows-features-plan.md 17 章。偽の問題 ID） ----

// AC34-02：印のあるますは右上に印（past-retry）、説明の最後に「解き直す（付けた日 から）」。色と AC 状況の行は今のまま
test("ますの印と説明：解き直す（付けた日 から）", () => {
  assert.equal(cellClass(acCell, "editorial", "2026-11-12"), "past-editorial past-retry");
  assert.equal(cellClass(acCell, undefined, "2026-11-12"), "past-ac past-retry");
  assert.equal(cellClass(noneCell, undefined, "2026-11-12"), "past-retry");
  assert.equal(cellClass(triedCell, "self", undefined), "past-tried");
  assert.equal(cellTitle(acCell, true, "editorial", "2026-11-12"), "abc999_d\ndiff 581\n解説 AC\n解き直す（2026-11-12 から）");
  assert.equal(cellTitle(triedCell, true, "self", "2026-11-12"), "abc999_e\ndiff なし\n提出あり（AC なし）\n記録：自力\n解き直す（2026-11-12 から）");
  assert.equal(cellTitle(noneCell, false, undefined, "2026-11-12"), "abc999_f\ndiff なし\n解き直す（2026-11-12 から）");
  assert.equal(cellTitle(noneCell, false, undefined, undefined), "abc999_f\ndiff なし");
});

// 印の引き方：自分の項目だけを見る。記録だけ・印だけの入れ物も引ける
test("解き直しの印の引き方", () => {
  const marks: Marks = { abc999_a: { solved: "self" }, abc999_b: { retry: "2026-11-12" }, abc999_c: { solved: "editorial", retry: "2026-11-13" } };
  assert.equal(retryOf(marks, "abc999_a"), undefined);
  assert.equal(retryOf(marks, "abc999_b"), "2026-11-12");
  assert.equal(retryOf(marks, "abc999_c"), "2026-11-13");
  assert.equal(markOf(marks, "abc999_b"), undefined);
  assert.equal(markOf(marks, "abc999_c"), "editorial");
  assert.equal(retryOf(marks, "constructor"), undefined);
  assert.equal(retryOf(marks, "__proto__"), undefined);
});
