// 作業の場所（エディタ・問題文・下部パネル・右下のパネル）の並べ方のテスト（小さな作業 3。S3-09〜15。F32）
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import {
  type Box,
  type Frame,
  type SplitterId,
  type WorkArea,
  dragWorkArea,
  fitWorkArea,
  initialWorkArea,
  openBottomPanel,
  openBottomRight,
  restoreWorkArea,
  toStyle,
  toWorkAreaLayout,
  workAreaLayout,
} from "../src/layout/workArea.ts";

const SIDEBAR = { width: 275, visible: true };
const CLOSED_SIDEBAR = { width: 275, visible: false };
const HEIGHT = 700;

function area(change: Partial<WorkArea> = {}): WorkArea {
  return {
    problemWidth: 440,
    problemVisible: true,
    bottomRightWidth: null,
    bottomRightVisible: true,
    bottomVisible: true,
    bottomRatio: 0.3,
    ...change,
  };
}

// 問・下・右 の開け閉め。問題文を閉じているときは、右下の幅を覚えている
function form(problem: boolean, bottom: boolean, right: boolean, width: number | null = 520): WorkArea {
  return area({
    problemVisible: problem,
    bottomVisible: bottom,
    bottomRightVisible: right,
    bottomRightWidth: width,
  });
}

const FORMS = [true, false].flatMap((p) =>
  [true, false].flatMap((b) => [true, false].map((r) => [p, b, r] as const)),
);

type Rect = { left: number; right: number; top: number; bottom: number };

function rectOf(box: Box, width: number, height: number): Rect {
  return {
    left: box.left.part * width + box.left.px,
    right: box.right.part * width + box.right.px,
    top: box.top.part * height + box.top.px,
    bottom: box.bottom.part * height + box.bottom.px,
  };
}

// 窓の幅での、部品と境目の場所（px。作業の場所の左上が 0）
function place(state: WorkArea, windowWidth = 1280, sidebar = SIDEBAR, held: SplitterId | null = null) {
  const fitted = fitWorkArea(windowWidth, sidebar, state);
  const width = windowWidth - 52 - fitted.sidebarWidth - 1;
  const layout = workAreaLayout(state, fitted, held);
  const pane = (box: Box | null) => (box ? rectOf(box, width, HEIGHT) : null);
  return {
    width,
    fitted,
    editor: pane(layout.panes.editor)!,
    problem: pane(layout.panes.problem),
    bottom: pane(layout.panes.bottom),
    bottomRight: pane(layout.panes.bottomRight),
    splitters: layout.splitters,
    splitter: (id: SplitterId) => rectOf(layout.splitters[id].box, width, HEIGHT),
  };
}

function frameOf(state: WorkArea, windowWidth = 1280, sidebar = SIDEBAR): Frame {
  const { sidebarWidth } = fitWorkArea(windowWidth, sidebar, state);
  return { left: 53 + sidebarWidth, right: windowWidth, top: 36, bottom: 36 + HEIGHT };
}

const near = (a: number, b: number) => Math.abs(a - b) < 0.001;
const widthOf = (rect: Rect | null) => (rect ? rect.right - rect.left : 0);
const heightOf = (rect: Rect | null) => (rect ? rect.bottom - rect.top : 0);

// 見えている部品と境目が、すきまも重なりもなく、作業の場所をちょうど埋める
function assertTiles(state: WorkArea, windowWidth: number, sidebar: typeof SIDEBAR, label: string) {
  const placed = place(state, windowWidth, sidebar);
  const rects = [placed.editor, placed.problem, placed.bottom, placed.bottomRight].filter((r) => r !== null);
  for (const [id, splitter] of Object.entries(placed.splitters)) {
    if (splitter.show === "shown") {
      const rect = placed.splitter(id as SplitterId);
      assert.ok(near(widthOf(rect), 1) || near(heightOf(rect), 1), `${label}：${id} は 1px の線`);
      rects.push(rect);
    }
  }
  let total = 0;
  for (const [i, a] of rects.entries()) {
    assert.ok(widthOf(a) > 0 && heightOf(a) > 0, `${label}：大きさがある`);
    assert.ok(a.left >= -0.001 && a.top >= -0.001, `${label}：左上からはみ出さない`);
    assert.ok(a.right <= placed.width + 0.001 && a.bottom <= HEIGHT + 0.001, `${label}：右下からはみ出さない`);
    total += widthOf(a) * heightOf(a);
    for (const b of rects.slice(i + 1)) {
      const apart =
        a.right <= b.left + 0.001 || b.right <= a.left + 0.001 || a.bottom <= b.top + 0.001 || b.bottom <= a.top + 0.001;
      assert.ok(apart, `${label}：重ならない`);
    }
  }
  assert.ok(Math.abs(total - placed.width * HEIGHT) < 0.5, `${label}：すきまがない`);
}

