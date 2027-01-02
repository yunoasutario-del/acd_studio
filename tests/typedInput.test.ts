// 「自分で入力して実行」の画面の計算（Phase 45。docs/windows-features-plan.md 29 章・F36）
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  afterSent,
  ranTime,
  ranTimeCell,
  restoreRunMode,
  RUN_MODES,
  runHint,
  runModeLayout,
  sendsInput,
  tooLarge,
  typedRunAfter,
} from "../src/panels/typedInput.ts";
import type { RunEvent } from "../src/ipc/run.ts";

// AC45-08
test("動かし方は「input.txt で実行」と「自分で入力して実行」の 2 つ", () => {
  assert.deepEqual(
    RUN_MODES.map(({ mode, label }) => [mode, label]),
    [
      ["input", "input.txt で実行"],
      ["manual", "自分で入力して実行"],
    ],
  );
});

// F36 の 3・9：アプリを閉じても覚える。macOS では、いつも今までの「実行」
test("選んだ動かし方を state.json から戻す。知らない値・macOS は input.txt", () => {
  assert.equal(restoreRunMode({ runMode: "manual" }, false), "manual");
  assert.equal(restoreRunMode({}, false), "input");
  assert.equal(restoreRunMode({ runMode: null }, false), "input");
  assert.equal(restoreRunMode({ runMode: "other" }, false), "input");
  assert.equal(restoreRunMode({ runMode: "manual" }, true), "input");
  assert.deepEqual(runModeLayout("manual"), { runMode: "manual" });
  // 選んだことがない・input.txt なら書かない
  assert.deepEqual(runModeLayout("input"), {});
});

test("「実行」の説明に、自分で入力することを出す", () => {
  assert.equal(runHint("input", "実行の対象：a"), "実行の対象：a");
  assert.equal(runHint("manual", "実行の対象：a"), "自分で入力して実行します。実行の対象：a");
  assert.equal(runHint("manual", undefined), undefined);
});

// AC45-22
test("Enter で送る。日本語の変換を決める Enter・Shift+Enter・押し続けた Enter では送らない", () => {
  const enter = { key: "Enter", shiftKey: false, repeat: false, isComposing: false, keyCode: 13 };
  assert.equal(sendsInput(enter), true);
  assert.equal(sendsInput({ ...enter, isComposing: true }), false);
  assert.equal(sendsInput({ ...enter, keyCode: 229 }), false);
  assert.equal(sendsInput({ ...enter, shiftKey: true }), false);
  assert.equal(sendsInput({ ...enter, repeat: true }), false);
  assert.equal(sendsInput({ ...enter, key: "a", keyCode: 65 }), false);
});

// F36 の 11：UTF-8 の大きさで数える
test("256 KiB を超える入力は送らず、input.txt を勧める", () => {
  assert.equal(tooLarge("1".repeat(256 * 1024)), null);
  assert.match(tooLarge("1".repeat(256 * 1024 + 1)) ?? "", /256 KiB.*input\.txt/);
  assert.match(tooLarge("あ".repeat(90_000)) ?? "", /input\.txt/);
});

test("送ったら欄を空にする。送る間に打った続きは残す", () => {
  assert.equal(afterSent("5 3", "5 3"), "");
  assert.equal(afterSent("5 37", "5 3"), "7");
  assert.equal(afterSent("x", "5 3"), "x");
});

// AC45-11・21：入力欄を出すのは、起動してから終わるまで
test("起動で入力欄が出て、待っているかが分かり、終わると消える", () => {
  const started = typedRunAfter(null, { type: "manualStarted", id: 4 });
  assert.deepEqual(started, { id: 4, waiting: false, ended: false });
  const waiting = typedRunAfter(started, { type: "manualWaiting" });
  assert.deepEqual(waiting, { id: 4, waiting: true, ended: false });
  const log: RunEvent = { type: "log", kind: "stdout", text: "n? " };
  assert.equal(typedRunAfter(waiting, log), waiting);
  const ended = typedRunAfter(waiting, { type: "manualInputEnded" });
  assert.deepEqual(ended, { id: 4, waiting: false, ended: true });
  const finish = { kind: "failed", message: "" } as const;
  assert.equal(typedRunAfter(ended, { type: "finished", finish }), null);
  // 始まっていなければ、何も出さない
  assert.equal(typedRunAfter(null, { type: "manualWaiting" }), null);
});

// AC45-28・F36 の 6
test("時間は、入力を待った時間を含むと分かる形にし、履歴の時間の欄は「—」", () => {
  assert.equal(ranTime(12345, true), "入力を待った時間を含めて 12.3 秒");
  assert.equal(ranTime(12, undefined), "実行時間 12 ms（ローカルの計測）");
  assert.equal(ranTime(12, false), "実行時間 12 ms（ローカルの計測）");
  assert.equal(ranTimeCell(12345, true), "—");
  assert.equal(ranTimeCell(12, undefined), "12 ms");
});

// AC45-13・14：送った入力と、余りの注意は、出力と違う色
test("実行ログの入力と余りの注意に、標準出力と違う色がある", () => {
  const css = readFileSync(new URL("../src/App.css", import.meta.url), "utf8");
  const color = (kind: string) => new RegExp(`\\.run-log-${kind} \\{[^}]*\\bcolor: ([^;]+);`).exec(css)?.[1];
  const colors = ["stdout", "input", "surplus"].map(color);
  assert.ok(colors.every((value) => value !== undefined), String(colors));
  assert.equal(new Set(colors).size, 3, String(colors));
});
