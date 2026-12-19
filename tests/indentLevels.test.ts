// インデントの色分けの段の区切り（src/editor/indentLevels.ts。小さな作業 2 の件 4。S2-04）のテスト。
// 動かし方は logLinks.test.ts と同じ（node --test）
import { test } from "node:test";
import assert from "node:assert/strict";
import { indentLevels } from "../src/editor/indentLevels.ts";

const spans = (text: string, unit: number) => indentLevels(text, unit).map(({ from, to }) => [from, to]);

test("1 段が 4 マスのときは、今までどおり 4 マスごとに 1 段。足りない残りは塗らない", () => {
  assert.deepEqual(spans("        x", 4), [[0, 4], [4, 8]]);
  assert.deepEqual(spans("      x", 4), [[0, 4]]);
  assert.deepEqual(spans("  x", 4), []);
  assert.deepEqual(spans(" * 説明", 4), []);
  assert.deepEqual(spans("x", 4), []);
  assert.deepEqual(spans("", 4), []);
});

test("1 段が 2 マスのときは、2 マスごとに 1 段", () => {
  assert.deepEqual(spans("  x", 2), [[0, 2]]);
  assert.deepEqual(spans("      x", 2), [[0, 2], [2, 4], [4, 6]]);
  assert.deepEqual(spans("   x", 2), [[0, 2]]);
  assert.deepEqual(spans(" * 説明", 2), []);
  // 空白だけの行も、頭から段に分ける（今までと同じ）
  assert.deepEqual(spans("    ", 2), [[0, 2], [2, 4]]);
});

test("タブは、1 段の幅によらず 1 つで 1 段", () => {
  assert.deepEqual(spans("\t\tx", 4), [[0, 1], [1, 2]]);
  assert.deepEqual(spans("\t\tx", 2), [[0, 1], [1, 2]]);
  assert.deepEqual(spans("\t  x", 2), [[0, 1], [1, 3]]);
});
