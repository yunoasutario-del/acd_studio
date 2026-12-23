// 全角スペース（U+3000）を色と枠で目立たせる（Phase 43。F33 の 11・12。AC43-15〜17）
//
// - コード・コメント・文字列のどこでも同じ見た目。読み取り専用のタブにも出す
// - 字は置き換えず、印（mark）を付けるだけ。カーソル・選択・コピーは変わらない。見た目は Editor.tsx の .cm-fullWidthSpace
// - 塗るのは画面に見えている範囲だけ（indentRainbow.ts と同じ）
// - 日本語の変換中は、印の位置を動かすだけにして作り直さない（変換中の字の要素を分けないように）。変換が終わったあとの更新で作り直す
import { RangeSetBuilder, type Text } from "@codemirror/state";
import { Decoration, ViewPlugin, type DecorationSet, type EditorView, type ViewUpdate } from "@codemirror/view";
// node のテストからも読めるように、拡張子を付ける（tsconfig の allowImportingTsExtensions）
import { fullWidthSpaces, type Span } from "./fullWidthSpaces.ts";

const mark = Decoration.mark({ class: "cm-fullWidthSpace" });

export function fullWidthSpaceSet(doc: Text, ranges: readonly Span[]): DecorationSet {
  const builder = new RangeSetBuilder<Decoration>();
  for (const { from, to } of ranges) {
    for (const span of fullWidthSpaces(doc.sliceString(from, to))) {
      builder.add(from + span.from, from + span.to, mark);
    }
  }
  return builder.finish();
}

export const fullWidthSpaceMarks = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    // 変換中に作り直しを見送ったか
    stale = false;

    constructor(view: EditorView) {
      this.decorations = fullWidthSpaceSet(view.state.doc, view.visibleRanges);
    }

    update(update: ViewUpdate) {
      const changed = update.docChanged || update.viewportChanged;
      if (update.view.composing) {
        this.decorations = this.decorations.map(update.changes);
        this.stale = this.stale || changed;
      } else if (changed || this.stale) {
        this.decorations = fullWidthSpaceSet(update.state.doc, update.view.visibleRanges);
        this.stale = false;
      }
    }
  },
  { decorations: (plugin) => plugin.decorations },
);
