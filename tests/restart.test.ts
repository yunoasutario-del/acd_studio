// 「白紙から解き直す」の押せる・押せないと文字（Phase 34。D-258。17 章）。偽の問題 ID を使う
import { test } from "node:test";
import assert from "node:assert/strict";
import { localStamp, mainPath, restartBlocked, restartNotice } from "../src/panels/restart.ts";
import type { Target } from "../src/ipc/workspace.ts";

const rust: Target = { package: "abc990/abc990_a", bin: "abc990_a", language: "rust" };
const cpp: Target = { package: "abc990/abc990_b", bin: "main", language: "cpp" };
const python: Target = { package: "abc990/abc990_c", bin: "main", language: "python" };
const a = { contest: "abc990", task: "abc990_a" };
const b = { contest: "abc990", task: "abc990_b" };

test("main の場所", () => {
  assert.equal(mainPath(rust), "abc990/abc990_a/src/main.rs");
  assert.equal(mainPath(cpp), "abc990/abc990_b/main.cpp");
  assert.equal(mainPath(python), "abc990/abc990_c/main.py");
  // 作業領域のルートのパッケージ
  assert.equal(mainPath({ package: "", bin: "x", language: "rust" }), "src/main.rs");
});

test("押せるのは、問題文の欄の問題がパッケージのフォルダの問題と同じときだけ（AC34-11）", () => {
  // フォルダの問題を出している（紐付けを外していても、同じ問題なら押せる）
  assert.equal(restartBlocked(rust, a, a), null);
  assert.equal(restartBlocked(rust, a, { ...a }), null);
  // 実行の対象がない
  assert.match(restartBlocked(null, null, a) ?? "", /開いてください/);
  // フォルダから問題が決まらない（選択欄で選んだ問題）
  assert.match(restartBlocked(rust, null, a) ?? "", /フォルダから問題が決まらない/);
  // 問題文の欄の問題が違う（理由に両方の問題 ID を出す）
  const different = restartBlocked(rust, a, b) ?? "";
  assert.match(different, /abc990_b/);
  assert.match(different, /abc990_a/);
  // 問題文の欄に問題がない
  assert.notEqual(restartBlocked(rust, a, null), null);
});

test("退避の名前の日時は手元の時刻の YYYYMMDD-HHMMSS", () => {
  assert.equal(localStamp(new Date(2026, 11, 2, 3, 4, 5)), "20261202-030405");
  assert.equal(localStamp(new Date(2026, 0, 31, 23, 59, 59)), "20260131-235959");
});

test("解き直したあとの知らせ", () => {
  const plain = restartNotice({ main: "abc990/abc990_c/main.py", old: "old/main-20261212-101500.py", input: null });
  assert.equal(plain, "abc990/abc990_c/main.py を白紙から書き直しました（前の中身は同じフォルダの old/main-20261212-101500.py）");
  const filled = restartNotice({ main: "abc990/abc990_c/main.py", old: "old/main-20261212-101500.py", input: "入力のコードを入れました" });
  assert.equal(filled, `${plain}。入力のコードを入れました`);
});