test("S3-12：8 つの組み合わせが、どの窓の幅でも、すきまも重なりもなく並ぶ", () => {
  for (const [p, b, r] of FORMS) {
    for (const windowWidth of [800, 1280, 1920]) {
      for (const sidebar of [SIDEBAR, CLOSED_SIDEBAR]) {
        for (const width of [300, 440, 600]) {
          assertTiles(form(p, b, r, width), windowWidth, sidebar, `${p} ${b} ${r} ${windowWidth} ${sidebar.visible} ${width}`);
        }
      }
    }
  }
});

test("S3-12：8 つの組み合わせの形（計画書 26.10 の表）", () => {
  const top = HEIGHT * 0.7 - 1;
  const low = HEIGHT * 0.3;
  for (const [p, b, r] of FORMS) {
    const label = `${p} ${b} ${r}`;
    const at = place(form(p, b, r));
    assert.equal(at.problem !== null, p, label);
    assert.equal(at.bottom !== null, b, label);
    assert.equal(at.bottomRight !== null, r, label);
    // 問題文があるときだけ、エディタの幅が問題文の分だけ狭い
    assert.ok(near(widthOf(at.editor), at.width - 1 - (p ? 440 : 0)), label);
    // エディタの高さ：下部パネルがあるとき・問題文がなくて右下があるときは、上の段だけ
    assert.ok(near(heightOf(at.editor), b || (!p && r) ? top : HEIGHT - 1), label);
    if (p) {
      assert.ok(near(widthOf(at.problem), 440), label);
      // 右下を閉じたら、問題文は下まで
      assert.ok(near(heightOf(at.problem), r ? top : HEIGHT - 1), label);
    }
    if (b) {
      assert.ok(near(heightOf(at.bottom), low), label);
      assert.ok(near(widthOf(at.bottom), at.width - 1 - (r ? 520 : p ? 440 : 0)), label);
    }
    if (r) {
      assert.ok(near(heightOf(at.bottomRight), low), label);
      // 両方開いていれば自分の幅、下部パネルを閉じていれば問題文と同じ幅、問題文もなければ横いっぱい
      assert.ok(near(widthOf(at.bottomRight), b ? 520 : p ? 440 : at.width - 1), label);
    }
  }
});

// 境目を (x, y) まで動かす
function drag(start: WorkArea, id: SplitterId, to: { x?: number; y?: number }, windowWidth = 1280, sidebar = SIDEBAR) {
  const frame = frameOf(start, windowWidth, sidebar);
  return dragWorkArea(start, id, { x: to.x ?? frame.right, y: to.y ?? frame.bottom }, frame);
}

test("S3-09：右下の縦の境目では、右下だけの幅が変わる", () => {
  const start = area();
  const next = drag(start, "bottomRightLeft", { x: 1280 - 600 });
  assert.deepEqual(next, { ...start, bottomRightWidth: 600 });
  const before = place(start);
  const after = place(next);
  assert.deepEqual(after.editor, before.editor);
  assert.deepEqual(after.problem, before.problem);
  assert.ok(near(widthOf(after.bottomRight), 600));
});

test("S3-10：動かすまでは問題文と同じ幅で動き、1 度変えたら問題文につられない", () => {
  const together = drag(area(), "problemLeft", { x: 1280 - 500 });
  assert.equal(together.problemWidth, 500);
  assert.equal(together.bottomRightWidth, null);
  assert.ok(near(widthOf(place(together).bottomRight), 500));
  const apart = drag(area({ bottomRightWidth: 600 }), "problemLeft", { x: 1280 - 300 });
  assert.equal(apart.problemWidth, 300);
  assert.equal(apart.bottomRightWidth, 600);
});

