// 設定2（Phase 26。元の版の D-246）の保存の並べ方と、保存の結果のあとの動き（src/settings/settingsSave.ts）のテスト。
// 計画書 8 章の足す条件 a・b・c・d・e。AtCoder の ID は偽のものだけを使う。本当に待つことはしない（偽の時計）
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  afterSave,
  createAutoSaver,
  reloadNotice,
  sameValue,
  savePayload,
  settingsOpenTarget,
  type SettingsDraft,
  type Timers,
} from "../src/settings/settingsSave.ts";

// 偽の時計：set で覚え、fire で動かす
function fakeTimers() {
  let next = 1;
  const pending = new Map<number, () => void>();
  const timers: Timers = {
    set(fn) {
      const id = next++;
      pending.set(id, fn);
      return id;
    },
    clear(handle) {
      pending.delete(handle as number);
    },
  };
  return {
    timers,
    count: () => pending.size,
    fire() {
      const fns = [...pending.values()];
      pending.clear();
      for (const fn of fns) fn();
    },
  };
}

// 外から終わらせられる約束（save_settings の代わり）
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((ok, ng) => {
    resolve = ok;
    reject = ng;
  });
  return { promise, resolve, reject };
}

const tick = () => new Promise((resolve) => setImmediate(resolve));

function draft(overrides: Partial<SettingsDraft> = {}): SettingsDraft {
  return {
    bindings: [{ command: "run", key: "r", meta: false, ctrl: true, alt: false, shift: false }],
    appearance: {
      colors: {},
      indentRainbow: true,
      fullWidthSpace: true,
      errorLens: true,
      breadcrumbs: true,
      editorFontSize: 13,
      problemFontSize: 13,
      settingsUi: "editor",
    },
    submit: { testBeforeSubmit: true, confirmDialog: true },
    notify: { judge: false, contestStart: false },
    problem: { buttons: [], mainLoop: false, fillInput: false, language: "rust" },
    interpreter: "cpython",
    past: { user: "" },
    follow: { follow: [] },
    ...overrides,
  };
}

// 足す条件 a：保存は 1 つずつ。重なったら最後の値だけ
test("変えるのが止まってから送る。送っている間の変更は、終わってから最後の値だけを送る", async () => {
  const clock = fakeTimers();
  const sent: number[] = [];
  const replies: ReturnType<typeof deferred<string>>[] = [];
  const done: [number, string][] = [];
  const saver = createAutoSaver<number, string>({
    delay: 500,
    timers: clock.timers,
    send: (value) => {
      sent.push(value);
      const reply = deferred<string>();
      replies.push(reply);
      return reply.promise;
    },
    onDone: (value, result) => done.push([value, result.ok ? result.value : "error"]),
  });
  saver.change(1);
  saver.change(2);
  assert.deepEqual(sent, []); // まだ待っている
  assert.equal(clock.count(), 1); // 待ちは 1 つだけ（前の待ちは取り消す）
  clock.fire();
  assert.deepEqual(sent, [2]);
  assert.equal(saver.busy(), true);
  // 送っている間に 3・4・5 と変わる。終わるまで送らない
  saver.change(3);
  clock.fire();
  saver.change(4);
  clock.fire();
  saver.change(5);
  clock.fire();
  assert.deepEqual(sent, [2]);
  replies[0].resolve("saved");
  await tick();
  // 前のが終わってから、最後の値（5）だけを送る
  assert.deepEqual(sent, [2, 5]);
  replies[1].resolve("saved");
  await tick();
  assert.deepEqual(done, [
    [2, "saved"],
    [5, "saved"],
  ]);
  assert.equal(saver.busy(), false);
});

test("送るのに失敗しても、次の値は送れる（失敗は onDone に渡す）", async () => {
  const clock = fakeTimers();
  const results: string[] = [];
  let calls = 0;
  const saver = createAutoSaver<number, string>({
    delay: 500,
    timers: clock.timers,
    send: async () => {
      calls++;
      if (calls === 1) throw new Error("書けません");
      return "saved";
    },
    onDone: (_value, result) => results.push(result.ok ? result.value : String(result.error)),
  });
  saver.change(1);
  clock.fire();
  await tick();
  saver.change(2);
  clock.fire();
  await tick();
  assert.deepEqual(results, ["Error: 書けません", "saved"]);
});

