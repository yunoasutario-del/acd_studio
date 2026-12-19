// 字下げの 1 段の幅（src/editor/indent.ts）と、エディタの「input! を作る」の書き込み（src/editor/inputMacro.ts）の
// 小さな作業 1 の件 6（S1-06）のテスト。動かし方は logLinks.test.ts と同じ（node --test）。例は Rust のテスト
// （input_gen.rs の finds_the_indent_unit_of_the_file）と同じ
import { test } from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { rust } from "@codemirror/lang-rust";
import { DEFAULT_INDENT_UNIT, detectIndentUnit } from "../src/editor/indent.ts";
import { planInputMacros } from "../src/editor/inputMacro.ts";

test("2 マスのファイルは 2 マス、4 マスのファイルは 4 マス", () => {
  const two =
    "#include <bits/stdc++.h>\nusing namespace std;\n\nint main() {\n  int n;\n  for (int i = 0; i < n; i++) {\n    cout << i;\n  }\n}\n";
  assert.equal(detectIndentUnit(two), "  ");
  assert.equal(detectIndentUnit(two.replaceAll("\n", "\r\n")), "  ");
  const four = 'fn main() {\n    let n = 1;\n    if n > 0 {\n        println!("{n}");\n    }\n}\n';
  assert.equal(detectIndentUnit(four), "    ");
  // ブロックコメントの続きの行（` * …`）は見ない
  assert.equal(detectIndentUnit("/**\n * 説明\n */\nint main() {\n  return 0;\n}\n"), "  ");
});

// 小さな作業 2 の件 3（F28。S2-03）：字下げが増えた所の増え幅で、いちばん多いものが 2 なら 2 マス、それ以外は 4 マス
test("4 マスのファイルに、ぶら下げの字下げ（6 マスなど）の行が少しあっても 4 マス", () => {
  const hanging = 'def main():\n    n = int(input())\n    for i in range(n):\n        print(i,\n              end="")\n    return\n';
  assert.equal(detectIndentUnit(hanging), "    ");
  assert.equal(detectIndentUnit("def f(a,\n      b):\n    return a + b\n"), "    ");
  assert.equal(detectIndentUnit(hanging.replaceAll("\n", "\r\n")), "    ");
});

test("2 マスのファイルに、4 マスの増え幅が 1 か所あっても 2 マス。増え幅の数が同じなら 4 マス", () => {
  assert.equal(detectIndentUnit("int main() {\n  int a = f(1,\n      2);\n  if (a) {\n    a++;\n  }\n}\n"), "  ");
  assert.equal(detectIndentUnit("int main() {\n  int a;\n  if (a) {\n      a++;\n  }\n}\n"), "    ");
});

test("決まらないときは 4 マス（今までどおり）", () => {
  assert.equal(DEFAULT_INDENT_UNIT, "    ");
  for (const text of [
    "",
    "int main() {}\n",
    "def main():\n\n  \n",
    "int main() {\n\treturn 0;\n}\n",
    "int main() {\n  int a;\n\tint b;\n}\n",
    "int main() {\n   int a;\n}\n",
    "int main() {\n  int a;\n   int b;\n}\n",
  ]) {
    assert.equal(detectIndentUnit(text), "    ", JSON.stringify(text));
  }
});

// 決めた変更を当てた文書
function planned(doc: string, solve: string[], main: string[] | null, mainLoop: boolean): string {
  const state = EditorState.create({ doc, extensions: [rust()] });
  const plan = planInputMacros(state, solve, main, mainLoop);
  assert.ok(plan.ok, plan.ok ? "" : plan.message);
  return state.update({ changes: plan.changes }).state.doc.toString();
}

test("「input! を作る」は、2 マスのファイルには 2 マスで書き込む（Rust の fill_template と同じ結果）", () => {
  const template =
    'use proconio::input;\n\nfn solve() {\n  input! {\n    n: usize,\n  }\n  println!("{n}");\n}\n\nfn main() {\n  solve();\n}\n';
  assert.equal(
    planned(template, ["h: usize,", "w: usize,"], ["t: usize,"], true),
    'use proconio::input;\n\nfn solve() {\n  input! {\n    h: usize,\n    w: usize,\n  }\n  println!("{n}");\n}\n\nfn main() {\n  input! {\n    t: usize,\n  }\n  for _ in 0..t {\n    solve();\n  }\n}\n',
  );
  assert.equal(
    planned("fn solve() {\n  let x = 1;\n}\n\nfn main() {\n  solve();\n}\n", ["n: usize,"], null, false),
    "fn solve() {\n  input! {\n    n: usize,\n  }\n  let x = 1;\n}\n\nfn main() {\n  solve();\n}\n",
  );
});

test("「input! を作る」は、4 マスのファイルには今までどおり 4 マスで書き込む", () => {
  assert.equal(
    planned("fn solve() {\n    let x = 1;\n}\n\nfn main() {\n    solve();\n}\n", ["n: usize,"], null, false),
    "fn solve() {\n    input! {\n        n: usize,\n    }\n    let x = 1;\n}\n\nfn main() {\n    solve();\n}\n",
  );
});