test("S3-11：上下の境目はどちらでも高さが一緒に変わり、下まで動かすとつかんだ側だけが閉じて高さは戻る", () => {
  const start = area({ bottomRightWidth: 600 });
  const { bottom } = frameOf(start);
  for (const id of ["bottomTop", "bottomRightTop"] as const) {
    const moved = drag(start, id, { y: bottom - 350 });
    assert.ok(near(moved.bottomRatio, 0.5));
    const at = place(moved);
    assert.ok(near(heightOf(at.bottom), 350) && near(heightOf(at.bottomRight), 350));
    // 下限は 80px、半分より小さければ閉じる
    assert.ok(near(drag(start, id, { y: bottom - 41 }).bottomRatio, 80 / HEIGHT));
    assert.ok(near(drag(start, id, { y: 0 }).bottomRatio, (HEIGHT - 80) / HEIGHT));
  }
  assert.deepEqual(drag(start, "bottomTop", { y: bottom - 39 }), { ...start, bottomVisible: false });
  assert.deepEqual(drag(start, "bottomRightTop", { y: bottom - 39 }), { ...start, bottomRightVisible: false });
});

test("S3-12：表の閉じ方で閉じる", () => {
  const start = area();
  // 問題文だけが閉じ、右下は残る。そのときの幅を右下の幅として覚える
  assert.deepEqual(drag(start, "problemLeft", { x: 1280 - 119 }), {
    ...start,
    problemVisible: false,
    bottomRightWidth: 440,
  });
  assert.equal(drag(area({ bottomRightWidth: 600 }), "problemLeft", { x: 1279 }).bottomRightWidth, 600);
  assert.deepEqual(drag(start, "bottomRightLeft", { x: 1280 - 119 }), { ...start, bottomRightVisible: false });
});

test("S3-12：どの形からも、表の開き方で、閉じているパネルを開ける", () => {
  for (const [p, b, r] of FORMS) {
    const label = `${p} ${b} ${r}`;
    const start = form(p, b, r);
    const { splitters } = place(start);
    const frame = frameOf(start);
    const shown = (id: SplitterId) => assert.equal(splitters[id].show, "shown", `${label} ${id}`);
    if (!p) {
      shown("problemLeft");
      const next = drag(start, "problemLeft", { x: 1280 - 400 });
      assert.ok(next.problemVisible && next.problemWidth === 400, label);
      assert.deepEqual([next.bottomVisible, next.bottomRightVisible], [b, r], label);
    }
    if (!b) {
      // 右下が横いっぱいのときは、左の端の縦の境目。ほかは、下の端の境目
      const wide = !p && r;
      const id = wide ? "bottomRightLeft" : "bottomTop";
      shown(id);
      const next = wide ? drag(start, id, { x: frame.left + 400 }) : drag(start, id, { y: frame.bottom - 200 });
      assert.ok(next.bottomVisible, label);
      assert.deepEqual([next.problemVisible, next.bottomRightVisible], [p, r], label);
      if (wide) {
        assert.ok(near(widthOf(place(next).bottom), 400 - 1) || near(widthOf(place(next).bottom), 400), label);
      }
      assert.ok(openBottomPanel(start).bottomVisible, label);
    }
    if (!r) {
      const id = p ? "bottomRightTop" : "bottomRightLeft";
      shown(id);
      const next = p ? drag(start, id, { y: frame.bottom - 200 }) : drag(start, id, { x: 1280 - 400 });
      assert.ok(next.bottomRightVisible, label);
      assert.deepEqual([next.problemVisible, next.bottomVisible], [p, b], label);
    }
  }
});

test("右下が横いっぱいのとき、左の端の境目を少し動かしただけでは変わらない", () => {
  const start = form(false, false, true);
  assert.deepEqual(drag(start, "bottomRightLeft", { x: frameOf(start).left + 159 }), start);
});

test("足す条件 a：つかんでいる境目は、どの形になっても隠さない。離したら隠す", () => {
  for (const [p, b, r] of FORMS) {
    for (const id of ["problemLeft", "bottomRightLeft", "bottomTop", "bottomRightTop"] as const) {
      const free = place(form(p, b, r)).splitters[id].show;
      const held = place(form(p, b, r), 1280, SIDEBAR, id).splitters[id].show;
      assert.equal(held, free === "hidden" ? "held" : "shown", `${p} ${b} ${r} ${id}`);
    }
  }
  // 右下を縦の境目で閉じた形では、つかんでいる間だけ残る
  const closed = drag(area(), "bottomRightLeft", { x: 1280 });
  assert.equal(place(closed).splitters.bottomRightLeft.show, "hidden");
  assert.equal(place(closed, 1280, SIDEBAR, "bottomRightLeft").splitters.bottomRightLeft.show, "held");
});

