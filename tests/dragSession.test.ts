// 境目をつかんでから離すまでのテスト（小さな作業 3。足す条件 a・b）
import assert from "node:assert/strict";
import { test } from "node:test";
import { createDragSession } from "../src/layout/dragSession.ts";

test("つかんで動かして離す。終わりは 1 回だけ", () => {
  const session = createDragSession();
  assert.equal(session.move(1, 5, 5), false);
  assert.equal(session.down(1, 10, 20), true);
  assert.equal(session.active(), true);
  assert.equal(session.move(1, 12, 20), true);
  assert.equal(session.finish(1), true);
  assert.equal(session.active(), false);
  // 離したあとに届く lostpointercapture では、もう一度終わらせない
  assert.equal(session.finish(1), false);
  assert.equal(session.move(1, 30, 20), false);
});

test("押しただけで動いていなければ、動いたことにしない。元の位置に戻る動きは知らせる", () => {
  const session = createDragSession();
  session.down(1, 10, 20);
  assert.equal(session.move(1, 10, 20), false);
  assert.equal(session.move(1, 10, 21), true);
  assert.equal(session.move(1, 10, 20), true);
});

test("つかんでいる間は、別のポインターを受け付けない", () => {
  const session = createDragSession();
  session.down(1, 10, 20);
  assert.equal(session.down(2, 50, 50), false);
  assert.equal(session.move(2, 60, 50), false);
  assert.equal(session.finish(2), false);
  assert.equal(session.active(), true);
});
