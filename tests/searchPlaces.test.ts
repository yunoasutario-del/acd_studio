// 検索の番号と、「ほかの探す場所」の出し方（src/sidebar/searchPlaces.ts。Phase 44。F34）のテスト。
// 動かし方は logLinks.test.ts と同じ（node --test。依存は足さない）
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addedNote,
  canSearch,
  createLoadOrder,
  dropOld,
  enabledKey,
  fileKey,
  groupKey,
  keepOld,
  keepsCollapsed,
  nextRun,
  placeNotes,
  reopen,
  showResult,
  whileSearching,
} from "../src/sidebar/searchPlaces.ts";
import type { PlaceResult } from "../src/ipc/search.ts";

// 番号は、検索の画面を作り直しても（フォルダの開き直し）、時計が戻っても、前より大きい（足す条件 a）
test("検索の番号は、いつも前より大きい", () => {
  const first = nextRun(1_000);
  assert.ok(first >= 1_000);
  const second = nextRun(1_000);
  assert.ok(second > first);
  assert.ok(nextRun(5) > second);
  assert.equal(nextRun(9_000), 9_000);
  assert.ok(Number.isSafeInteger(nextRun(Date.now())));
});

const places = [
  { id: 1, name: "lib", location: "~/lib", kind: "folder" as const, enabled: true, missing: false },
  { id: 4, name: "old", location: "~/x/old", kind: "folder" as const, enabled: true, missing: false },
  { id: 5, name: "old", location: "~/y/old", kind: "folder" as const, enabled: false, missing: false },
];

const result = (more: Partial<PlaceResult> = {}): PlaceResult => ({
  id: 1,
  status: "searched",
  files: [],
  total: 0,
  truncated: false,
  skipped: 0,
  cancelled: false,
  stopped: null,
  inWorkspace: false,
  inPlaces: [],
  allCovered: false,
  ...more,
});

// 場所の違う同じ名前のファイルを、別々にたためる（AC44-08）
test("たたむ印は、場所ごとに別になる", () => {
  const keys = [fileKey(null, "a.cpp"), fileKey(1, "a.cpp"), fileKey(2, "a.cpp"), fileKey(1, "2/a.cpp"), groupKey(1), groupKey(2)];
  assert.equal(new Set(keys).size, keys.length);
  // 開いているフォルダの中の紛らわしい名前とも重ならない
  assert.notEqual(fileKey(null, "1/a.cpp"), fileKey(1, "a.cpp"));
});

// フォルダを開いていなくても、入の場所があれば探す（AC44-13）。場所がなければ今と同じ（AC44-19）
test("探せるのは、フォルダを開いているか、入の場所があるとき", () => {
  assert.equal(canSearch(null, []), false);
  assert.equal(canSearch(null, [{ ...places[0], enabled: false }]), false);
  assert.equal(canSearch(null, places), true);
  assert.equal(canSearch("ws", []), true);
});

test("探す場所が変わったかは、入の場所だけで決まる", () => {
  assert.equal(enabledKey([]), "");
  assert.equal(enabledKey(places), "1,4");
  assert.equal(enabledKey(places.slice(0, 2)), "1,4");
  assert.notEqual(enabledKey(places.slice(0, 1)), enabledKey(places));
});

test("場所の結果の文：見つからない・開けない・0 件", () => {
  assert.deepEqual(placeNotes(result(), places), ["見つかりませんでした"]);
  assert.deepEqual(placeNotes(result({ status: "missing" }), places), ["この場所が見つかりません"]);
  assert.deepEqual(placeNotes(result({ status: "unreadable" }), places), ["この場所を開けません"]);
  assert.deepEqual(placeNotes(result({ total: 3 }), places), []);
});