test("足す条件 a：閉じるまで動かし、離さずに戻すと、閉じなかったときと同じになる", () => {
  const start = area();
  const frame = frameOf(start);
  // どの位置も、つかんだときの形から計算する（途中で閉じたことは残らない）
  const path = { problemLeft: 1279, bottomRightLeft: 1279 } as const;
  for (const id of ["problemLeft", "bottomRightLeft"] as const) {
    const closed = dragWorkArea(start, id, { x: path[id], y: 300 }, frame);
    assert.equal(id === "problemLeft" ? closed.problemVisible : closed.bottomRightVisible, false);
    const back = dragWorkArea(start, id, { x: 1280 - 460, y: 300 }, frame);
    assert.ok(back.problemVisible && back.bottomRightVisible);
    assert.equal(back.bottomRightWidth, id === "problemLeft" ? null : 460);
  }
});

test("S3-13：4 つとも開いているとき、窓が 800px なら右の 2 つを 240px まで、次にサイドバーを縮める", () => {
  const state = area({ bottomRightWidth: 600 });
  assert.deepEqual(fitWorkArea(800, SIDEBAR, state), { sidebarWidth: 186, problemWidth: 240, bottomRightWidth: 240 });
  const at = place(state, 800);
  assert.ok(near(widthOf(at.editor), 320) && near(widthOf(at.bottom), 320));
  // 幅を分ける前も同じ
  assert.deepEqual(fitWorkArea(800, SIDEBAR, area()), { sidebarWidth: 186, problemWidth: 240, bottomRightWidth: 240 });
  // 広げると元の幅に戻る（覚えている幅は変えていない）
  assert.deepEqual(fitWorkArea(1280, SIDEBAR, state), { sidebarWidth: 275, problemWidth: 440, bottomRightWidth: 600 });
});

test("S3-13：サイドバーを閉じているときは、段ごとに縮める", () => {
  const state = area({ problemWidth: 400, bottomRightWidth: 600 });
  // 800 - 52 - 2 - 320 = 426：問題文はそのまま、右下だけが縮む
  assert.deepEqual(fitWorkArea(800, CLOSED_SIDEBAR, state), { sidebarWidth: 0, problemWidth: 400, bottomRightWidth: 426 });
});

test("S3-13：下部パネルを閉じているとき・問題文を閉じているときは、開いている方だけを数える", () => {
  // 右下は問題文と同じ幅で並ぶので、覚えている幅は数えない
  assert.deepEqual(fitWorkArea(1280, SIDEBAR, form(true, false, true, 900)), {
    sidebarWidth: 275,
    problemWidth: 440,
    bottomRightWidth: 0,
  });
  assert.deepEqual(fitWorkArea(800, SIDEBAR, form(false, true, true, 600)), {
    sidebarWidth: 186,
    problemWidth: 0,
    bottomRightWidth: 240,
  });
  assert.deepEqual(fitWorkArea(800, SIDEBAR, form(false, false, true, 600)), {
    sidebarWidth: 275,
    problemWidth: 0,
    bottomRightWidth: 0,
  });
});

test("S3-13：境目を動かしても、右の 2 つは 240px、エディタと下部パネルは 320px より狭くならない", () => {
  for (const id of ["problemLeft", "bottomRightLeft"] as const) {
    const narrow = place(drag(area(), id, { x: 1280 - 130 }));
    const wide = place(drag(area(), id, { x: 400 }));
    const [right, left] =
      id === "problemLeft" ? [narrow.problem, wide.editor] : [narrow.bottomRight, wide.bottom];
    assert.ok(near(widthOf(right), 240), id);
    assert.ok(near(widthOf(left), 320), id);
  }
});

test("S3-15：「提出」では右下だけ、実行・テストでは下部パネルだけを開く", () => {
  const closed = form(false, false, false, 500);
  assert.deepEqual(openBottomRight(closed), { ...closed, bottomRightVisible: true });
  assert.deepEqual(openBottomPanel(closed), { ...closed, bottomVisible: true });
  const open = area();
  assert.deepEqual(openBottomRight(open), open);
});

const OLD = {
  rightWidth: 400,
  rightVisible: true,
  bottomRatio: 0.25,
  bottomVisible: true,
  bottomRightRatio: 0.375,
  bottomRightVisible: true,
};

