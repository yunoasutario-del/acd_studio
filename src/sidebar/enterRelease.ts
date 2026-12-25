// OS の選ぶ画面を開くボタンを、Enter を離したときに動かすための判断（画面に依らない。テストは tests/enterRelease.test.ts）。
// ボタンはふつう、Enter を押した時点でクリックになる。押したままだと、Enter のくり返しが、出たばかりの選ぶ画面に届いて
// 「決定」になり、始めに出ていたフォルダが足されてしまう（Phase 44 の CP3 で見つかった）。
// マウスとスペース（もともと、離したときに動く）は、ブラウザに任せる
export type EnterEvent =
  | { type: "down"; key: string; repeat: boolean }
  | { type: "up"; key: string }
  // ボタンから離れた（窓が替わったときも）・ほかのやり方でボタンが動いた
  | { type: "leave" };

// pressed は、このボタンの上で Enter を押し始めて、まだ離していない印。
// open なら動かす。prevent なら、ブラウザの動き（押したときのクリック）を止める
export function enterStep(
  pressed: boolean,
  event: EnterEvent,
): { pressed: boolean; open: boolean; prevent: boolean } {
  if (event.type === "leave") {
    return { pressed: false, open: false, prevent: false };
  }
  if (event.key !== "Enter") {
    return { pressed: pressed && event.type === "up", open: false, prevent: false };
  }
  if (event.type === "down") {
    // くり返しでは押し始めにしない（選ぶ画面を Enter で閉じたあと、押したままのくり返しが届くことがある）
    return { pressed: pressed || !event.repeat, open: false, prevent: true };
  }
  return { pressed: false, open: pressed, prevent: false };
}