// 探していない場所を 0 件に見せない（足す条件 b）
test("場所の結果の文：上限に達したので探していない", () => {
  assert.deepEqual(placeNotes(result({ status: "notSearched" }), places), [
    "当たりが上限（2,000 件）に達したので、探していません",
  ]);
  assert.deepEqual(placeNotes(result({ total: 9, truncated: true }), places), [
    "当たりが全部で 2,000 件に達したので、途中で止めました（条件を絞ってください）",
  ]);
});

// 重なって出さなかったわけ（足す条件 d）
test("場所の結果の文：ほかに出ている", () => {
  assert.deepEqual(placeNotes(result({ inWorkspace: true, allCovered: true }), places), [
    "この場所の中身は、全部「開いているフォルダ」に入っています。当たりは、そちらに出ます",
  ]);
  // 同じ名前の場所が 2 つあるときは、場所で見分ける
  assert.deepEqual(placeNotes(result({ inPlaces: [4, 1], allCovered: true }), places), [
    "この場所の中身は、全部「~/x/old」「lib」に入っています。当たりは、そちらに出ます",
  ]);
  assert.deepEqual(placeNotes(result({ inWorkspace: true, inPlaces: [1] }), places), [
    "見つかりませんでした",
    "「開いているフォルダ」「lib」と重なる所の当たりは、そちらに出ます",
  ]);
  assert.deepEqual(placeNotes(result({ total: 1, inPlaces: [1] }), places), [
    "「lib」と重なる所の当たりは、そちらに出ます",
  ]);
});

test("場所の結果の文：途中で止めた・読まなかった", () => {
  assert.deepEqual(placeNotes(result({ total: 2, stopped: 3808 }), places), [
    "大きいので、3,808 個まで見て止めました。中のフォルダを選び直してください（もう一度探すと、もっと先まで見られることがあります）",
  ]);
  assert.deepEqual(placeNotes(result({ stopped: 20000 }), places), [
    "見た所では、見つかりませんでした",
    "大きいので、20,000 個まで見て止めました。中のフォルダを選び直してください",
  ]);
  assert.deepEqual(placeNotes(result({ total: 2, skipped: 4 }), places), [
    "読まなかったファイル：4（1 MB より大きい・文字のファイルでないなど）",
  ]);
});

test("足したときの知らせ", () => {
  const added = (more: object) => ({ places, notice: null, added: 0, already: [], failed: [], ...more });
  assert.equal(addedNote(added({ added: 2 })), null);
  assert.equal(addedNote(added({ added: 1, already: ["lib"] })), "もう一覧にあります：lib");
  assert.equal(
    addedNote(added({ already: ["lib", "a"], failed: ["b"] })),
    "もう一覧にあります：lib、a。足せませんでした：b",
  );
});

// 一覧の読み直しを待つ間に、入切・足す・外すで一覧が変わったら、あとから届いた古い一覧を使わない
test("古い読み直しの結果は使わない", () => {
  const order = createLoadOrder();
  // 変わっていなければ使う
  const first = order.start();
  assert.ok(order.isLatest(first));
  // 待つ間に一覧が変わった
  const second = order.start();
  order.changed();
  assert.ok(!order.isLatest(second));
  // 変わったあとに始めた読み直しは使う
  const third = order.start();
  assert.ok(order.isLatest(third));
  // 読み直しが 2 つ重なったら、あとから始めた方だけを使う
  const fourth = order.start();
  assert.ok(!order.isLatest(third));
  assert.ok(order.isLatest(fourth));
});

