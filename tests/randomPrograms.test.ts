// 「生成器と愚直解を作る」の押せる・押せないと知らせの文（Phase 35。D-259。18 章・F21）。偽の問題 ID を使う
import { test } from "node:test";
import assert from "node:assert/strict";
import { describeRandom, randomBlocked, randomNotice } from "../src/panels/randomPrograms.ts";
import type { Target } from "../src/ipc/workspace.ts";

const python: Target = { package: "abc990/abc990_c", bin: "main", language: "python" };
const a = { contest: "abc990", task: "abc990_c" };
const b = { contest: "abc990", task: "abc990_d" };

test("押せるのは、問題文の欄の問題がパッケージのフォルダの問題と同じときだけ（白紙から解き直すと同じ）", () => {
  assert.equal(randomBlocked(python, a, a), null);
  assert.match(randomBlocked(null, null, a) ?? "", /開いてください/);
  assert.match(randomBlocked(python, null, a) ?? "", /フォルダから問題が決まらない/);
  assert.match(randomBlocked(python, a, b) ?? "", /abc990_d/);
});

test("作った・すでにあった・知らせ", () => {
  const created = {
    created: ["abc990/abc990_c/examples/gen.py", "abc990/abc990_c/examples/naive.py"],
    existed: [],
    error: null,
    note: null,
  };
  assert.equal(describeRandom(created), "examples/ に gen.py・naive.py を作りました");
  const existed = { created: [], existed: created.created, error: null, note: null };
  assert.equal(randomNotice(existed), "examples/ の gen.py・naive.py はすでにあるので変えていません");
  const bare = { ...created, note: "問題文が保存されていないので、生成器はコメントだけです" };
  assert.equal(describeRandom(bare), "examples/ に gen.py・naive.py を作りました。問題文が保存されていないので、生成器はコメントだけです");
  const refused = { created: [], existed: [], error: "「examples」がふつうのフォルダでない", note: null };
  assert.equal(describeRandom(refused), "生成器と愚直解は置けませんでした：「examples」がふつうのフォルダでない");
});

test("古い形の結果（random がない）では、何も足さない", () => {
  assert.equal(describeRandom(undefined), null);
  assert.equal(describeRandom(null), null);
  assert.equal(randomNotice({ created: [], existed: [], error: null, note: null }), "生成器と愚直解は作っていません");
});
