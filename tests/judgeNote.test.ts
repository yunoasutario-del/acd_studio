// 提出の前の検査の注意の下の出典の行（src/panels/judgeNote.ts。小さな作業 1 の件 3。S1-03）のテスト。
// 動かし方は logLinks.test.ts と同じ（node --test）。ファイルの名前は偽のもの
import { test } from "node:test";
import assert from "node:assert/strict";
import { JUDGE_CRATES_NOTE, judgeNoteFor } from "../src/panels/judgeNote.ts";

test("Rust（.rs）の提出の注意のときだけ、ジャッジのクレートの出典を添える", () => {
  for (const file of ["abc999/a/src/main.rs", "abc999\\a\\src\\bin\\b.rs", "main.RS"]) {
    assert.equal(judgeNoteFor(file), JUDGE_CRATES_NOTE, file);
  }
});

test("C++・Python などの提出の注意には、出典を添えない", () => {
  for (const file of ["abc999/a/main.cpp", "abc999/a/main.py", "lib/seg.hpp", "main.rs.bak", "rs", ""]) {
    assert.equal(judgeNoteFor(file), null, file);
  }
});
