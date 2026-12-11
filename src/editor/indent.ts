// 字下げの 1 段の幅（小さな作業 1 の件 6）。エディタの 1 段（Editor.tsx の indentUnit。タブを開いたときに決める）と、
// 「input! を作る」で書き込む字下げ（inputMacro.ts）に使う。Rust の input_gen.rs の indent_unit と同じ決まり

// 決まらないときの 1 段（今までどおり 4 マス。rustfmt と同じ）
export const DEFAULT_INDENT_UNIT = "    ";

// text の字下げの 1 段。空白で始まる行（空白だけの行と、`*` で始まるブロックコメントの続きの行は見ない）の幅が、
// すべて 4 の倍数なら 4 マス、すべて 2 の倍数なら 2 マス。それ以外・字下げのある行がない・
// タブで字下げした行があるときは、今までどおり 4 マス
export function detectIndentUnit(text: string): string {
  const widths: number[] = [];
  for (const line of text.split(/\r?\n/)) {
    const lead = /^[ \t]*/.exec(line)?.[0] ?? "";
    const rest = line.slice(lead.length);
    if (lead === "" || rest.trim() === "") {
      continue;
    }
    if (lead.includes("\t")) {
      return DEFAULT_INDENT_UNIT;
    }
    if (rest.startsWith("*")) {
      continue;
    }
    widths.push(lead.length);
  }
  const twoSpaces =
    widths.length > 0 && widths.some((width) => width % 4 !== 0) && widths.every((width) => width % 2 === 0);
  return twoSpaces ? "  " : DEFAULT_INDENT_UNIT;
}
