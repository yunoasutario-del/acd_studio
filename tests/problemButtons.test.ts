// 問題文の欄の見出しのボタンの名前が、Rust 側（src-tauri/src/storage.rs の PROBLEM_BUTTONS）と画面（src/ipc/state.ts の
// PROBLEM_BUTTONS）で同じ並びであることを、文字を読んで見るテスト（Phase 25 作業 2。D-244。決めたこと F3 の 6）。
// 片方だけに足すと、設定を読むときに「知らない名前」と知らされるため。動かし方は logLinks.test.ts と同じ（node --test）
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const rust = readFileSync(new URL("../src-tauri/src/storage.rs", import.meta.url), "utf8");
const ts = readFileSync(new URL("../src/ipc/state.ts", import.meta.url), "utf8");

// Rust：pub const PROBLEM_BUTTONS: [&str; N] = [ "a", "b", ... ];
function rustButtons(): { count: number; names: string[] } {
  const match = /pub const PROBLEM_BUTTONS: \[&str; (\d+)\] = \[([^\]]*)\];/.exec(rust);
  assert.ok(match, "storage.rs に PROBLEM_BUTTONS が見つかりません");
  return {
    count: Number(match[1]),
    names: [...match[2].matchAll(/"([A-Za-z]+)"/g)].map((name) => name[1]),
  };
}

// 画面：export const PROBLEM_BUTTONS = [ { name: "a", label: "…" }, ... ] as const;
function tsButtons(): { name: string; label: string }[] {
  const match = /export const PROBLEM_BUTTONS = \[([\s\S]*?)\] as const;/.exec(ts);
  assert.ok(match, "state.ts に PROBLEM_BUTTONS が見つかりません");
  return [...match[1].matchAll(/\{ name: "([A-Za-z]+)", label: "([^"]*)" \}/g)].map((item) => ({
    name: item[1],
    label: item[2],
  }));
}

test("見出しのボタンの名前は、Rust と画面で同じ並び", () => {
  const { count, names } = rustButtons();
  assert.equal(names.length, count);
  assert.deepEqual(
    tsButtons().map((button) => button.name),
    names,
  );
});

test("「解説」（editorial）は「公式ページ」（openPage）の次", () => {
  const buttons = tsButtons();
  const at = (name: string) => buttons.findIndex((button) => button.name === name);
  assert.notEqual(at("editorial"), -1);
  assert.equal(at("editorial"), at("openPage") + 1);
  assert.equal(buttons[at("editorial")].label, "解説");
});

test("「生成器と愚直解を作る」（makeRandom）は「この問題を作る」の次、「白紙から解き直す」の前（Phase 35。D-259）", () => {
  const buttons = tsButtons();
  const at = (name: string) => buttons.findIndex((button) => button.name === name);
  assert.notEqual(at("makeRandom"), -1);
  assert.equal(at("makeRandom"), at("createProblem") + 1);
  assert.equal(at("restart"), at("makeRandom") + 1);
  assert.equal(buttons[at("makeRandom")].label, "生成器と愚直解を作る");
});
