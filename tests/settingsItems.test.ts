// 設定2（VS Code 風の設定の画面。Phase 26。元の版の D-246）の項目の表・検索・今の分類（src/settings/settingsItems.ts）のテスト。
// 動かし方は logLinks.test.ts と同じ（node --test）
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  currentSection,
  filterSettings,
  SETTINGS_ITEMS,
  type ColorRow,
  type KeyRow,
} from "../src/settings/settingsItems.ts";
import { SETTINGS_SECTIONS } from "../src/settings/notifySettings.ts";

// キーの行（表示は、Windows なら Ctrl+R、macOS なら ⌘R の形。画面では keybindings.ts の keyLabel で作る）
const WINDOWS_KEYS: KeyRow[] = [
  { command: "run", label: "実行", key: "Ctrl+R" },
  { command: "test", label: "サンプルテスト", key: "Ctrl+Shift+R" },
  { command: "openSettings", label: "設定", key: "Ctrl+," },
  { command: "stepIn", label: "ステップイン", key: "" },
];
const MAC_KEYS: KeyRow[] = [
  { command: "run", label: "実行", key: "⌘R" },
  { command: "test", label: "サンプルテスト", key: "⇧⌘R" },
];
const COLORS: ColorRow[] = [
  { name: "bg-base", label: "背景", group: "全体" },
  { name: "syntax-keyword", label: "キーワード", group: "構文の色" },
  { name: "fg-default", label: "文字の色", group: "全体" },
];

test("項目の表：どの項目も分類があり、id は重ならない。settings.json の名前は分類ごとに決まった形", () => {
  const sections = new Set<string>(SETTINGS_SECTIONS.map(([id]) => id));
  const ids = new Set<string>();
  for (const item of SETTINGS_ITEMS) {
    assert.ok(sections.has(item.section), item.id);
    assert.ok(!ids.has(item.id), item.id);
    ids.add(item.id);
    assert.ok(item.label.length > 0);
  }
  const json = (id: string) => SETTINGS_ITEMS.find((item) => item.id === id)?.json;
  assert.equal(json("fullWidthSpace"), "editor.fullWidthSpace");
  assert.equal(json("editorFontSize"), "editor.fontSize");
  assert.equal(json("problemFontSize"), "problem.fontSize");
  assert.equal(json("settingsUi"), "editor.settingsUi");
  assert.equal(json("confirmDialog"), "submit.confirmDialog");
  assert.equal(json("pastUser"), "atcoderProblems.user");
  assert.equal(json("followUsers"), "standings.follow");
});

test("「追跡」「follow」「standings」：追跡するユーザー（追跡の分類）で合う（Phase 31）", () => {
  for (const query of ["追跡", "follow", "standings.follow", "STANDINGS", "追跡するユーザー"]) {
    const filter = filterSettings(query, WINDOWS_KEYS, COLORS);
    assert.deepEqual(filter.sections, ["follow"], query);
    assert.deepEqual([...filter.items], ["followUsers"], query);
  }
});

test("空の検索：全部の分類・項目・キー・色が出る", () => {
  const filter = filterSettings("  ", WINDOWS_KEYS, COLORS);
  assert.deepEqual(
    filter.sections,
    SETTINGS_SECTIONS.map(([id]) => id),
  );
  assert.equal(filter.items.size, SETTINGS_ITEMS.length);
  assert.equal(filter.commands.size, WINDOWS_KEYS.length);
  assert.equal(filter.colors.size, COLORS.length);
});

// AC26-03：「font」「文字」「⌘R」（Windows は Ctrl+R）「通知」
test("「font」：settings.json の名前（editor.fontSize・problem.fontSize）で合い、大文字と小文字は区別しない", () => {
  for (const query of ["font", "FONT", "FontSize"]) {
    const filter = filterSettings(query, WINDOWS_KEYS, COLORS);
    assert.deepEqual([...filter.items].sort(), ["editorFontSize", "problemFontSize"], query);
    assert.deepEqual(filter.sections, ["view"], query);
    assert.equal(filter.commands.size, 0);
    assert.equal(filter.colors.size, 0);
  }
});

test("「文字」：項目の名前と色の名前で合う（キーの行・色の行も絞る）", () => {
  const filter = filterSettings("文字", WINDOWS_KEYS, COLORS);
  assert.ok(filter.items.has("editorFontSize"));
  assert.ok(filter.items.has("problemFontSize"));
  assert.ok(!filter.items.has("indentRainbow"));
  assert.deepEqual([...filter.colors], ["fg-default"]);
  assert.ok(filter.sections.includes("colors"));
  assert.ok(filter.sections.includes("view"));
  assert.ok(!filter.sections.includes("keys"));
});

