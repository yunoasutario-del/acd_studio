// 設定の画面（Phase 8 作業 6b。D-159）。キー・色・表示（入切と文字の大きさ）・提出（Phase 9 作業 2。D-162）・
// Python の処理系（Phase 19 作業 3。D-221）を変え、
// 「保存」で settings.json に書く。「スニペット」（Phase 13 作業 2。D-187）・「テンプレート」（Phase 13 作業 3。D-188）は
// 一覧とボタンだけで、保存とは関係しない。
// Phase 26（元の版の D-246）から、画面に出す名前は「設定1」（中央のタブの VS Code 風の画面は「設定2」。SettingsEditor.tsx）。
// 部品は settingsParts.tsx に出して、設定2と使い回す
//
// - 色・表示は、変えるとすぐに画面に出す（試し見）。「キャンセル」・Esc で、開く前の見た目に戻す
// - キーは「変更」を押してから押したキーを割り当てる。ぶつかるキー・修飾キーのないキー・決まったキーは断る
// - 画面を開いている間に settings.json が外で変わったら（App が読み直したら resetSeq が進む）、中身を読み直して知らせる
import { useEffect, useState } from "react";
import { applyAppearance } from "../appearance";
import {
  LANGUAGES,
  PROBLEM_BUTTONS,
  type Appearance,
  type FollowSettings,
  type Interpreter,
  type NotifySettings,
  type PastSettings,
  type ProblemSettings,
  type PythonSettings,
  type SettingsUi,
  type SubmitSettings,
} from "../ipc/state";
import type { Language } from "../ipc/workspace";
import { saveSettings } from "../ipc/state";
import { bindingFromEvent, setKeyBindings, type Command } from "../keybindings";
import { remeasureEditor } from "../editor/Editor";
import { IS_WINDOWS } from "../panels/logLinks";
import { notifyNote, SETTINGS_SECTIONS, willTestNotify, type Section } from "./notifySettings";
import { validAtcoderUser } from "../past/pastUser";
import { distinctUsers, followLines, followProblem, followText, MAX_FOLLOW } from "../follow/followUsers";
import {
  bindingsOf,
  ColorsSection,
  currentAssigned,
  KeysSection,
  MAX_FONT_SIZE,
  MIN_FONT_SIZE,
  PythonSection,
  refusal,
  SETTINGS_UI_CHOICES,
  SizeField,
  SnippetsSection,
  TemplatesSection,
  toggleProblemButton,
  withColor,
  type Assigned,
  type Keys,
  type SnippetsViews,
} from "./settingsParts";

import { reloadNotice, type SettingsChangeSource } from "./settingsSave";

export type { SnippetsViews } from "./settingsParts";

type Props = {
  // 今使っている見た目（開いたとき・キャンセルしたときに戻すもの）
  appearance: Appearance;
  // 今使っている提出の設定（D-162）
  submit: SubmitSettings;
  // 今の通知の設定（Phase 22）
  notify: NotifySettings;
  // 今の過去問の設定（Phase 24。AC 状況に使う AtCoder の ID）
  past: PastSettings;
  // 今の追跡するユーザー（Phase 31）
  follow: FollowSettings;
  // 今使っている問題文の欄の設定（D-196・D-197）
  problem: ProblemSettings;
  // 今の Python の設定（D-221）。画面で変えるのは処理系だけ
  python: PythonSettings;
  // App が settings.json を読み直した・設定2が保存したら進む。進んだら、中身を読み直す（自分の保存では読み直さない。Phase 26 の足す条件 d）
  reset: { seq: number; source: SettingsChangeSource };
  onClose: () => void;
  // 「設定2で開く」（Phase 26）：今の変更と settingsUi = editor を保存して閉じたあと、App が設定のタブを開く
  onOpenEditor: () => void;
  // 保存できた。App は見た目と提出の設定を覚える
  onSaved: (
    appearance: Appearance,
    submit: SubmitSettings,
    notify: NotifySettings,
    problem: ProblemSettings,
    interpreter: Interpreter,
    past: PastSettings,
    follow: FollowSettings,
  ) => void;
  // 外で変わっていて保存できなかった。App が読み直す（resetSeq が進む）
  onReload: () => Promise<void>;
  onOpenJson: () => void;
  // 言語ごとの、今読めているスニペットと、ファイルを読めなかったときの理由（D-187・D-213）
  snippets: SnippetsViews;
  onOpenSnippets: (language: Language) => Promise<void>;
  // 取り込んで読み直す。出す知らせを返す（キャンセルなら null）
  onImportSnippets: (language: Language) => Promise<string | null>;
};

