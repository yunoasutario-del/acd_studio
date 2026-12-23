// 境目をつかんでから離すまでの状態（小さな作業 3。F32 の足す条件 a・b）。画面に触らないので、node のテストで確かめられる。
// 終わりの知らせ（pointerup・pointercancel・lostpointercapture）は重なって届くので、最初の 1 回だけを使う
export type DragSession = {
  // つかんだ。すでに別のポインターでつかんでいれば false
  down(pointerId: number, x: number, y: number): boolean;
  // 動いた。押しただけでまだ動いていないとき・つかんでいないときは false
  move(pointerId: number, x: number, y: number): boolean;
  // 終わった。つかんでいたポインターの、最初の知らせのときだけ true
  finish(pointerId: number): boolean;
  active(): boolean;
};

export function createDragSession(): DragSession {
  let current: { pointerId: number; x: number; y: number; moved: boolean } | null = null;
  return {
    down(pointerId, x, y) {
      if (current) {
        return false;
      }
      current = { pointerId, x, y, moved: false };
      return true;
    },
    move(pointerId, x, y) {
      if (current?.pointerId !== pointerId) {
        return false;
      }
      current.moved ||= x !== current.x || y !== current.y;
      return current.moved;
    },
    finish(pointerId) {
      if (current?.pointerId !== pointerId) {
        return false;
      }
      current = null;
      return true;
    },
    active: () => current !== null,
  };
}
