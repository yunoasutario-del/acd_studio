// 作業の場所（エディタ・問題文・下部パネル・右下のパネル）の並べ方（小さな作業 3。計画書の 26.10・F32）。
// 画面に触らない計算だけを置く（App.tsx は、結果を style と hidden に入れるだけ）。
//
// 下部パネルと右下が両方開いているとき：上の段（エディタ｜問題文）と下の段（下部パネル｜右下）に分け、縦の境目は段ごとに動く。
// どちらかを閉じているとき：左（エディタ・下部パネル）と右（問題文・右下）の列にする（問題文を閉じていれば、上下に並べる）
import type { Layout } from "../ipc/state";
import {
  ACTIVITYBAR_WIDTH,
  BOTTOM_PANEL_RATIO,
  BOTTOM_RIGHT_PANEL_RATIO,
  CENTER_MIN,
  PANEL_MIN_HEIGHT,
  RIGHT_COLUMN_MIN,
  RIGHT_COLUMN_WIDTH,
  SIDEBAR_MIN,
  SPLITTERS_WIDTH,
  clamp,
  shouldCollapse,
} from "./sizes.ts";

export type WorkArea = {
  problemWidth: number;
  problemVisible: boolean;
  // 右下だけの幅。null の間は、問題文と同じ幅で一緒に動く。問題文を閉じている間は、いつも幅を持つ
  bottomRightWidth: number | null;
  bottomRightVisible: boolean;
  bottomVisible: boolean;
  // 下部パネルと右下の高さ（作業の場所の高さに対する割合）。左右で共通
  bottomRatio: number;
};

// 境目の名前（どのパネルの、どちら側か）
export type SplitterId = "problemLeft" | "bottomRightLeft" | "bottomTop" | "bottomRightTop";

// 場所：作業の場所の幅・高さに対する割合と、そこからのずれ（px）
type Edge = { part: number; px: number };
export type Box = { left: Edge; right: Edge; top: Edge; bottom: Edge };

// held：この形にはない境目だが、つかんでいるので、離すまで見えない形で残す（隠すと、離した知らせが届かないおそれがある）
type SplitterPlace = { box: Box; show: "shown" | "hidden" | "held" };

export type WorkAreaLayout = {
  // null のパネルは閉じている
  panes: { editor: Box; problem: Box | null; bottom: Box | null; bottomRight: Box | null };
  splitters: Record<SplitterId, SplitterPlace>;
};

export type FittedWidths = { sidebarWidth: number; problemWidth: number; bottomRightWidth: number };

// 作業の場所の、窓の中での位置（px）
export type Frame = { left: number; right: number; top: number; bottom: number };

export function initialWorkArea(): WorkArea {
  return {
    problemWidth: RIGHT_COLUMN_WIDTH,
    problemVisible: true,
    bottomRightWidth: null,
    bottomRightVisible: true,
    bottomVisible: true,
    // 左右で共通なので、高い方（F32 の 3 と同じ決め方）
    bottomRatio: Math.max(BOTTOM_PANEL_RATIO, BOTTOM_RIGHT_PANEL_RATIO),
  };
}

type SavedWorkArea = Pick<
  Layout,
  | "rightWidth"
  | "rightVisible"
  | "bottomRatio"
  | "bottomVisible"
  | "bottomRightRatio"
  | "bottomRightVisible"
  | "bottomRightWidth"
>;

// 問題文を閉じている間は、右下の幅を覚えておく（F32 の 4）
function keepWidth(area: WorkArea): WorkArea {
  return !area.problemVisible && area.bottomRightWidth === null
    ? { ...area, bottomRightWidth: area.problemWidth }
    : area;
}

// state.json から始める形（F32 の 3）。今の版は、問題文を閉じていればいつも bottomRightWidth を書くので、
// 右の列を閉じていて bottomRightWidth がなければ前の版のもの：問題文と右下の両方を閉じて始める
export function restoreWorkArea(layout: SavedWorkArea): WorkArea {
  const bottomRightWidth = layout.bottomRightWidth ?? null;
  const bottomRightVisible =
    layout.bottomRightVisible && (layout.rightVisible || bottomRightWidth !== null);
  const bottomRatio =
    layout.bottomVisible === bottomRightVisible
      ? Math.max(layout.bottomRatio, layout.bottomRightRatio)
      : layout.bottomVisible
        ? layout.bottomRatio
        : layout.bottomRightRatio;
  return keepWidth({
    problemWidth: layout.rightWidth,
    problemVisible: layout.rightVisible,
    bottomRightWidth,
    bottomRightVisible,
    bottomVisible: layout.bottomVisible,
    bottomRatio,
  });
}

