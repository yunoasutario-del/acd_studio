// ボタンを、Enter を離したときに動かす判断（src/sidebar/enterRelease.ts。Phase 44 の CP3 で見つかった、選ぶ画面がひとりでに終わる件）のテスト。
// 動かし方は logLinks.test.ts と同じ（node --test。依存は足さない）
import { test } from "node:test";
import assert from "node:assert/strict";
import { enterStep, type EnterEvent } from "../src/sidebar/enterRelease.ts";

const down = (key = "Enter", repeat = false): EnterEvent => ({ type: "down", key, repeat });
const up = (key = "Enter"): EnterEvent => ({ type: "up", key });
const leave: EnterEvent = { type: "leave" };

// 順に起きたときの、動かした回数と、ブラウザの動き（押したときのクリック）を止めた回数
function play(events: EnterEvent[]) {
  let pressed = false;
  let opened = 0;
  let prevented = 0;
  for (const event of events) {
    const next = enterStep(pressed, event);
    pressed = next.pressed;
    opened += next.open ? 1 : 0;
    prevented += next.prevent ? 1 : 0;
  }
  return { pressed, opened, prevented };
}

test("Enter は、押したときでなく、離したときに 1 回だけ動かす", () => {
  assert.deepEqual(play([down()]), { pressed: true, opened: 0, prevented: 1 });
  assert.deepEqual(play([down(), up()]), { pressed: false, opened: 1, prevented: 1 });
  assert.deepEqual(play([down(), up(), down(), up()]), { pressed: false, opened: 2, prevented: 2 });
});

test("長く押しても、離すまで動かさず、くり返しのクリックも止める", () => {
  const repeats = Array.from({ length: 30 }, () => down("Enter", true));
  assert.deepEqual(play([down(), ...repeats]), { pressed: true, opened: 0, prevented: 31 });
  assert.deepEqual(play([down(), ...repeats, up()]), { pressed: false, opened: 1, prevented: 31 });
});

// 選ぶ画面を Enter で閉じると、押したままの Enter のくり返しと、離したことだけが、ボタンに届くことがある
test("ほかの所で押し始めた Enter では動かさない", () => {
  assert.deepEqual(play([up()]), { pressed: false, opened: 0, prevented: 0 });
  assert.deepEqual(play([down("Enter", true), up()]), { pressed: false, opened: 0, prevented: 1 });
});

test("押したままボタンから離れたら、離しても動かさない", () => {
  assert.deepEqual(play([down(), leave, up()]), { pressed: false, opened: 0, prevented: 1 });
  assert.deepEqual(play([down(), leave, down("Enter", true), up()]).opened, 0);
});

test("スペースなどのほかのキーは、今までどおりブラウザに任せる", () => {
  assert.deepEqual(play([down(" "), down(" ", true), up(" ")]), { pressed: false, opened: 0, prevented: 0 });
  assert.deepEqual(play([down("Tab"), up("Tab")]), { pressed: false, opened: 0, prevented: 0 });
  // Enter を押したままほかのキーを押したら、Enter の方はやめる。ほかのキーを離しただけなら続ける
  assert.equal(play([down(), down(" "), up(" "), up()]).opened, 0);
  assert.equal(play([down(), up("Shift"), up()]).opened, 1);
});