function SettingsDialog({
  appearance,
  submit,
  notify,
  past,
  follow,
  problem,
  python,
  reset,
  onClose,
  onOpenEditor,
  onSaved,
  onReload,
  onOpenJson,
  snippets,
  onOpenSnippets,
  onImportSnippets,
}: Props) {
  const [section, setSection] = useState<Section>("keys");
  const [assigned, setAssigned] = useState<Assigned>(currentAssigned);
  const [draft, setDraft] = useState<Appearance>(appearance);
  const [submitDraft, setSubmitDraft] = useState<SubmitSettings>(submit);
  const [notifyDraft, setNotifyDraft] = useState<NotifySettings>(notify);
  const [pastDraft, setPastDraft] = useState<PastSettings>(past);
  // 追跡するユーザーの欄の文字（1 行に 1 人。打ちかけの空の行も残す）
  const [followDraft, setFollowDraft] = useState(followText(follow.follow));
  const [problemDraft, setProblemDraft] = useState<ProblemSettings>(problem);
  const [interpreterDraft, setInterpreterDraft] = useState<Interpreter>(python.interpreter);
  const [capturing, setCapturing] = useState<Command | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [firstSeq] = useState(reset.seq);

  // 外で変わって読み直した・設定2が保存したら、画面の中身も読み直す
  useEffect(() => {
    if (reset.seq === firstSeq) {
      return;
    }
    const message = reloadNotice(reset.source, "dialog");
    if (message === null) {
      return;
    }
    setAssigned(currentAssigned());
    setDraft(appearance);
    setSubmitDraft(submit);
    setNotifyDraft(notify);
    setPastDraft(past);
    setFollowDraft(followText(follow.follow));
    setProblemDraft(problem);
    setInterpreterDraft(python.interpreter);
    setCapturing(null);
    setNotice(message);
  }, [reset.seq]);

  // 試し見
  useEffect(() => {
    applyAppearance(draft);
    remeasureEditor();
  }, [draft]);

  function cancel() {
    applyAppearance(appearance);
    remeasureEditor();
    onClose();
  }

  // キーの受け取り（「変更」を押したあと）。アプリのキー割り当てより先に受け取り、ほかへ渡さない。
  // 受け取っていないときの Esc は、キャンセル
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (capturing === null) {
        if (event.key === "Escape") {
          event.preventDefault();
          cancel();
        }
        return;
      }
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.repeat) {
        return;
      }
      if (event.key === "Escape" && !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) {
        setCapturing(null);
        setNotice(null);
        return;
      }
      const keys = bindingFromEvent(event);
      if (!keys) {
        return;
      }
      const reason = refusal(keys, capturing, assigned);
      if (reason) {
        setNotice(reason);
        return;
      }
      setAssigned((current) => ({ ...current, [capturing]: keys }));
      setCapturing(null);
      setNotice(null);
    }
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [capturing, assigned, appearance]);

  function setKeys(command: Command, keys: Keys | null) {
    if (keys) {
      const reason = refusal(keys, command, assigned);
      if (reason) {
        setNotice(reason);
        return;
      }
    }
    setAssigned((current) => ({ ...current, [command]: keys }));
    setNotice(null);
  }

  function setColor(name: string, value: string | null) {
    setDraft((current) => ({ ...current, colors: withColor(current.colors, name, value) }));
  }

  function setFontSize(which: "editorFontSize" | "problemFontSize", size: number) {
    if (!Number.isInteger(size)) {
      return;
    }
    const clamped = Math.min(Math.max(size, MIN_FONT_SIZE), MAX_FONT_SIZE);
    setDraft((current) => ({ ...current, [which]: clamped }));
  }

  // 保存する。toEditor なら settingsUi = editor にして保存し、閉じたあと設定2を開く（「設定2で開く」。決めたこと 3）
  async function save(toEditor = false) {
    const bindings = bindingsOf(assigned);
    const appearanceToSave: Appearance = toEditor ? { ...draft, settingsUi: "editor" } : draft;
    // 形の違う ID は保存しない（文に値を入れない。Rust 側でも確かめる）
    if (!validAtcoderUser(pastDraft.user)) {
      setSection("past");
      setNotice("「過去問」の AtCoder の ID は、英数字と _ で、16 文字までにしてください（空なら、ログインしているアカウントの ID を使います）");
      return;
    }
    // 追跡するユーザー：形の違う ID・31 人以上なら保存しない（Phase 31 の決めたこと 11。Rust 側でも確かめる）
    const followUsers = followLines(followDraft);
    const followRefusal = followProblem(followUsers);
    if (followRefusal !== null) {
      setSection("follow");
      setNotice(`「追跡」：${followRefusal}`);
      return;
    }
    const followToSave: FollowSettings = { follow: distinctUsers(followUsers) };
    setSaving(true);
    try {
      const outcome = await saveSettings(
        bindings,
        appearanceToSave,
        submitDraft,
        notifyDraft,
        problemDraft,
        interpreterDraft,
        pastDraft,
        followToSave,
      );
      if (outcome === "changedOutside") {
        await onReload();
        return;
      }
      if (outcome === "cancelled") {
        setNotice("確認のダイアログを省く設定にしなかったので、保存しませんでした");
        return;
      }
      setKeyBindings(bindings);
      onSaved(appearanceToSave, submitDraft, notifyDraft, problemDraft, interpreterDraft, pastDraft, followToSave);
      onClose();
      if (toEditor) {
        onOpenEditor();
      }
    } catch (e) {
      setNotice(String(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="settings-backdrop">
      <div className="settings-dialog" role="dialog" aria-modal="true" aria-label="設定">
        <div className="settings-head">
          <div className="settings-tabs" role="tablist">
            {SETTINGS_SECTIONS.map(([id, label]) => (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={section === id}
                className={`settings-tab ${section === id ? "selected" : ""}`}
                onClick={() => setSection(id)}
              >
                {label}
              </button>
            ))}
          </div>
          <div className="settings-head-links">
            <button type="button" className="settings-link" onClick={onOpenJson}>
              JSON で開く
            </button>
            <button
              type="button"
              className="settings-link"
              title="今の変更を保存して、設定を中央の「設定」のタブ（設定2）で開くようにします"
              disabled={saving || capturing !== null}
              onClick={() => void save(true)}
            >
              設定2で開く
            </button>
          </div>
        </div>
        <div className="settings-body">
          {section === "keys" && (
            <KeysSection
              assigned={assigned}
              capturing={capturing}
              onCapture={(command) => {
                setCapturing(command);
                setNotice(null);
              }}
              onSet={setKeys}
            />
          )}
          {section === "colors" && <ColorsSection colors={draft.colors} onSet={setColor} />}
          {section === "problem" && <ProblemSection draft={problemDraft} onChange={setProblemDraft} />}
          {section === "submit" && (
            <SubmitSection
              draft={submitDraft}
              onToggle={(which, on) => setSubmitDraft((current) => ({ ...current, [which]: on }))}
            />
          )}
          {section === "notify" && (
            <NotifySection
              draft={notifyDraft}
              testOnSave={willTestNotify(notify, notifyDraft)}
              onToggle={(which, on) => setNotifyDraft((current) => ({ ...current, [which]: on }))}
            />
          )}
          {section === "past" && (
            <PastSection draft={pastDraft} onChange={(user) => setPastDraft({ user })} />
          )}
          {section === "follow" && <FollowSection text={followDraft} onChange={setFollowDraft} />}
          {section === "snippets" && (
            <div className="settings-view">
              <p className="settings-note">
                アプリのフォルダの言語ごとのファイルに、VS Code と同じ書き方で書きます。その言語のファイル（Rust は .rs、C++ は
                .cpp・.hpp・.h など、Python は .py）で、呼び出す文字を打つと補完に出ます。書き換えたら、IDE の窓に戻ると読み直します。「VS
                Code から取り込む」は、VS Code のその言語のスニペット（rust.json・cpp.json・python.json）を写します（今のファイルは退避します）。
              </p>
              {LANGUAGES.map(({ value: language, label }) => (
                <SnippetsSection
                  key={language}
                  language={language}
                  label={label}
                  snippets={snippets[language]}
                  onOpen={() => onOpenSnippets(language).catch((e) => setNotice(String(e)))}
                  onImport={async () => {
                    setNotice(null);
                    try {
                      setNotice(await onImportSnippets(language));
                    } catch (e) {
                      setNotice(String(e));
                    }
                  }}
                />
              ))}
            </div>
          )}
          {section === "python" && (
            <PythonSection python={python} interpreter={interpreterDraft} onChange={setInterpreterDraft} />
          )}
          {section === "templates" && <TemplatesSection onError={setNotice} />}
          {section === "view" && (
            <ViewSection
              draft={draft}
              onToggle={(which, on) => setDraft((current) => ({ ...current, [which]: on }))}
              onFontSize={setFontSize}
              onSettingsUi={(ui) => setDraft((current) => ({ ...current, settingsUi: ui }))}
            />
          )}
        </div>
        <div className="settings-foot">
          <div className="settings-notice" role="status">
            {notice}
          </div>
          <button type="button" className="settings-button" onClick={cancel} disabled={saving}>
            キャンセル
          </button>
          <button
            type="button"
            className="settings-button primary"
            onClick={() => void save()}
            disabled={saving || capturing !== null}
          >
            保存
          </button>
        </div>
      </div>
    </div>
  );
}

function ViewSection({
  draft,
  onToggle,
  onFontSize,
  onSettingsUi,
}: {
  draft: Appearance;
  onToggle: (which: "indentRainbow" | "fullWidthSpace" | "errorLens" | "breadcrumbs", on: boolean) => void;
  onFontSize: (which: "editorFontSize" | "problemFontSize", size: number) => void;
  onSettingsUi: (ui: SettingsUi) => void;
}) {
  const sizes = [
    ["editorFontSize", "エディタの文字の大きさ"],
    ["problemFontSize", "問題文の文字の大きさ"],
  ] as const;
  return (
    <div className="settings-view">
      <label className="settings-check">
        <input
          type="checkbox"
          checked={draft.indentRainbow}
          onChange={(event) => onToggle("indentRainbow", event.target.checked)}
        />
        インデントの段に色を付ける
      </label>
      <label className="settings-check">
        <input
          type="checkbox"
          checked={draft.fullWidthSpace}
          onChange={(event) => onToggle("fullWidthSpace", event.target.checked)}
        />
        全角スペースを目立たせる
      </label>
      <label className="settings-check">
        <input
          type="checkbox"
          checked={draft.errorLens}
          onChange={(event) => onToggle("errorLens", event.target.checked)}
        />
        診断のある行に色とメッセージを出す
      </label>
      <label className="settings-check">
        <input
          type="checkbox"
          checked={draft.breadcrumbs}
          onChange={(event) => onToggle("breadcrumbs", event.target.checked)}
        />
        エディタの上にパンくずリスト（ファイルの場所）を出す
      </label>
      {sizes.map(([which, label]) => (
        <SizeField key={which} label={label} size={draft[which]} onChange={(size) => onFontSize(which, size)} />
      ))}
      <label className="settings-check">
        設定の画面
        <select
          className="settings-select"
          value={draft.settingsUi}
          onChange={(event) => onSettingsUi(event.target.value as SettingsUi)}
        >
          {SETTINGS_UI_CHOICES.map(({ value, label }) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </label>
      <p className="settings-note">保存したあと、次に設定を開くときから効きます。</p>
    </div>
  );
}

// 提出の設定（D-162）。確認のダイアログを省くのは、Rust 側がサンプルテストの合格を確かめたときだけ
function SubmitSection({
  draft,
  onToggle,
}: {
  draft: SubmitSettings;
  onToggle: (which: "testBeforeSubmit" | "confirmDialog", on: boolean) => void;
}) {
  return (
    <div className="settings-view">
      <label className="settings-check">
        <input
          type="checkbox"
          checked={draft.testBeforeSubmit}
          onChange={(event) => onToggle("testBeforeSubmit", event.target.checked)}
        />
        提出の前にサンプルテストを動かし、すべて AC でなければ提出しない
      </label>
      <label className="settings-check">
        <input
          type="checkbox"
          checked={draft.confirmDialog}
          onChange={(event) => onToggle("confirmDialog", event.target.checked)}
        />
        提出の確認のダイアログを出す
      </label>
      <p className="settings-note">
        確認のダイアログを出さないようにしても、省くのは、今のソースのサンプルテストがすべて AC で、提出の前の検査の注意がないときだけです。
        サンプルがない問題・目視確認のケースがある問題・注意があるときは、今までどおり確認します。出さないようにして保存するときは、OS
        の確認が出ます。
      </p>
    </div>
  );
}

// 通知（Phase 22。元の版の D-239）。出すのは Rust 側（notify.rs）。オフからオンにして保存したら、Rust 側がテストの通知を出す
function NotifySection({
  draft,
  testOnSave,
  onToggle,
}: {
  draft: NotifySettings;
  testOnSave: boolean;
  onToggle: (which: "judge" | "contestStart", on: boolean) => void;
}) {
  return (
    <div className="settings-view">
      <label className="settings-check">
        <input type="checkbox" checked={draft.judge} onChange={(event) => onToggle("judge", event.target.checked)} />
        IDE から提出したものの判定が決まったら知らせる
      </label>
      <label className="settings-check">
        <input
          type="checkbox"
          checked={draft.contestStart}
          onChange={(event) => onToggle("contestStart", event.target.checked)}
        />
        ツールバーに残り時間を出しているコンテストが始まったら知らせる（1 回だけ）
      </label>
      <p className="settings-note">{notifyNote(IS_WINDOWS)}</p>
      {testOnSave && <p className="settings-note">保存すると、テストの通知を 1 回出します。</p>}
    </div>
  );
}

// 過去問（Phase 24。元の版の D-241）：AC 状況に使う AtCoder の ID。空なら、ログインしているアカウントの ID を使う。
// ID は、過去問の表を開いたとき・「更新」を押したときだけ、AtCoder Problems（非公式のサービス）に送る
function PastSection({ draft, onChange }: { draft: PastSettings; onChange: (user: string) => void }) {
  const valid = validAtcoderUser(draft.user);
  return (
    <div className="settings-view">
      <label className="settings-check">
        AtCoder の ID
        <input
          className="settings-text"
          type="text"
          value={draft.user}
          maxLength={32}
          autoComplete="off"
          spellCheck={false}
          aria-invalid={!valid}
          onChange={(event) => onChange(event.target.value)}
        />
      </label>
      {!valid && <p className="settings-note settings-error">英数字と _ で、16 文字までにしてください。</p>}
      <p className="settings-note">
        過去問の表の AC 状況に使います。空なら、ログインしているアカウントの ID を使います（ログインしていなければ、AC
        状況は出さず、難易度だけを出します）。ID は、過去問の表を開いたときと「更新」を押したときだけ、AtCoder
        Problems（kenkoooo.com。非公式のサービス）に送ります。表には ID を出しません。
      </p>
    </div>
  );
}

// 追跡（Phase 31。元の版の D-253）：右下の「追跡」の表に並べるユーザーの ID。1 行に 1 人、30 人まで。
// ID は、順位表を読むときに、表から行を選ぶのに使うだけ（AtCoder Problems などには送らない）
function FollowSection({ text, onChange }: { text: string; onChange: (text: string) => void }) {
  const problem = followProblem(followLines(text));
  return (
    <div className="settings-view">
      <label className="settings-check settings-column">
        追跡するユーザーの AtCoder の ID（1 行に 1 人）
        <textarea
          className="settings-text settings-follow"
          value={text}
          rows={8}
          autoComplete="off"
          spellCheck={false}
          aria-invalid={problem !== null}
          onChange={(event) => onChange(event.target.value)}
        />
      </label>
      {problem && <p className="settings-note settings-error">{problem}</p>}
      <p className="settings-note">
        右下の「追跡」の表に、自分と並べて出します（{MAX_FOLLOW} 人まで。英数字と _ で、16
        文字まで。大文字と小文字だけが違うものは 1 人にまとめます）。順位表は、「追跡」の「更新」と、サイドバーの「コンテスト」で読んだときだけ読みます。
      </p>
    </div>
  );
}

// 問題文の欄（Phase 15 作業 3。D-196・D-197）：見出しの行に出すボタンと、main() に for まで書くか
function ProblemSection({
  draft,
  onChange,
}: {
  draft: ProblemSettings;
  onChange: (next: ProblemSettings) => void;
}) {
  function toggleButton(name: string, on: boolean) {
    onChange({ ...draft, buttons: toggleProblemButton(draft.buttons, name, on) });
  }
  return (
    <div className="settings-view">
      <p className="settings-note">問題文の欄の見出しの行に出すボタン（出さないものは「…」の一覧に入ります）</p>
      {PROBLEM_BUTTONS.map(({ name, label }) => (
        <label key={name} className="settings-check">
          <input
            type="checkbox"
            checked={draft.buttons.includes(name)}
            onChange={(event) => toggleButton(name, event.target.checked)}
          />
          {label}
        </label>
      ))}
      <p className="settings-note">
        「この問題を作る」は、選択欄で選んだ問題のときだけ出ます。すべてを見出しの行に出すと、「…」は出ません。
      </p>
      <label className="settings-check">
        問題を作るときの言語
        <select
          className="settings-select"
          value={draft.language}
          onChange={(event) => onChange({ ...draft, language: event.target.value as Language })}
        >
          {LANGUAGES.map(({ value, label }) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </label>
      <p className="settings-note">
        「コンテストを作る」「この問題を作る」は、この言語で作ります。
      </p>
      <label className="settings-check">
        <input
          type="checkbox"
          checked={draft.fillInput}
          onChange={(event) => onChange({ ...draft, fillInput: event.target.checked })}
        />
        問題を作るときに input! を入れておく（C++・Python は入力のコード）
      </label>
      <p className="settings-note">
        「コンテストを作る」「この問題を作る」で main.rs を書くときに、テンプレートの solve() の input!
        を、問題文から作ったものにしておきます（テストケースが複数なら、下の設定に従います）。すでにある main.rs は変えません。
        C++ では main.cpp の、Python では main.py の solve()（なければ main()）に、目印のコメントで囲んで入れます。
      </p>
      <label className="settings-check">
        <input
          type="checkbox"
          checked={draft.mainLoop}
          onChange={(event) => onChange({ ...draft, mainLoop: event.target.checked })}
        />
        テストケースが複数のとき、main() に for も書く
      </label>
      <p className="settings-note">
        「solve() の input! を置き換える」で、main() の input! を t: usize にし（なければ先頭に入れ）、main() の中の solve();
        を for _ in 0..t {"{"} solve(); {"}"} にします。すでに for の中で呼んでいれば、そのままにします。C++ では、main() に T
        を読むコードを入れ、solve(); を for (int i = 0; i &lt; T; i++) solve(); にします。Python では、main() に T
        を読むコードを入れ、solve() を for _ in range(T): の中にします。
      </p>
    </div>
  );
}

export default SettingsDialog;