// state.json に書く形。高さは、前の版でも同じに見えるように、2 つの項目に同じ値を書く
export function toWorkAreaLayout(area: WorkArea): SavedWorkArea {
  return {
    rightWidth: area.problemWidth,
    rightVisible: area.problemVisible,
    bottomRatio: area.bottomRatio,
    bottomVisible: area.bottomVisible,
    bottomRightRatio: area.bottomRatio,
    bottomRightVisible: area.bottomRightVisible,
    ...(area.bottomRightWidth === null ? {} : { bottomRightWidth: area.bottomRightWidth }),
  };
}

// 実行・テスト・デバッグを始めたとき
export function openBottomPanel(area: WorkArea): WorkArea {
  return { ...area, bottomVisible: true };
}

// 「提出」のとき。問題文は開かない（F32 の 6）
export function openBottomRight(area: WorkArea): WorkArea {
  return { ...area, bottomRightVisible: true };
}

// ウィンドウの幅に合わせて、サイドバー・問題文・右下の幅を決める（D-017・S3-13）。
// エディタ・下部パネルが下限より細くなりそうなときは、段ごとに先に右側を、次にサイドバーを、それぞれ下限まで細くする。
// 覚えている幅（引数）は変えないので、ウィンドウを広げると元の幅に戻る。段に分けていないとき、bottomRightWidth は 0
export function fitWorkArea(
  windowWidth: number,
  sidebar: { width: number; visible: boolean },
  area: WorkArea,
): FittedWidths {
  const sidebarWidth = sidebar.visible ? sidebar.width : 0;
  const room = windowWidth - ACTIVITYBAR_WIDTH - SPLITTERS_WIDTH - CENTER_MIN - sidebarWidth;
  const fit = (width: number) => Math.min(width, Math.max(room, RIGHT_COLUMN_MIN));
  const problemWidth = area.problemVisible ? fit(area.problemWidth) : 0;
  const bottomRightWidth =
    area.bottomVisible && area.bottomRightVisible
      ? fit(Math.max(area.bottomRightWidth ?? area.problemWidth, RIGHT_COLUMN_MIN))
      : 0;
  const over = Math.max(problemWidth, bottomRightWidth) - room;
  const cut = Math.min(Math.max(over, 0), Math.max(0, sidebarWidth - SIDEBAR_MIN));
  return { sidebarWidth: sidebarWidth - cut, problemWidth, bottomRightWidth };
}

const START: Edge = { part: 0, px: 0 };
const END: Edge = { part: 1, px: 0 };
const BEFORE_END: Edge = { part: 1, px: -1 };

