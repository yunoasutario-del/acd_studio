// 検索の番号と、「ほかの探す場所」の出し方（src/sidebar/searchPlaces.ts。Phase 44。F34）のテスト。
// 動かし方は logLinks.test.ts と同じ（node --test。依存は足さない）
import { test } from "node:test";
import assert from "node:assert/strict";
import { nextRun } from "../src/sidebar/searchPlaces.ts";

// 番号は、検索の画面を作り直しても（フォルダの開き直し）、時計が戻っても、前より大きい（足す条件 a）
test("検索の番号は、いつも前より大きい", () => {
  const first = nextRun(1_000);
  assert.ok(first >= 1_000);
  const second = nextRun(1_000);
  assert.ok(second > first);
  assert.ok(nextRun(5) > second);
  assert.equal(nextRun(9_000), 9_000);
  assert.ok(Number.isSafeInteger(nextRun(Date.now())));
});
