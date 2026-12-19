// 外部での変更の確認の結果の読み方（src/editor/externalChange.ts。小さな作業 2 の件 2。S2-02・足す条件 b）のテスト。
// 動かし方は logLinks.test.ts と同じ（node --test）
import { test } from "node:test";
import assert from "node:assert/strict";
import { readExternalChoice } from "../src/editor/externalChange.ts";

test("「再読み込み」「上書き」は、その文字のときだけ", () => {
  assert.equal(readExternalChoice("reload"), "reload");
  assert.equal(readExternalChoice("overwrite"), "overwrite");
});

test("キャンセル（Esc・×）と、知らない値では何もしない（上書きしない）", () => {
  for (const value of ["cancel", "Overwrite", "overwrite ", "", null, undefined, true, false, 1, {}]) {
    assert.equal(readExternalChoice(value), "cancel", String(value));
  }
});