// 足す条件 c：タブを閉じる・Ctrl+W・「設定1で開く」・設定1を開く前に、待っている保存を済ませる
test("flush：待っている保存をすぐ送り、送り終わるまで待つ。待っているものがなければすぐ終わる", async () => {
  const clock = fakeTimers();
  const sent: number[] = [];
  const reply = deferred<string>();
  const saver = createAutoSaver<number, string>({
    delay: 500,
    timers: clock.timers,
    send: (value) => {
      sent.push(value);
      return reply.promise;
    },
    onDone: () => {},
  });
  await saver.flush(); // 何もない
  assert.deepEqual(sent, []);
  saver.change(7);
  let flushed = false;
  const flushing = saver.flush().then(() => {
    flushed = true;
  });
  assert.deepEqual(sent, [7]); // 0.5 秒を待たずに送る
  assert.equal(clock.count(), 0);
  await tick();
  assert.equal(flushed, false); // 送り終わるまで待つ
  reply.resolve("saved");
  await flushing;
  assert.equal(flushed, true);
});

test("cancel：待っている値と、送っている間にたまった値を捨てる（送っているものは止めない）", async () => {
  const clock = fakeTimers();
  const sent: number[] = [];
  const reply = deferred<string>();
  const saver = createAutoSaver<number, string>({
    delay: 500,
    timers: clock.timers,
    send: (value) => {
      sent.push(value);
      return reply.promise;
    },
    onDone: () => {},
  });
  saver.change(1);
  clock.fire();
  saver.change(2);
  clock.fire(); // 2 は 1 が終わるのを待っている
  saver.change(3); // 3 は時計を待っている
  saver.cancel();
  assert.equal(clock.count(), 0);
  reply.resolve("saved");
  await tick();
  await tick();
  assert.deepEqual(sent, [1]);
});

test("saveNow：時計を待たずに送る（前の保存が終わっていれば）", async () => {
  const clock = fakeTimers();
  const sent: number[] = [];
  const saver = createAutoSaver<number, string>({
    delay: 500,
    timers: clock.timers,
    send: async (value) => {
      sent.push(value);
      return "saved";
    },
    onDone: () => {},
  });
  saver.change(1);
  saver.saveNow(2);
  assert.equal(clock.count(), 0);
  await tick();
  assert.deepEqual(sent, [2]);
});

// 足す条件 b：形の違う ID の打ちかけは送らない（atcoderProblems を省く）
test("形の違う AtCoder の ID は送らない。正しい形と空は送る（偽の ID）", () => {
  assert.deepEqual(savePayload(draft({ past: { user: "fake_user1" } })).atcoderProblems, { user: "fake_user1" });
  assert.deepEqual(savePayload(draft({ past: { user: "" } })).atcoderProblems, { user: "" });
  for (const bad of ["fake-user", "fake_user_too_long_x", "fake user", 'fake"1']) {
    const payload = savePayload(draft({ past: { user: bad } }));
    assert.equal(payload.atcoderProblems, undefined, bad);
    assert.ok(!("atcoderProblems" in payload) || payload.atcoderProblems === undefined);
  }
  // ほかの値はそのまま送る
  const payload = savePayload(draft({ past: { user: "fake-user" } }));
  assert.equal(payload.appearance.settingsUi, "editor");
  assert.equal(payload.interpreter, "cpython");
});

// 足す条件 e：保存の結果のあと
test("保存できた：App に覚えさせる値。形の違う ID は、ファイルの値のまま", () => {
  const saved = draft({ past: { user: "fake_old" } });
  const sent = draft({ past: { user: "fake_new" }, notify: { judge: true, contestStart: false } });
  const result = afterSave({ ok: true, value: "saved" }, sent, sent, saved);
  assert.equal(result.kind, "saved");
  assert.ok(result.kind === "saved" && result.applied.past.user === "fake_new");
  assert.ok(result.kind === "saved" && result.applied.notify.judge);
  const typing = draft({ past: { user: "fake-new" } });
  const kept = afterSave({ ok: true, value: "saved" }, typing, typing, saved);
  assert.ok(kept.kind === "saved" && kept.applied.past.user === "fake_old");
});

