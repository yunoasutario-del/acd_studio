// 問題ごとのメモ（Phase 39。元の版の D-263。docs/windows-features-plan.md 22 章）の画面の決まり。
// 問題 ID・コンテスト ID はどれも偽のもの
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  createSaveQueue,
  cutMemo,
  MEMO_MAX_CHARS,
  memoCountText,
  memoFirstLine,
  memoLength,
  memoOf,
  memoOverText,
  memoProblemIds,
  memoRows,
  memoTip,
  needsSave,
  nextDraft,
} from "../src/sidebar/memo.ts";
import { cellTitle } from "../src/past/pastTab.ts";
import { COMMAND_LABELS, COMMANDS, findCommand, setKeyBindings, yieldsKeyToApp } from "../src/keybindings.ts";
import type { Marks } from "../src/ipc/problemMarks.ts";
import type { RetryView } from "../src/ipc/atcoderProblems.ts";

type Fixture = { max: number; cases: { name: string; parts: [string, number][]; chars: number }[] };
const fixture: Fixture = JSON.parse(readFileSync(new URL("./fixtures/memo-lengths.json", import.meta.url), "utf8"));
const textOf = (parts: [string, number][]) => parts.map(([part, count]) => part.repeat(count)).join("");

// 足す条件 b：Rust と同じ境い目の例で、数え方（Unicode の文字の数）が同じ。上限も Rust と同じ
test("文字の数え方は Rust と同じ（境い目の例）", () => {
  assert.equal(fixture.max, MEMO_MAX_CHARS);
  const rust = readFileSync(new URL("../src-tauri/src/problem_marks.rs", import.meta.url), "utf8");
  assert.ok(rust.includes("pub const MEMO_MAX_CHARS: usize = 10_000;"));
  assert.ok(fixture.cases.length >= 9);
  for (const { name, parts, chars } of fixture.cases) {
    const text = textOf(parts);
    assert.equal(memoLength(text), chars, name);
    const { saved, over } = cutMemo(text);
    assert.equal(memoLength(saved), Math.min(chars, MEMO_MAX_CHARS), name);
    assert.equal(over, Math.max(chars - MEMO_MAX_CHARS, 0), name);
    assert.ok(text.startsWith(saved), name);
  }
  // 絵文字は UTF-16 では 2 つに数えるが、ここでは 1 文字（textarea の maxLength を使わない理由）
  const emoji = textOf(fixture.cases.find((item) => item.name === "10,000 文字目が絵文字")!.parts);
  assert.equal(emoji.length, MEMO_MAX_CHARS + 1);
  assert.equal(cutMemo(emoji).saved, emoji);
  assert.equal(cutMemo(emoji).over, 0);
  // 10,001 文字目が絵文字なら、絵文字を半分にせずに落とす
  const after = textOf(fixture.cases.find((item) => item.name === "10,001 文字目が絵文字")!.parts);
  assert.equal(cutMemo(after).saved, "a".repeat(MEMO_MAX_CHARS));
});

// F26 の 3：欄の下の数と、超えたときの知らせ
test("数と超えたときの知らせ", () => {
  assert.equal(memoCountText(""), "0 / 10,000");
  assert.equal(memoCountText("a".repeat(1234)), "1,234 / 10,000");
  assert.equal(memoCountText("a".repeat(10050)), "10,050 / 10,000");
  assert.equal(memoOverText("a".repeat(10000)), null);
  assert.equal(memoOverText("a".repeat(9999) + "😀" + "b".repeat(50)), "10,000 文字を超えています。超えた 50 文字は保存していません");
});

// F26 の 8：1 行目は、空白だけの行を飛ばした最初の行の、頭と終わりの空白を除いたもの
test("1 行目の決め方", () => {
  assert.equal(memoFirstLine(undefined), "");
  assert.equal(memoFirstLine("  \n\t\n  解き方：二分探索  \n2 行目"), "解き方：二分探索");
  assert.equal(memoFirstLine("1 行目\r\n2 行目"), "1 行目");
  assert.equal(memoFirstLine(" \n \n"), "");
  // ますの説明は 100 文字で切って「…」（絵文字も 1 文字）
  assert.equal(memoTip(undefined), "");
  assert.equal(memoTip("a".repeat(100)), "a".repeat(100));
  assert.equal(memoTip("😀".repeat(101)), "😀".repeat(100) + "…");
});