test("キーの表示で合う：Windows は「Ctrl+R」、macOS は「⌘R」。「⌘」は読み替えない（決めたこと 9）", () => {
  const windows = filterSettings("ctrl+r", WINDOWS_KEYS, COLORS);
  assert.deepEqual([...windows.commands], ["run"]);
  assert.deepEqual(windows.sections, ["keys"]);
  assert.equal(filterSettings("⌘R", WINDOWS_KEYS, COLORS).commands.size, 0);
  const mac = filterSettings("⌘R", MAC_KEYS, COLORS);
  assert.deepEqual([...mac.commands].sort(), ["run", "test"]);
  // コマンドの名前でも合う
  assert.deepEqual([...filterSettings("ステップ", WINDOWS_KEYS, COLORS).commands], ["stepIn"]);
});

test("「通知」：分類の名前に合ったら、その分類の項目を全部出す（決めたこと 7）", () => {
  const filter = filterSettings("通知", WINDOWS_KEYS, COLORS);
  const notifyItems = SETTINGS_ITEMS.filter((item) => item.section === "notify").map((item) => item.id);
  assert.ok(notifyItems.length >= 2);
  for (const id of notifyItems) {
    assert.ok(filter.items.has(id), id);
  }
  assert.ok(filter.sections.includes("notify"));
  // 分類の名前「キー」「色」に合えば、キーの行・色の行を全部出す
  assert.equal(filterSettings("キー", WINDOWS_KEYS, COLORS).commands.size, WINDOWS_KEYS.length);
  assert.equal(filterSettings("色", WINDOWS_KEYS, COLORS).colors.size, COLORS.length);
});

test("色は、色の変数の名前（settings.json の colors の名前）でも合う（決めたこと 8）", () => {
  const filter = filterSettings("syntax-key", WINDOWS_KEYS, COLORS);
  assert.deepEqual([...filter.colors], ["syntax-keyword"]);
  assert.deepEqual(filter.sections, ["colors"]);
});

test("「ライブラリ」「libraries」：C++ の自作のライブラリのフォルダ（テンプレートの分類）で合う（Phase 27）", () => {
  for (const query of ["ライブラリ", "libraries", "LIBRARIES/CPP"]) {
    const filter = filterSettings(query, WINDOWS_KEYS, COLORS);
    assert.deepEqual(filter.sections, ["templates"], query);
    assert.deepEqual([...filter.items], ["templates"], query);
  }
});

test("「libraries/rust」「Rust の自作のライブラリ」：Rust の自作のライブラリのフォルダ（テンプレートの分類）で合う（Phase 29）", () => {
  for (const query of ["libraries/rust", "LIBRARIES/RUST", "Rust の自作のライブラリ", "Cargo.toml"]) {
    const filter = filterSettings(query, WINDOWS_KEYS, COLORS);
    assert.deepEqual(filter.sections, ["templates"], query);
    assert.deepEqual([...filter.items], ["templates"], query);
  }
});

test("「libraries/python」「Python の自作のモジュール」：Python の自作のモジュールのフォルダ（テンプレートの分類）で合う（Phase 30）", () => {
  for (const query of ["libraries/python", "LIBRARIES/PYTHON", "Python の自作のモジュール"]) {
    const filter = filterSettings(query, WINDOWS_KEYS, COLORS);
    assert.deepEqual(filter.sections, ["templates"], query);
    assert.deepEqual([...filter.items], ["templates"], query);
  }
});

test("合うものがなければ、分類は空", () => {
  const filter = filterSettings("合わない言葉 xyz", WINDOWS_KEYS, COLORS);
  assert.deepEqual(filter.sections, []);
  assert.equal(filter.items.size, 0);
});

// AC26-02：右をスクロールすると、左の今いる分類が変わる
test("今の分類：見出しが上の端を過ぎた最後の分類。いちばん下までスクロールしたら最後の分類", () => {
  const tops = [
    { id: "keys", top: 0 },
    { id: "colors", top: 500 },
    { id: "view", top: 1200 },
    { id: "templates", top: 1500 },
  ] as const;
  assert.equal(currentSection(tops, 0, 400, 1700), "keys");
  assert.equal(currentSection(tops, 499, 400, 1700), "colors"); // 少しの余裕（見出しへ移ったときの端数）
  assert.equal(currentSection(tops, 800, 400, 1700), "colors");
  assert.equal(currentSection(tops, 1250, 400, 1700), "view");
  // いちばん下（短い最後の分類も選べる）
  assert.equal(currentSection(tops, 1300, 400, 1700), "templates");
  assert.equal(currentSection([], 0, 400, 400), null);
});
