// 字下げの 1 段の幅（小さな作業 1 の件 6）。エディタの 1 段（Editor.tsx の indentUnit。タブを開いたときに決める）と、
// 「input! を作る」で書き込む字下げ（inputMacro.ts）に使う。Rust の input_gen.rs の indent_unit と同じ決まり

// 決まらないときの 1 段（今までどおり 4 マス。rustfmt と同じ）
export const DEFAULT_INDENT_UNIT = "    ";

// text の字下げの 1 段（小さな作業 2 の件 3 で決まりを変えた。F28）。行を順に見て、字下げが前の行より深くなった所の
// 増え幅を数え、いちばん多いもの（ほかのどの増え幅より多い）が 2 なら 2 マス。それ以外（4 などが多い・同じ数・
// 増えた所がない）・タブで字下げした行があるときは、今までどおり 4 マス。
// 空白だけの行と、`*` で始まるブロックコメントの続きの行は見ない（前の行にも数えない）
export function detectIndentUnit(text: string): string {
  const steps = new Map<number, number>();
  let previous: number | null = null;
  for (const line of text.split(/\r?\n/)) {
    const lead = /^[ \t]*/.exec(line)?.[0] ?? "";
    const rest = line.slice(lead.length);
    if (rest.trim() === "") {
      continue;
    }
    if (lead.includes("\t")) {
      return DEFAULT_INDENT_UNIT;
    }
    if (rest.startsWith("*")) {
      continue;
    }
    const width = lead.length;
    if (previous !== null && width > previous) {
      steps.set(width - previous, (steps.get(width - previous) ?? 0) + 1);
    }
    previous = width;
  }
  const two = steps.get(2) ?? 0;
  const twoSpaces = two > 0 && [...steps].every(([step, count]) => step === 2 || count < two);
  return twoSpaces ? "  " : DEFAULT_INDENT_UNIT;
}