// AC39-04：過去問の表のますの説明の最後の行に「メモ：<1 行目>」。メモがなければ足さない
test("ますの説明にメモの 1 行目", () => {
  const cell = { problem: "abc999_d", difficulty: { value: 581, experimental: false }, status: "ac" as const, index: "D" };
  assert.equal(cellTitle(cell, true), "abc999_d\ndiff 581\nAC（自力・解説の記録なし）");
  assert.equal(
    cellTitle(cell, true, "editorial", "2026-11-12", undefined, "\n考え方：累積和\n2 行目"),
    "abc999_d\ndiff 581\n解説 AC\n解き直す（2026-11-12 から）\nメモ：考え方：累積和",
  );
  assert.equal(cellTitle(cell, true, undefined, undefined, "joi", "メモ"), "abc999_d\n記号 D\nAC（自力・解説の記録なし）\nメモ：メモ");
});

const marks: Marks = {
  abc999_a: { memo: "古いメモ", memoOn: "2026-11-01" },
  abc999_b: { solved: "editorial", memo: "新しいメモ\n2 行目", memoOn: "2026-11-12" },
  abc998_c: { memo: "同じ日", memoOn: "2026-11-12" },
  abc999_d: { solved: "self", retry: "2026-11-10" },
  abc999_e: { memo: "日付のない記録" },
};

// AC39-02：一覧はメモのある問題だけを、最後に書いた日の新しい順（同じ日は問題 ID の順、日のないものは後ろ）
test("メモの一覧の並べ方", () => {
  assert.deepEqual(memoProblemIds(marks), ["abc998_c", "abc999_a", "abc999_b", "abc999_e"]);
  const view: RetryView = {
    problems: [{ problem: "abc999_b", places: [{ contest: "abc999", index: "B" }], difficulty: null, status: null }],
    hasPlaces: true,
    hasStatus: false,
  };
  const rows = memoRows(marks, view);
  assert.deepEqual(
    rows.map((row) => [row.problem, row.memoOn]),
    [
      ["abc998_c", "2026-11-12"],
      ["abc999_b", "2026-11-12"],
      ["abc999_a", "2026-11-01"],
      ["abc999_e", null],
    ],
  );
  assert.equal(rows[1].info?.places[0].contest, "abc999");
  assert.equal(rows[0].info, null);
  assert.equal(rows[1].memo, "新しいメモ\n2 行目");
  // もとからあるもの（constructor など）には当たらない
  assert.equal(memoOf(marks, "constructor"), undefined);
  assert.equal(memoOf(null, "abc999_a"), undefined);
  assert.equal(memoOf(marks, "abc999_a"), "古いメモ");
  assert.equal(memoOf(marks, "abc999_d"), undefined);
});

// F26 の 5：保存が要るか（切ったあとの文字が保存してあるものと違うときだけ。空白だけはメモなしと同じ）
test("保存が要るか", () => {
  assert.equal(needsSave("メモ", "メモ"), false);
  assert.equal(needsSave("メモ ", "メモ"), true);
  assert.equal(needsSave("", undefined), false);
  assert.equal(needsSave(" \n ", undefined), false);
  assert.equal(needsSave("", "メモ"), true);
  assert.equal(needsSave("メモ", undefined), true);
  // 超えた分は送らないので、頭の 10,000 文字が保存してあるものと同じなら要らない
  assert.equal(needsSave("a".repeat(10050), "a".repeat(10000)), false);
});

// 足す条件 c：保存の結果が届いても、書いている欄の文字は書き換えない。問題を切り替えたら、その問題のメモにする
test("欄の文字は保存の結果で書き換わらない", () => {
  let draft = nextDraft({ problem: null, text: "", loaded: false }, "abc999_a", null);
  assert.deepEqual(draft, { problem: "abc999_a", text: "", loaded: false });
  // 記録が届いたら、まだ読んでいなければ読む
  draft = nextDraft(draft, "abc999_a", marks);
  assert.deepEqual(draft, { problem: "abc999_a", text: "古いメモ", loaded: true });
  // 書いている途中に、前の保存の結果（古い中身）が届いても、欄の文字はそのまま
  draft = { ...draft, text: "古いメモに書き足した" };
  const older: Marks = { abc999_a: { memo: "古いメモに書", memoOn: "2026-11-12" } };
  assert.equal(nextDraft(draft, "abc999_a", older), draft);
  // 問題を切り替えると、その問題のメモ。戻すと、記録のメモ
  draft = nextDraft(draft, "abc999_b", older);
  assert.deepEqual(draft, { problem: "abc999_b", text: "", loaded: true });
  assert.deepEqual(nextDraft(draft, "abc999_a", older), { problem: "abc999_a", text: "古いメモに書", loaded: true });
  assert.deepEqual(nextDraft(draft, null, older), { problem: null, text: "", loaded: true });
});

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