// 探し直しても、前の結果を消さずに残し、新しい結果が来た場所から入れ替える（CP3 で見つかった、結果の揺れ）
test("探し直しの間は、前の結果を残して、来た場所から入れ替える", () => {
  const both = [places[0], { ...places[1] }];
  let shown = showResult([], result({ id: 1, total: 3 }), ["a"]);
  shown = showResult(shown, result({ id: 4, total: 5 }), ["b"]);
  assert.deepEqual(
    shown.map((each) => [each.result.id, each.result.total, each.notes, each.old]),
    [
      [1, 3, ["a"], false],
      [4, 5, ["b"], false],
    ],
  );
  // 新しい検索の始め：どちらも残り、前の結果の印が付く
  shown = keepOld(shown, both);
  assert.deepEqual(
    shown.map((each) => [each.result.id, each.result.total, each.notes, each.old]),
    [
      [1, 3, ["a"], true],
      [4, 5, ["b"], true],
    ],
  );
  // 1 つ目だけ来た：そこだけ入れ替わり、増えない
  shown = showResult(shown, result({ id: 1, total: 7 }), []);
  assert.deepEqual(
    shown.map((each) => [each.result.id, each.result.total, each.old]).sort(),
    [
      [1, 7, false],
      [4, 5, true],
    ],
  );
  // 次の検索が途中で始まっても、残っているものは全部「前の結果」になる
  assert.ok(keepOld(shown, both).every((each) => each.old));
});

test("外した場所・切にした場所の結果は残さない", () => {
  const shown = [1, 4, 9].reduce(
    (current, id) => showResult(current, result({ id }), []),
    [] as ReturnType<typeof showResult>,
  );
  // 9 は一覧にない（外した）。4 は切にした
  const now = [places[0], { ...places[1], enabled: false }];
  assert.deepEqual(
    keepOld(shown, now).map((each) => each.result.id),
    [1],
  );
  assert.deepEqual(keepOld(shown, []), []);
});

test("場所の検索が途中で終わったら、入れ替わっていない結果を消す", () => {
  let shown = showResult(showResult([], result({ id: 1 }), []), result({ id: 4 }), []);
  shown = showResult(keepOld(shown, places), result({ id: 1, total: 2 }), []);
  assert.deepEqual(
    dropOld(shown).map((each) => [each.result.id, each.result.total]),
    [[1, 2]],
  );
});

// 場所がないときは、今までどおり、検索のたびに全部開く
test("たたんだ所は、同じ条件で探し直しただけなら、そのままにする", () => {
  const query = { pattern: "a", caseSensitive: false, wholeWord: false, regex: false };
  assert.ok(keepsCollapsed(query, { ...query }, places));
  assert.ok(!keepsCollapsed(query, { ...query, pattern: "b" }, places));
  assert.ok(!keepsCollapsed(query, { ...query, caseSensitive: true }, places));
  assert.ok(!keepsCollapsed(query, { ...query, wholeWord: true }, places));
  assert.ok(!keepsCollapsed(query, { ...query, regex: true }, places));
  assert.ok(!keepsCollapsed(null, query, places));
  assert.ok(!keepsCollapsed(query, query, []));
});

test("条件が変わったときは、結果が来た所だけを開く", () => {
  const collapsed = new Set([
    fileKey(null, "a.cpp"),
    fileKey(1, "a.cpp"),
    groupKey(1),
    fileKey(12, "a.cpp"),
    groupKey(12),
  ]);
  assert.deepEqual([...reopen(collapsed, null)], [fileKey(1, "a.cpp"), groupKey(1), fileKey(12, "a.cpp"), groupKey(12)]);
  assert.deepEqual([...reopen(collapsed, 1)], [fileKey(null, "a.cpp"), fileKey(12, "a.cpp"), groupKey(12)]);
  assert.equal(collapsed.size, 5);
});

// まとめの文を「探しています…」に入れ替えると、行の数が変わって下が動くので、場所があるときは前の文を残す
test("探している間の、開いているフォルダのまとめの文", () => {
  // 場所がない・全部切：今までどおり
  assert.equal(whileSearching("ws", true, []), "searching");
  assert.equal(whileSearching("ws", true, [{ ...places[0], enabled: false }]), "searching");
  assert.equal(whileSearching("ws", false, []), "searching");
  // 場所がある
  assert.equal(whileSearching("ws", true, places), "previous");
  assert.equal(whileSearching("ws", false, places), "searching");
  // フォルダを開いていない：場所の見出しに出るので、出さない
  assert.equal(whileSearching(null, false, places), "none");
});
