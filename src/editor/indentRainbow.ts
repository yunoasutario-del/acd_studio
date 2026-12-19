// 行頭のインデントを段ごとに塗る（indent-rainbow にあたる表示。Phase 8 作業 5。D-158）
//
// - 1 段は、エディタの 1 段（indentUnit。2 か 4 マス。小さな作業 2 の件 4 で合わせた）の空白、またはタブ 1 つ。
//   4 つの色（tokens.css の --indent-rainbow-1〜4）を順に繰り返す
// - 1 段に足りない残り（ブロックコメントの " * " など）は塗らない（区切りは indentLevels.ts）
// - 塗るのは画面に見えている範囲だけ（大きなファイルでも重くしないため）
import { getIndentUnit } from "@codemirror/language";
import { RangeSetBuilder } from "@codemirror/state";
import { Decoration, ViewPlugin, type DecorationSet, type EditorView, type ViewUpdate } from "@codemirror/view";
import { indentLevels } from "./indentLevels";

const COLORS = 4;
const levelMarks = Array.from({ length: COLORS }, (_, index) =>
  Decoration.mark({ class: `cm-indent-rainbow-${index + 1}` }),
);

function build(view: EditorView): DecorationSet {
  const builder = new RangeSetBuilder<Decoration>();
  const doc = view.state.doc;
  const unit = getIndentUnit(view.state);
  // 折りたたみなどで、見えている範囲が同じ行に 2 つあるときに、同じ行を二度塗らない
  let lastLine = 0;
  for (const { from, to } of view.visibleRanges) {
    let pos = from;
    while (pos <= to) {
      const line = doc.lineAt(pos);
      pos = line.to + 1;
      if (line.number <= lastLine) {
        continue;
      }
      lastLine = line.number;
      indentLevels(line.text, unit).forEach(({ from, to }, level) => {
        builder.add(line.from + from, line.from + to, levelMarks[level % COLORS]);
      });
    }
  }
  return builder.finish();
}

export const indentRainbow = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;

    constructor(view: EditorView) {
      this.decorations = build(view);
    }

    update(update: ViewUpdate) {
      if (
        update.docChanged ||
        update.viewportChanged ||
        getIndentUnit(update.startState) !== getIndentUnit(update.state)
      ) {
        this.decorations = build(update.view);
      }
    }
  },
  { decorations: (plugin) => plugin.decorations },
);
