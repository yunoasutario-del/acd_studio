// タブの名前（src/editor/tabLabel.ts）と、読み取り専用のタブのキー（src/editor/readOnlyKey.ts。Phase 44。F34 の足す条件 c・e・f）のテスト。
// 動かし方は logLinks.test.ts と同じ（node --test。依存は足さない）
import { test } from "node:test";
import assert from "node:assert/strict";
import { isReadOnlyKey, needsFreshText, placeKey } from "../src/editor/readOnlyKey.ts";
import { tabLabel } from "../src/editor/tabLabel.ts";

type Tab = Parameters<typeof tabLabel>[0];

const file = (path: string): Tab => ({ path });
// 定義へのジャンプのタブ
const jump = (path: string, location: string): Tab => ({ path: `file:///${path}`, readOnly: { location } });
// 「ほかの探す場所」のタブ
const place = (id: number, path: string, location: string): Tab => ({
  path: placeKey(id, path),
  readOnly: { location, place: true },
});
const labels = (tabs: Tab[]) => tabs.map((tab) => tabLabel(tab, tabs));

test("場所のファイルのキーは、読み取り専用のタブのキーになる", () => {
  assert.ok(isReadOnlyKey(placeKey(1, "abc001/a.cpp")));
  assert.ok(isReadOnlyKey("file:///C:/lib/a.cpp"));
  // 開いているフォルダの中のファイルの相対パスは、読み取り専用にならない
  for (const path of ["abc001/a.cpp", "place/a.cpp", "place:/a.cpp", "file/a.cpp"]) {
    assert.ok(!isReadOnlyKey(path), path);
  }
});

// 場所の番号が違えば、同じ相対パスでも別のタブ（足す条件 c。番号は使い回さない）
test("場所のファイルのキーは、番号とパスの両方で決まる", () => {
  const keys = [placeKey(1, "a.cpp"), placeKey(2, "a.cpp"), placeKey(1, "2/a.cpp"), placeKey(12, "a.cpp")];
  assert.equal(new Set(keys).size, keys.length);
  // 色分けは名前の終わりで決めるので、拡張子はそのまま残る
  assert.ok(placeKey(1, "日本語 #1.cpp").endsWith(".cpp"));
});

// 名前に記号があっても、違う名前にならない（足す条件 e）
test("記号のある名前が、そのまま出る", () => {
  for (const name of ["a%20b.cpp", "a b.cpp", "a#b.cpp", "100%.cpp", "日本語.cpp", "a?b&c.cpp", "%.txt"]) {
    const tab = place(1, `100% #1/${name}`, `~/lib/100% #1/${name}`);
    assert.deepEqual(tabLabel(tab, [tab]), { name, folder: null });
  }
  const names = ["a%20b.cpp", "a b.cpp"].map((name) => place(1, name, `~/lib/${name}`));
  assert.notEqual(names[0].path, names[1].path);
  // 名前が違うので、フォルダの名前は添えない
  assert.deepEqual(labels(names), [
    { name: "a%20b.cpp", folder: null },
    { name: "a b.cpp", folder: null },
  ]);
});

// 違うフォルダの a.cpp を並べても見分けられる（足す条件 f）
test("場所のファイルは、同じ名前が並ぶとフォルダの名前を添える", () => {
  assert.deepEqual(
    labels([
      place(1, "abc001/a.cpp", "~/old/abc001/a.cpp"),
      place(1, "abc002/a.cpp", "~/old/abc002/a.cpp"),
      place(1, "abc002/b.cpp", "~/old/abc002/b.cpp"),
    ]),
    [
      { name: "a.cpp", folder: "…/abc001" },
      { name: "a.cpp", folder: "…/abc002" },
      { name: "b.cpp", folder: null },
    ],
  );
  // 場所が違い、場所の中のパスが同じ（場所の名前も同じ）
  assert.deepEqual(
    labels([place(1, "a.cpp", "~/x/lib/a.cpp"), place(2, "a.cpp", "~/y/lib/a.cpp")]).map((label) => label.folder),
    ["…/x", "…/y"],
  );
  // ホームの外（Windows の区切り）
  assert.deepEqual(
    labels([place(1, "a.cpp", "D:\\one\\a.cpp"), place(2, "a.cpp", "D:\\two\\a.cpp")]).map((label) => label.folder),
    ["…/one", "…/two"],
  );
});

test("場所のファイルは、いつものタブ・定義へのジャンプのタブと同じ名前でも添える", () => {
  const [normal, library, placed] = labels([
    file("abc003/a.cpp"),
    jump("C:/lib/include/a.cpp", "C:\\lib\\include\\a.cpp"),
    place(1, "abc001/a.cpp", "~/old/abc001/a.cpp"),
  ]);
  assert.deepEqual(placed, { name: "a.cpp", folder: "…/abc001" });
  // いつものタブと、定義へのジャンプのタブの出方は、今までと同じ
  assert.deepEqual(normal, { name: "a.cpp", folder: null });
  assert.deepEqual(library, { name: "a.cpp", folder: null });
});

test("いつものタブと、定義へのジャンプのタブの名前は変わらない", () => {
  assert.deepEqual(labels([file("abc001/a.cpp"), file("abc002/a.cpp"), file("b.cpp")]), [
    { name: "a.cpp", folder: "abc001" },
    { name: "a.cpp", folder: "abc002" },
    { name: "b.cpp", folder: null },
  ]);
  assert.deepEqual(labels([file("x/abc001/a.cpp"), file("a.cpp")]), [
    { name: "a.cpp", folder: "…/abc001" },
    { name: "a.cpp", folder: "./" },
  ]);
  assert.deepEqual(labels([jump("C:/a%20b/mod.rs", "C:\\a b\\mod.rs"), jump("C:/c/mod.rs", "C:\\c\\mod.rs")]), [
    { name: "mod.rs", folder: null },
    { name: "mod.rs", folder: null },
  ]);
});

// 押すたびに読み直し、中身が変わっていたら新しい中身にする（AC44-10）
test("開いているタブの中身が変わっていたら、入れ替える", () => {
  assert.equal(needsFreshText(null, "a"), true);
  assert.equal(needsFreshText("a", "a"), false);
  assert.equal(needsFreshText("a", "x\na"), true);
  assert.equal(needsFreshText("", ""), false);
});
