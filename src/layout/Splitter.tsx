import { type CSSProperties, type PointerEvent, useEffect, useRef } from "react";
import { type DragSession, createDragSession } from "./dragSession";

type Props = {
  // "vertical"：左右のペインの境界（縦の線）。"horizontal"：上下のペインの境界（横の線）
  orientation: "vertical" | "horizontal";
  // つかんだとき（まだ動いていない）
  onDragStart?: () => void;
  // ドラッグ中のポインターの位置（ウィンドウの座標）を受け取る
  onDrag: (clientX: number, clientY: number) => void;
  // 離したとき。cancelled は、離す前に取り消された（つかんだときの大きさに戻す）
  onDragEnd?: (cancelled: boolean) => void;
  className?: string;
  style?: CSSProperties;
  hidden?: boolean;
};

// ペインの境界線。ドラッグでペインの大きさを変える（ライブラリは使わない。D-031）
function Splitter({ orientation, onDragStart, onDrag, onDragEnd, className, style, hidden }: Props) {
  const sessionRef = useRef<DragSession | null>(null);
  sessionRef.current ??= createDragSession();
  const session = sessionRef.current;

  // つかんでいる間に外れても、カーソルの形を残さない
  useEffect(
    () => () => {
      if (session.active()) {
        document.body.classList.remove(`dragging-${orientation}`);
      }
    },
    [session, orientation],
  );

  function handlePointerDown(event: PointerEvent<HTMLDivElement>) {
    event.preventDefault();
    if (!session.down(event.pointerId, event.clientX, event.clientY)) {
      return;
    }
    event.currentTarget.setPointerCapture(event.pointerId);
    document.body.classList.add(`dragging-${orientation}`);
    onDragStart?.();
  }

  function handlePointerMove(event: PointerEvent<HTMLDivElement>) {
    if (session.move(event.pointerId, event.clientX, event.clientY)) {
      onDrag(event.clientX, event.clientY);
    }
  }

  // 離した・取り消された・つかめなくなった、のどれか最初の知らせで終わる
  function finish(event: PointerEvent<HTMLDivElement>, cancelled: boolean) {
    if (!session.finish(event.pointerId)) {
      return;
    }
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    document.body.classList.remove(`dragging-${orientation}`);
    onDragEnd?.(cancelled);
  }

  return (
    <div
      className={`splitter splitter-${orientation} ${className ?? ""}`}
      role="separator"
      aria-orientation={orientation}
      hidden={hidden}
      style={style}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={(event) => finish(event, false)}
      onPointerCancel={(event) => finish(event, true)}
      onLostPointerCapture={(event) => finish(event, true)}
    />
  );
}

export default Splitter;