// Phase 31（決めたこと 11）：追跡するユーザーも、形の違う ID・31 人以上の打ちかけは送らない（standings を省く）
test("追跡するユーザー：形の正しいものだけ送り、大文字と小文字だけが違うものは 1 つにする（偽の ID）", () => {
  assert.deepEqual(savePayload(draft({ follow: { follow: ["fake_a", "fake_b", "FAKE_a"] } })).standings, {
    follow: ["fake_a", "fake_b"],
  });
  assert.deepEqual(savePayload(draft()).standings, { follow: [] });
  const many = Array.from({ length: 31 }, (_, i) => `fake_${i}`);
  for (const bad of [["fake_a", "fake-b"], ["fake user"], many]) {
    const payload = savePayload(draft({ follow: { follow: bad } }));
    assert.equal(payload.standings, undefined, bad.join(","));
    // ほかの値はそのまま送る
    assert.equal(payload.interpreter, "cpython");
  }
  // 保存できた：形の正しいものは 1 つにしたものを覚え、形の違うものはファイルの値のまま
  const saved = draft({ follow: { follow: ["fake_old"] } });
  const sent = draft({ follow: { follow: ["fake_a", "FAKE_A", "fake_b"] } });
  const result = afterSave({ ok: true, value: "saved" }, sent, sent, saved);
  assert.ok(result.kind === "saved");
  assert.deepEqual(result.applied.follow, { follow: ["fake_a", "fake_b"] });
  const typing = draft({ follow: { follow: ["fake-a"] } });
  const kept = afterSave({ ok: true, value: "saved" }, typing, typing, saved);
  assert.ok(kept.kind === "saved");
  assert.deepEqual(kept.applied.follow, { follow: ["fake_old"] });
});

test("OS の確認でキャンセル：チェックを戻し、ほかの変更があればもう一度保存する（決めたこと 5）", () => {
  const saved = draft();
  // 確認を外し、文字の大きさも変えた
  const sent = draft({
    submit: { testBeforeSubmit: true, confirmDialog: false },
    appearance: { ...draft().appearance, editorFontSize: 18 },
  });
  // 送っている間に、さらに問題文の文字も変えた
  const latest = { ...sent, appearance: { ...sent.appearance, problemFontSize: 20 } };
  const result = afterSave({ ok: true, value: "cancelled" }, sent, latest, saved);
  assert.equal(result.kind, "cancelled");
  if (result.kind !== "cancelled") return;
  assert.equal(result.draft.submit.confirmDialog, true);
  assert.equal(result.draft.appearance.editorFontSize, 18);
  assert.equal(result.draft.appearance.problemFontSize, 20);
  assert.equal(result.resave, true);
  assert.match(result.notice, /提出の確認のダイアログを出す/);
  // 確認を外しただけなら、もう一度保存しない
  const only = draft({ submit: { testBeforeSubmit: true, confirmDialog: false } });
  const back = afterSave({ ok: true, value: "cancelled" }, only, only, saved);
  assert.ok(back.kind === "cancelled" && !back.resave);
});

test("同じ値か：オブジェクトの項目の順に依らず、配列の順と中身は比べる", () => {
  assert.equal(sameValue({ a: 1, b: { c: [1, 2] } }, { b: { c: [1, 2] }, a: 1 }), true);
  assert.equal(sameValue({ a: [1, 2] }, { a: [2, 1] }), false);
  assert.equal(sameValue({ a: 1 }, { a: 1, b: 2 }), false);
  assert.equal(sameValue({ a: 1, b: undefined }, { a: 1 }), true);
  assert.equal(sameValue([], {}), false);
  assert.equal(sameValue(draft(), draft()), true);
});

test("外で変わっていた：待っている変更は捨てて読み直し、知らせを出す（決めたこと 6）", () => {
  const result = afterSave({ ok: true, value: "changedOutside" }, draft(), draft(), draft());
  assert.equal(result.kind, "reload");
  assert.ok(result.kind === "reload" && /外で変わった/.test(result.notice));
});

test("書けなかった：理由を出し、画面の値はそのまま（ID は文に入れない）", () => {
  const result = afterSave({ ok: false, error: "settings.json を読めません" }, draft(), draft(), draft());
  assert.deepEqual(result, { kind: "error", notice: "settings.json を読めません" });
});

// 足す条件 d：もう一方の画面が保存したら、読み直す（自分の保存では読み直さない）
test("読み直しの知らせ：自分の保存では読み直さず、外・もう一方の画面のときは読み直す", () => {
  assert.equal(reloadNotice("editor", "editor"), null);
  assert.equal(reloadNotice("dialog", "dialog"), null);
  assert.match(reloadNotice("dialog", "editor") ?? "", /設定1/);
  assert.match(reloadNotice("editor", "dialog") ?? "", /設定2/);
  assert.match(reloadNotice("outside", "editor") ?? "", /外で変わった/);
  assert.match(reloadNotice("outside", "dialog") ?? "", /外で変わった/);
});

// AC26-01：設定の画面の形で、開く先が変わる
test("開く先：editor なら中央のタブ、dialog なら設定1", () => {
  assert.equal(settingsOpenTarget("editor"), "tab");
  assert.equal(settingsOpenTarget("dialog"), "dialog");
});
