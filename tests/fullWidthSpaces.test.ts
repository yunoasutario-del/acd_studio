// 全角スペース（U+3000）の強調の場所（src/editor/fullWidthSpaces.ts・fullWidthSpaceMarks.ts。Phase 43。AC43-15・17）のテスト。
// 動かし方は logLinks.test.ts と同じ（node --test）
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { Text } from "@codemirror/state";
import { fullWidthSpaces } from "../src/editor/fullWidthSpaces.ts";
import { fullWidthSpaceSet } from "../src/editor/fullWidthSpaceMarks.ts";

const FW = "\u3000";
const spans = (text: string) => fullWidthSpaces(text).map(({ from, to }) => [from, to]);

test("全角スペースの場所を返す。続けて並ぶものは 1 つにまとめる", () => {
  assert.deepEqual(spans(`a${FW}b`), [[1, 2]]);
  assert.deepEqual(spans(`${FW}${FW}x${FW}`), [[0, 2], [3, 4]]);
  assert.deepEqual(spans(FW), [[0, 1]]);
});

test("コメント・文字列の中も、コードと同じに見る", () => {
  assert.deepEqual(spans(`x = "あ${FW}い"  # 説明${FW}です`), [[6, 7], [15, 16]]);
});

test("ふつうの空白・タブ・改行・U+00A0・全角の文字は選ばない", () => {
  assert.deepEqual(spans("  a\tb\u00a0c\nあ、ア"), []);
  assert.deepEqual(spans(""), []);
});

function marks(text: string, ranges: { from: number; to: number }[]) {
  const found: [number, number][] = [];
  fullWidthSpaceSet(Text.of(text.split("\n")), ranges).between(0, text.length, (from, to) => {
    found.push([from, to]);
  });
  return found;
}

test("飾りを作るのは、見えている範囲だけ。位置は文書の頭から数える", () => {
  const text = `a${FW}b\n${FW}c\nd${FW}`;
  assert.deepEqual(marks(text, [{ from: 0, to: text.length }]), [[1, 2], [4, 5], [8, 9]]);
  assert.deepEqual(marks(text, [{ from: 4, to: 6 }]), [[4, 5]]);
});

test("見えている範囲が分かれていても（折りたたみ）、並べて作れる。範囲の境目をまたぐものも落ちない", () => {
  const text = `${FW}${FW}ab${FW}`;
  assert.deepEqual(marks(text, [{ from: 0, to: 1 }, { from: 1, to: 5 }]), [[0, 1], [1, 2], [4, 5]]);
  assert.deepEqual(marks(text, []), []);
});

test("幅を変えない形で描く（枠を border にしない）。設定で消したときの規則がある", () => {
  const editor = readFileSync(new URL("../src/editor/Editor.tsx", import.meta.url), "utf8");
  const rule = /"\.cm-fullWidthSpace": \{([^}]*)\}/.exec(editor);
  assert.ok(rule);
  assert.match(rule[1], /inset/);
  assert.doesNotMatch(rule[1], /border:|padding|margin/);
  const css = readFileSync(new URL("../src/App.css", import.meta.url), "utf8");
  assert.match(css, /body\.hide-full-width-space \.cm-editor \.cm-fullWidthSpace \{[^}]*background-color: transparent;[^}]*box-shadow: none;/);
});