// 足す条件 c：problem-marks.json への保存は 1 本の列。メモの保存と「自力」などが重なっても、送った順に動かし、送った順に結果を使う
test("保存は送った順に動かし、送った順に結果を使う", async () => {
  const applied: string[] = [];
  const started: string[] = [];
  const enqueue = createSaveQueue<string>((result) => applied.push(result));
  const memo = enqueue(async () => {
    started.push("メモ");
    await wait(30);
    return "メモの結果";
  });
  const mark = enqueue(async () => {
    started.push("自力");
    return "自力の結果";
  });
  // 前の保存が終わるまで、次は始めない
  await wait(5);
  assert.deepEqual(started, ["メモ"]);
  assert.equal(await mark, "自力の結果");
  assert.equal(await memo, "メモの結果");
  assert.deepEqual(started, ["メモ", "自力"]);
  assert.deepEqual(applied, ["メモの結果", "自力の結果"]);

  // 失敗した保存は結果を使わず、呼んだ所に失敗を返す。そのあとの保存は続ける
  const failed = enqueue(async () => {
    throw new Error("書けません");
  });
  const next = enqueue(async () => "次の結果");
  await assert.rejects(failed, /書けません/);
  assert.equal(await next, "次の結果");
  assert.deepEqual(applied, ["メモの結果", "自力の結果", "次の結果"]);
});

const key = (init: Partial<KeyboardEvent>) =>
  ({ key: "m", code: "KeyM", metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...init }) as KeyboardEvent;

// F26 の 1・足す条件 a：既定は Ctrl+Shift+M（Windows。macOS は ⇧⌘M）。エディタが診断の一覧を開かずにアプリへ渡すのは、
// そのキーが「メモ」に割り当てられているときだけ。割り当てを変えたら、Ctrl+Shift+M はエディタに残す（診断の一覧が開く）
test("メモのキーと、エディタが渡すキー", () => {
  assert.ok(COMMANDS.includes("showMemo"));
  assert.equal(COMMAND_LABELS.showMemo, "メモ");
  const storage = readFileSync(new URL("../src-tauri/src/storage.rs", import.meta.url), "utf8");
  assert.ok(storage.includes('binding("showMemo", "m", (true, false, true)),'));

  setKeyBindings([]);
  const ctrlShiftM = key({ key: "M", ctrlKey: true, shiftKey: true });
  assert.equal(findCommand(ctrlShiftM), "showMemo");
  assert.equal(yieldsKeyToApp(ctrlShiftM), true);
  assert.equal(yieldsKeyToApp(key({ ctrlKey: true })), false);
  assert.equal(yieldsKeyToApp(key({ key: "F", code: "KeyF", ctrlKey: true, shiftKey: true })), false);

  setKeyBindings([{ command: "showMemo", key: "j", meta: false, ctrl: true, alt: false, shift: true }]);
  assert.equal(yieldsKeyToApp(ctrlShiftM), false);
  assert.equal(yieldsKeyToApp(key({ key: "J", code: "KeyJ", ctrlKey: true, shiftKey: true })), true);

  // 割り当てなし（key が空）でも、Ctrl+Shift+M はエディタに残す
  setKeyBindings([{ command: "showMemo", key: "", meta: false, ctrl: false, alt: false, shift: false }]);
  assert.equal(yieldsKeyToApp(ctrlShiftM), false);
  setKeyBindings([]);
});

// Editor.tsx が、いちばん先に見るキーの処理で yieldsKeyToApp を使っている（CodeMirror の画面はこのテストでは作れないので、書き方を見る）
test("エディタはメモのキーを先に見る", () => {
  const editor = readFileSync(new URL("../src/editor/Editor.tsx", import.meta.url), "utf8");
  assert.ok(editor.includes("Prec.highest(EditorView.domEventHandlers({ keydown: (event) => yieldsKeyToApp(event) }))"));
});