// 部品と境目の場所（計画書の 26.10 の表）。held は、つかんでいる境目
export function workAreaLayout(area: WorkArea, widths: FittedWidths, held: SplitterId | null): WorkAreaLayout {
  const { problemVisible, bottomVisible, bottomRightVisible } = area;
  const split = bottomVisible && bottomRightVisible;
  // 上下の境目の線（上の端と下の端）
  const lineTop: Edge = { part: 1 - area.bottomRatio, px: -1 };
  const lineBottom: Edge = { part: 1 - area.bottomRatio, px: 0 };
  // 上の段の縦の境目（問題文の左。閉じていれば右の端）
  const problemLeft: Edge = { part: 1, px: -widths.problemWidth };
  const problemLine: Edge = { part: 1, px: -widths.problemWidth - 1 };

  // 下の段：下部パネルの右の端と、右下の左の端。段に分けていなければ、上の段と同じ所
  const pairLeft: Edge = split ? { part: 1, px: -widths.bottomRightWidth } : problemLeft;
  const pairLine: Edge = split ? { part: 1, px: -widths.bottomRightWidth - 1 } : problemLine;
  // 右下だけが横いっぱい（問題文も下部パネルも閉じている）
  const wide = !problemVisible && !bottomVisible && bottomRightVisible;
  // 問題文を閉じている形では、右の端の線も、上の段（問題文を開く）と下の段（右下を開く）に分ける
  const columns = problemVisible && !split;

  const bottomEdge = { top: BEFORE_END, bottom: END };
  const line = { top: lineTop, bottom: lineBottom };
  const upper = { top: START, bottom: lineTop };
  const lower = { top: lineBottom, bottom: END };
  const untilEdge = { top: START, bottom: BEFORE_END };

  const splitter = (id: SplitterId, inUse: boolean, box: Box): SplitterPlace => ({
    box,
    show: inUse ? "shown" : held === id ? "held" : "hidden",
  });

  return {
    panes: {
      editor: { left: START, right: problemLine, ...(bottomVisible || wide ? upper : untilEdge) },
      problem: problemVisible
        ? { left: problemLeft, right: END, ...(bottomRightVisible ? upper : untilEdge) }
        : null,
      bottom: bottomVisible ? { left: START, right: pairLine, ...lower } : null,
      bottomRight: bottomRightVisible
        ? { left: wide ? { part: 0, px: 1 } : pairLeft, right: END, ...lower }
        : null,
    },
    splitters: {
      problemLeft: splitter("problemLeft", true, {
        left: problemLine,
        right: problemLeft,
        ...(columns ? { top: START, bottom: END } : upper),
      }),
      bottomRightLeft: splitter(
        "bottomRightLeft",
        !columns,
        wide
          ? { left: START, right: { part: 0, px: 1 }, ...lower }
          : {
              left: pairLine,
              right: pairLeft,
              ...(bottomVisible || columns ? lower : { top: lineTop, bottom: BEFORE_END }),
            },
      ),
      bottomTop: splitter("bottomTop", !wide, {
        left: START,
        right: columns ? problemLine : split ? pairLeft : END,
        ...(bottomVisible ? line : bottomEdge),
      }),
      bottomRightTop: splitter("bottomRightTop", problemVisible || bottomRightVisible, {
        left: wide ? START : pairLeft,
        right: END,
        ...(bottomRightVisible ? line : bottomEdge),
      }),
    },
  };
}

// 境目を、ポインターの位置まで動かした形。いつも、つかんだときの形（start）から計算するので、
// 離さずに戻せば元に戻り、閉じたときの幅・高さは、つかむ前のものが残る（S3-11・足す条件 a）
export function dragWorkArea(
  start: WorkArea,
  id: SplitterId,
  pointer: { x: number; y: number },
  frame: Frame,
): WorkArea {
  if (id === "bottomTop" || id === "bottomRightTop") {
    const total = frame.bottom - frame.top;
    if (total <= 0) {
      return start;
    }
    const visible = id === "bottomTop" ? "bottomVisible" : "bottomRightVisible";
    const height = frame.bottom - pointer.y;
    if (shouldCollapse(height, PANEL_MIN_HEIGHT)) {
      return { ...start, [visible]: false };
    }
    const bottomRatio = clamp(height, PANEL_MIN_HEIGHT, total - PANEL_MIN_HEIGHT) / total;
    return { ...start, [visible]: true, bottomRatio };
  }

  const width = frame.right - pointer.x;
  const fitted = clamp(width, RIGHT_COLUMN_MIN, frame.right - frame.left - 1 - CENTER_MIN);
  if (id === "problemLeft") {
    return shouldCollapse(width, RIGHT_COLUMN_MIN)
      ? keepWidth({ ...start, problemVisible: false })
      : { ...start, problemVisible: true, problemWidth: fitted };
  }
  // 右下が横いっぱいのとき、境目は左の端にある。右へ動かすと、下部パネルが開く
  const opening = !start.problemVisible && !start.bottomVisible && start.bottomRightVisible;
  if (opening && shouldCollapse(pointer.x - frame.left, CENTER_MIN)) {
    return start;
  }
  const area = opening ? openBottomPanel(start) : start;
  return shouldCollapse(width, RIGHT_COLUMN_MIN)
    ? { ...area, bottomRightVisible: false }
    : { ...area, bottomRightVisible: true, bottomRightWidth: fitted };
}

// 場所を CSS の値にする（position: absolute の上下左右）
export function toStyle(box: Box): { left: string; right: string; top: string; bottom: string } {
  const css = (part: number, px: number) => `calc(${Math.round(part * 1e6) / 1e4}% + ${px === 0 ? 0 : px}px)`;
  const fromStart = (edge: Edge) => css(edge.part, edge.px);
  const fromEnd = (edge: Edge) => css(1 - edge.part, -edge.px);
  return {
    left: fromStart(box.left),
    right: fromEnd(box.right),
    top: fromStart(box.top),
    bottom: fromEnd(box.bottom),
  };
}