test("S3-14：前の版の state.json から始める形（F32 の 3）", () => {
  assert.deepEqual(restoreWorkArea(OLD), {
    problemWidth: 400,
    problemVisible: true,
    bottomRightWidth: null,
    bottomRightVisible: true,
    bottomVisible: true,
    bottomRatio: 0.375,
  });
  // 片方だけなら、開いている方の高さ
  assert.equal(restoreWorkArea({ ...OLD, bottomRightVisible: false }).bottomRatio, 0.25);
  assert.equal(restoreWorkArea({ ...OLD, bottomRatio: 0.6, bottomVisible: false }).bottomRatio, 0.375);
  // 右の列を閉じていたら、問題文と右下の両方を閉じて始める。高さは、見えていた下部パネルのもの
  const closed = restoreWorkArea({ ...OLD, rightVisible: false });
  assert.deepEqual([closed.problemVisible, closed.bottomRightVisible], [false, false]);
  assert.equal(closed.bottomRatio, 0.25);
  // そこから「提出」で右下だけを開き、保存して開き直しても、開いたまま
  const opened = openBottomRight(closed);
  assert.deepEqual(restoreWorkArea(toWorkAreaLayout(opened)), opened);
});

test("S3-14：保存して開き直すと、同じ形に戻る。前の版にも同じ高さで見える", () => {
  for (const [p, b, r] of FORMS) {
    for (const state of [form(p, b, r), ...(p ? [form(p, b, r, null)] : [])]) {
      const saved = toWorkAreaLayout(state);
      assert.deepEqual(restoreWorkArea(JSON.parse(JSON.stringify(saved))), state);
      assert.equal(saved.bottomRatio, saved.bottomRightRatio);
      assert.equal("bottomRightWidth" in saved, state.bottomRightWidth !== null);
    }
  }
});

test("S3-14：右下の幅が下限より狭ければ 240px、null なら問題文と同じ幅", () => {
  const narrow = restoreWorkArea({ ...OLD, bottomRightWidth: 5 });
  assert.equal(fitWorkArea(1280, SIDEBAR, narrow).bottomRightWidth, 240);
  assert.equal(restoreWorkArea({ ...OLD, bottomRightWidth: null }).bottomRightWidth, null);
});

test("初めて起動したときは、4 つとも開き、右下は問題文と同じ幅", () => {
  const state = initialWorkArea();
  assert.ok(state.problemVisible && state.bottomVisible && state.bottomRightVisible);
  assert.equal(state.problemWidth, 440);
  assert.equal(state.bottomRightWidth, null);
  assert.equal(state.bottomRatio, 3 / 8);
});

test("場所を CSS の値にする", () => {
  const { panes } = workAreaLayout(area(), { sidebarWidth: 275, problemWidth: 440, bottomRightWidth: 440 }, null);
  assert.deepEqual(toStyle(panes.problem!), {
    left: "calc(100% + -440px)",
    right: "calc(0% + 0px)",
    top: "calc(0% + 0px)",
    bottom: "calc(30% + 1px)",
  });
});

// 作業の場所の中の境目は、.splitter の position: relative（サイドバーの境目が使う）に負けない強さで absolute にする。
// 強さが同じだと、あとに書いた方が勝ち、toStyle の場所に出ない
test("App.css：作業の場所の部品と境目は absolute、サイドバーの境目は relative のまま", () => {
  const css = readFileSync(new URL("../src/App.css", import.meta.url), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
  const positions = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].flatMap(([, selectors, body]) => {
    const position = /(?:^|[;\s])position:\s*([a-z]+)/.exec(body)?.[1];
    return position ? selectors.split(",").map((selector) => [selector.trim(), position] as const) : [];
  });
  const of = (selector: string) => positions.filter(([s]) => s === selector).map(([, position]) => position);
  assert.deepEqual(of(".work-area > *"), ["absolute"]);
  assert.deepEqual(of(".work-area > .splitter"), ["absolute"]);
  assert.deepEqual(of(".splitter"), ["relative"]);
  // 4 つの部品と境目のクラスは、ほかで position を指定しない
  for (const name of [".editor", ".problem", ".bottom-panel", ".bottom-right-panel", ".splitter-vertical", ".splitter-horizontal", ".splitter-held", ".splitter-at-left"]) {
    assert.deepEqual(of(name), [], name);
  }
});
