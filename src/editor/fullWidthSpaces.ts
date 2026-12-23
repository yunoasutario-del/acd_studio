// エディタで強調する全角スペース（U+3000）の場所（Phase 43。docs/windows-features-plan.md 27 章・F33）。
// 画面に頼らない純粋な関数にして、tests/fullWidthSpaces.test.ts で確かめる

export type Span = { from: number; to: number };

// text の中の全角スペースの場所。続けて並ぶものは 1 つにまとめる。ふつうの空白・タブ・U+00A0 は選ばない
export function fullWidthSpaces(text: string): Span[] {
  return Array.from(text.matchAll(/\u3000+/g), (match) => ({ from: match.index, to: match.index + match[0].length }));
}
