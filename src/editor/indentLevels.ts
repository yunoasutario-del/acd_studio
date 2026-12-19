// インデントの色分け（indentRainbow.ts）で塗る、行頭の字下げの段の区切り（小さな作業 2 の件 4。F28）。
// 画面に頼らない純粋な関数にして、tests/indentLevels.test.ts で確かめる

export type IndentLevel = { from: number; to: number };

// 行 text の頭の字下げを段に分ける。1 段は unit マスの空白、またはタブ 1 つ。unit に足りない残り（ブロックコメントの " * " など）は塗らない
export function indentLevels(text: string, unit: number): IndentLevel[] {
  const spaces = " ".repeat(Math.max(1, Math.floor(unit)));
  const levels: IndentLevel[] = [];
  let index = 0;
  while (index < text.length) {
    const width = text[index] === "\t" ? 1 : text.startsWith(spaces, index) ? spaces.length : 0;
    if (width === 0) {
      break;
    }
    levels.push({ from: index, to: index + width });
    index += width;
  }
  return levels;
}
