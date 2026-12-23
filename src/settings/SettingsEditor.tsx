// 設定2：中央の「設定」のタブに開く、VS Code 風の設定の画面（Phase 26。元の版の D-246。docs/windows-features-plan.md 8 章）。
// 上に「設定の検索」、左に分類の木、右に分類の見出しと項目（太字の名前・説明・部品）。部品は settingsParts.tsx を設定1と使い回す。
//
// - 変えたらすぐ保存する（「保存」「キャンセル」はない）。色・表示はすぐ画面に出し、settings.json には止まってから 0.5 秒で書く。
//   文字（AtCoder の ID）・数（文字の大きさ）の欄は、欄を離れたとき・Enter のときに当てる
// - 保存は 1 つずつ（settingsSave.ts の createAutoSaver。足す条件 a）。形の違う ID の打ちかけは送らない（足す条件 b）
// - 提出の確認を外して OS の確認でキャンセルしたら、チェックを戻し、ほかの変更はもう一度保存する（決めたこと 5）
// - 外で変わっていた（ChangedOutside）・窓に戻って読み直した・設定1が保存したら、待っている変更は捨てて読み直す（決めたこと 6・足す条件 d）
// - App は、タブを閉じる・Ctrl+W・設定1を開く・アプリを閉じる前に、flushRef で待っている保存を済ませる（足す条件 c）
import { useEffect, useMemo, useRef, useState, type MutableRefObject, type ReactNode } from "react";
import { applyAppearance, COLOR_GROUPS } from "../appearance";
import {
  LANGUAGES,
  PROBLEM_BUTTONS,
  saveSettings,
  type Appearance,
  type FollowSettings,
  type Interpreter,
  type NotifySettings,
  type PastSettings,
  type ProblemSettings,
  type PythonSettings,
  type SaveSettingsOutcome,
  type SettingsUi,
  type SubmitSettings,
} from "../ipc/state";
import type { Language } from "../ipc/workspace";
import { bindingFromEvent, COMMAND_LABELS, COMMANDS, keyLabel, setKeyBindings, type Command } from "../keybindings";
import { remeasureEditor } from "../editor/Editor";
import { IS_WINDOWS } from "../panels/logLinks";
import { validAtcoderUser } from "../past/pastUser";
import { followLines, followProblem, followText } from "../follow/followUsers";
import { notifyNote, SETTINGS_SECTIONS, type Section } from "./notifySettings";
import {
  bindingsOf,
  ColorsSection,
  currentAssigned,
  KeysSection,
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
import { currentSection, filterSettings, SETTINGS_ITEMS, type SettingsItem, type SettingsItemId } from "./settingsItems";
import {
  afterSave,
  AUTO_SAVE_DELAY,
  createAutoSaver,
  reloadNotice,
  savePayload,
  type AutoSaver,
  type SendResult,
  type SettingsChangeSource,
  type SettingsDraft,
} from "./settingsSave";

// 画面で変えている値（キーはコマンドごとの割り当てで持つ）
type Form = {
  assigned: Assigned;
  appearance: Appearance;
  submit: SubmitSettings;
  notify: NotifySettings;
  problem: ProblemSettings;
  interpreter: Interpreter;
  past: PastSettings;
  // 追跡するユーザー（Phase 31。欄を離れたときの打ちかけ）
  follow: FollowSettings;
};

function toDraft(form: Form): SettingsDraft {
  const { assigned, ...rest } = form;
  return { ...rest, bindings: bindingsOf(assigned) };
}

const ITEMS = Object.fromEntries(SETTINGS_ITEMS.map((item) => [item.id, item])) as Record<SettingsItemId, SettingsItem>;
const SECTION_LABELS = Object.fromEntries(SETTINGS_SECTIONS) as Record<Section, string>;

type Props = {
  // 設定のタブが手前か（手前のときだけ、キーの「変更」の受け取りをする）
  active: boolean;
  // App が覚えている今の設定（settings.json の値）
  appearance: Appearance;
  submit: SubmitSettings;
  notify: NotifySettings;
  past: PastSettings;
  follow: FollowSettings;
  problem: ProblemSettings;
  python: PythonSettings;
  // settings.json を読み直した・設定1が保存したら進む（自分の保存では読み直さない）
  reset: { seq: number; source: SettingsChangeSource };
  // 書けた。App は値を覚え、もう一方の画面に読み直させる
  onSaved: (applied: SettingsDraft) => void;
  // 外で変わっていて書けなかった。App が読み直す（reset が進む）
  onReload: () => Promise<void>;
  onOpenJson: () => void;
  // 「設定1で開く」：settingsUi = dialog を書けたあと、App がこのタブを閉じて設定1を開く（決めたこと 3）
  onOpenDialog: () => void;
  snippets: SnippetsViews;
  onOpenSnippets: (language: Language) => Promise<void>;
  onImportSnippets: (language: Language) => Promise<string | null>;
  // App が待っている保存を済ませるのに使う
  flushRef: MutableRefObject<(() => Promise<void>) | null>;
};

function SettingsEditor(props: Props) {
  const { appearance, submit, notify, past, follow, problem, python, reset } = props;
  const fromProps = (): Form => ({
    assigned: currentAssigned(),
    appearance,
    submit,
    notify,
    problem,
    interpreter: python.interpreter,
    past,
    follow,
  });
  const [form, setForm] = useState<Form>(fromProps);
  const formRef = useRef(form);
  const [query, setQuery] = useState("");
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [capturing, setCapturing] = useState<Command | null>(null);
  const [current, setCurrent] = useState<Section | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const firstSeq = useRef(reset.seq);
  // 最後の保存の結果（「設定1で開く」で、書けたかを見る）
  const lastResult = useRef<SaveSettingsOutcome | "error" | null>(null);

  // ファイルの値（App が覚えているもの）。保存の結果のあとの比べに使う
  const savedRef = useRef<SettingsDraft>(toDraft(fromProps()));
  savedRef.current = toDraft(fromProps());

  const propsRef = useRef(props);
  propsRef.current = props;

  // 保存の結果のあと（足す条件 e。settingsSave.ts の afterSave）
  const onDoneRef = useRef<(sent: SettingsDraft, result: SendResult<SaveSettingsOutcome>) => void>(() => {});
  onDoneRef.current = (sent, result) => {
    lastResult.current = result.ok ? result.value : "error";
    const next = afterSave(result, sent, toDraft(formRef.current), savedRef.current);
    const saver = saverRef.current!;
    if (next.kind === "saved") {
      setKeyBindings(next.applied.bindings);
      savedRef.current = next.applied;
      propsRef.current.onSaved(next.applied);
      setNotice((current) => (current?.error ? null : current));
    } else if (next.kind === "cancelled") {
      saver.cancel();
      const reverted = { ...formRef.current, submit: next.draft.submit };
      formRef.current = reverted;
      setForm(reverted);
      setNotice({ text: next.notice, error: false });
      if (next.resave) {
        saver.saveNow(toDraft(reverted));
      }
    } else if (next.kind === "reload") {
      saver.cancel();
      setNotice({ text: next.notice, error: false });
      void propsRef.current.onReload();
    } else {
      setNotice({ text: next.notice, error: true });
    }
  };

  const saverRef = useRef<AutoSaver<SettingsDraft> | null>(null);
  if (saverRef.current === null) {
    saverRef.current = createAutoSaver<SettingsDraft, SaveSettingsOutcome>({
      delay: AUTO_SAVE_DELAY,
      send: (draft) => {
        const payload = savePayload(draft);
        return saveSettings(
          payload.bindings,
          payload.appearance,
          payload.submit,
          payload.notify,
          payload.problem,
          payload.interpreter,
          payload.atcoderProblems,
          payload.standings,
        );
      },
      onDone: (sent, result) => onDoneRef.current(sent, result),
    });
  }
  const saver = saverRef.current;

  // App が待っている保存を済ませられるように渡す。閉じるときも、待っている保存は送る
  useEffect(() => {
    props.flushRef.current = () => saver.flush();
    return () => {
      props.flushRef.current = null;
      void saver.flush();
    };
  }, []);

  // 値を変えた：画面に出し、止まってから書く
  function update(next: Form) {
    const appearanceChanged = next.appearance !== formRef.current.appearance;
    formRef.current = next;
    setForm(next);
    if (appearanceChanged) {
      applyAppearance(next.appearance);
      remeasureEditor();
    }
    saver.change(toDraft(next));
  }

  // 外で変わった・設定1が保存した：待っている変更は捨てて読み直す
  useEffect(() => {
    if (reset.seq === firstSeq.current) {
      return;
    }
    const message = reloadNotice(reset.source, "editor");
    if (message === null) {
      return;
    }
    saver.cancel();
    const next = fromProps();
    formRef.current = next;
    setForm(next);
    applyAppearance(next.appearance);
    remeasureEditor();
    setCapturing(null);
    setNotice({ text: message, error: false });
  }, [reset.seq]);

  // キーの受け取り（「変更」を押したあと）。アプリのキー割り当てより先に受け取り、ほかへ渡さない
  useEffect(() => {
    if (capturing === null || !props.active) {
      return;
    }
    const command = capturing;
    function onKeyDown(event: KeyboardEvent) {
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
      const reason = refusal(keys, command, formRef.current.assigned);
      if (reason) {
        setNotice({ text: reason, error: true });
        return;
      }
      update({ ...formRef.current, assigned: { ...formRef.current.assigned, [command]: keys } });
      setCapturing(null);
      setNotice(null);
    }
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [capturing, props.active]);

  function setKeys(command: Command, keys: Keys | null) {
    if (keys) {
      const reason = refusal(keys, command, formRef.current.assigned);
      if (reason) {
        setNotice({ text: reason, error: true });
        return;
      }
    }
    update({ ...formRef.current, assigned: { ...formRef.current.assigned, [command]: keys } });
    setNotice(null);
  }

  function setAppearanceValue(change: Partial<Appearance>) {
    update({ ...formRef.current, appearance: { ...formRef.current.appearance, ...change } });
  }

  // 「設定1で開く」：待っている保存と settingsUi = dialog を書いてから、App が設定1を開く（決めたこと 3・足す条件 c）
  async function openDialog() {
    const next = {
      ...formRef.current,
      appearance: { ...formRef.current.appearance, settingsUi: "dialog" as SettingsUi },
    };
    formRef.current = next;
    setForm(next);
    saver.saveNow(toDraft(next));
    await saver.flush();
    if (lastResult.current === "saved") {
      props.onOpenDialog();
    }
  }

  // 検索で残すもの（キーの行は今の割り当ての表示、色の行は色の表から作る）
  const filter = useMemo(() => {
    const keyRows = COMMANDS.map((command) => {
      const keys = form.assigned[command];
      return { command, label: COMMAND_LABELS[command], key: keys ? keyLabel(keys) : "" };
    });
    const colorRows = COLOR_GROUPS.flatMap((group) =>
      group.items.map((item) => ({ name: item.name, label: item.label, group: group.title })),
    );
    return filterSettings(query, keyRows, colorRows);
  }, [query, form.assigned]);

  // 右をスクロールしたら、今いる分類を左で示す（AC26-02）
  function measure() {
    const list = listRef.current;
    if (!list) {
      return;
    }
    const tops = Array.from(list.querySelectorAll<HTMLElement>("[data-section]")).map((element) => ({
      id: element.dataset.section as Section,
      top: element.offsetTop,
    }));
    setCurrent(currentSection(tops, list.scrollTop, list.clientHeight, list.scrollHeight));
  }
  useEffect(measure, [filter, props.active]);

  // 左の分類を押した：右をその見出しへ移す
  function jump(section: Section) {
    const list = listRef.current;
    const element = list?.querySelector<HTMLElement>(`[data-section="${section}"]`);
    if (list && element) {
      list.scrollTo({ top: element.offsetTop });
      setCurrent(section);
    }
  }

  // 1 つの項目（太字の名前・説明・settings.json の名前・部品）。検索で残らなければ出さない
  function item(id: SettingsItemId, control: ReactNode) {
    if (!filter.items.has(id)) {
      return null;
    }
    const entry = ITEMS[id];
    return (
      <div key={id} className="se-item">
        <div className="se-item-label">{entry.label}</div>
        <div className="se-item-desc">
          {entry.description}
          {entry.json && <code className="se-item-json">{entry.json}</code>}
        </div>
        <div className="se-item-control">{control}</div>
      </div>
    );
  }

  function check(checked: boolean, label: string, onChange: (on: boolean) => void) {
    return (
      <label className="settings-check">
        <input type="checkbox" checked={checked} onChange={(event) => onChange(event.target.checked)} />
        {label}
      </label>
    );
  }

  function sectionBody(section: Section): ReactNode {
    const f = form;
    switch (section) {
      case "keys":
        return (
          <KeysSection
            assigned={f.assigned}
            capturing={capturing}
            onCapture={(command) => {
              setCapturing(command);
              setNotice(null);
            }}
            onSet={setKeys}
            commands={COMMANDS.filter((command) => filter.commands.has(command))}
          />
        );
      case "colors":
        return (
          <ColorsSection
            colors={f.appearance.colors}
            visible={filter.colors}
            onSet={(name, value) => setAppearanceValue({ colors: withColor(formRef.current.appearance.colors, name, value) })}
          />
        );
      case "view":
        return (
          <>
            {item("indentRainbow", check(f.appearance.indentRainbow, "色を付ける", (on) => setAppearanceValue({ indentRainbow: on })))}
            {item("fullWidthSpace", check(f.appearance.fullWidthSpace, "目立たせる", (on) => setAppearanceValue({ fullWidthSpace: on })))}
            {item("errorLens", check(f.appearance.errorLens, "出す", (on) => setAppearanceValue({ errorLens: on })))}
            {item("breadcrumbs", check(f.appearance.breadcrumbs, "出す", (on) => setAppearanceValue({ breadcrumbs: on })))}
            {item(
              "editorFontSize",
              <SizeField
                label="エディタ"
                size={f.appearance.editorFontSize}
                live={false}
                onChange={(size) => setAppearanceValue({ editorFontSize: size })}
              />,
            )}
            {item(
              "problemFontSize",
              <SizeField
                label="問題文"
                size={f.appearance.problemFontSize}
                live={false}
                onChange={(size) => setAppearanceValue({ problemFontSize: size })}
              />,
            )}
            {item(
              "settingsUi",
              <select
                className="settings-select"
                aria-label="設定の画面"
                value={f.appearance.settingsUi}
                onChange={(event) => setAppearanceValue({ settingsUi: event.target.value as SettingsUi })}
              >
                {SETTINGS_UI_CHOICES.map(({ value, label }) => (
                  <option key={value} value={value}>
                    {label}
                  </option>
                ))}
              </select>,
            )}
          </>
        );
      case "problem":
        return (
          <>
            {item(
              "problemButtons",
              <div className="se-checks">
                {PROBLEM_BUTTONS.map(({ name, label }) =>
                  <span key={name}>
                    {check(f.problem.buttons.includes(name), label, (on) =>
                      update({
                        ...formRef.current,
                        problem: {
                          ...formRef.current.problem,
                          buttons: toggleProblemButton(formRef.current.problem.buttons, name, on),
                        },
                      }),
                    )}
                  </span>,
                )}
              </div>,
            )}
            {item(
              "problemLanguage",
              <select
                className="settings-select"
                aria-label="問題を作るときの言語"
                value={f.problem.language}
                onChange={(event) =>
                  update({
                    ...formRef.current,
                    problem: { ...formRef.current.problem, language: event.target.value as Language },
                  })
                }
              >
                {LANGUAGES.map(({ value, label }) => (
                  <option key={value} value={value}>
                    {label}
                  </option>
                ))}
              </select>,
            )}
            {item(
              "fillInput",
              check(f.problem.fillInput, "入れておく", (on) =>
                update({ ...formRef.current, problem: { ...formRef.current.problem, fillInput: on } }),
              ),
            )}
            {item(
              "mainLoop",
              check(f.problem.mainLoop, "for も書く", (on) =>
                update({ ...formRef.current, problem: { ...formRef.current.problem, mainLoop: on } }),
              ),
            )}
          </>
        );
      case "submit":
        return (
          <>
            {item(
              "testBeforeSubmit",
              check(f.submit.testBeforeSubmit, "動かす", (on) =>
                update({ ...formRef.current, submit: { ...formRef.current.submit, testBeforeSubmit: on } }),
              ),
            )}
            {item(
              "confirmDialog",
              check(f.submit.confirmDialog, "出す", (on) =>
                update({ ...formRef.current, submit: { ...formRef.current.submit, confirmDialog: on } }),
              ),
            )}
          </>
        );
      case "notify":
        return (
          <>
            {item(
              "notifyJudge",
              check(f.notify.judge, "知らせる", (on) =>
                update({ ...formRef.current, notify: { ...formRef.current.notify, judge: on } }),
              ),
            )}
            {item(
              "notifyContestStart",
              check(f.notify.contestStart, "知らせる", (on) =>
                update({ ...formRef.current, notify: { ...formRef.current.notify, contestStart: on } }),
              ),
            )}
            <p className="settings-note">{notifyNote(IS_WINDOWS)}</p>
          </>
        );
      case "past":
        return item(
          "pastUser",
          <PastUserField
            user={f.past.user}
            onCommit={(user) => update({ ...formRef.current, past: { user } })}
          />,
        );
      case "follow":
        return item(
          "followUsers",
          <FollowUsersField
            users={f.follow.follow}
            onCommit={(users) => update({ ...formRef.current, follow: { follow: users } })}
          />,
        );
      case "python":
        return item(
          "interpreter",
          <PythonSection
            python={python}
            interpreter={f.interpreter}
            onChange={(interpreter) => update({ ...formRef.current, interpreter })}
          />,
        );
      case "snippets":
        return item(
          "snippets",
          <div className="settings-view">
            {LANGUAGES.map(({ value: language, label }) => (
              <SnippetsSection
                key={language}
                language={language}
                label={label}
                snippets={props.snippets[language]}
                onOpen={() =>
                  props.onOpenSnippets(language).catch((e) => setNotice({ text: String(e), error: true }))
                }
                onImport={async () => {
                  setNotice(null);
                  try {
                    const message = await props.onImportSnippets(language);
                    setNotice(message === null ? null : { text: message, error: false });
                  } catch (e) {
                    setNotice({ text: String(e), error: true });
                  }
                }}
              />
            ))}
          </div>,
        );
      case "templates":
        return item("templates", <TemplatesSection onError={(message) => setNotice({ text: message, error: true })} />);
    }
  }

  return (
    <div className="settings-editor">
      <div className="se-head">
        <input
          className="se-search"
          type="search"
          placeholder="設定の検索"
          aria-label="設定の検索"
          value={query}
          spellCheck={false}
          onChange={(event) => setQuery(event.target.value)}
        />
        <div className="settings-head-links">
          <button type="button" className="settings-link" onClick={props.onOpenJson}>
            JSON で開く
          </button>
          <button
            type="button"
            className="settings-link"
            title="設定を、窓に重ねる画面（設定1）で開くようにします"
            disabled={capturing !== null}
            onClick={() => void openDialog()}
          >
            設定1で開く
          </button>
        </div>
      </div>
      {notice && (
        <div className={`se-notice ${notice.error ? "settings-error" : ""}`} role="status">
          {notice.text}
        </div>
      )}
      <div className="se-body">
        <nav className="se-tree" aria-label="設定の分類">
          {filter.sections.map((section) => (
            <button
              key={section}
              type="button"
              className={`se-tree-item ${current === section ? "selected" : ""}`}
              aria-current={current === section}
              onClick={() => jump(section)}
            >
              {SECTION_LABELS[section]}
            </button>
          ))}
        </nav>
        <div className="se-list" ref={listRef} onScroll={measure}>
          {filter.sections.length === 0 && <p className="settings-note">合う設定はありません</p>}
          {filter.sections.map((section) => (
            <section key={section} className="se-section" data-section={section}>
              <h2 className="se-section-title">{SECTION_LABELS[section]}</h2>
              {sectionBody(section)}
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}

// 過去問の AtCoder の ID の欄。打っている間は当てず、欄を離れたとき・Enter のときに当てる。
// 形の違う ID は、当てても settings.json には送らない（ファイルの値のまま。足す条件 b）
function PastUserField({ user, onCommit }: { user: string; onCommit: (user: string) => void }) {
  const [text, setText] = useState(user);
  useEffect(() => setText(user), [user]);
  const valid = validAtcoderUser(text);
  function commit() {
    if (text !== user) {
      onCommit(text);
    }
  }
  return (
    <div className="settings-view">
      <input
        className="settings-text"
        type="text"
        aria-label="AtCoder の ID"
        value={text}
        maxLength={32}
        autoComplete="off"
        spellCheck={false}
        aria-invalid={!valid}
        onChange={(event) => setText(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            commit();
          }
        }}
      />
      {!valid && (
        <p className="settings-note settings-error">
          英数字と _ で、16 文字までにしてください（この形のままでは保存しません）。
        </p>
      )}
    </div>
  );
}

// 追跡するユーザーの欄（Phase 31）。1 行に 1 人。打っている間は当てず、欄を離れたときに当てる（Enter は改行）。
// 形の違う ID・31 人以上は、当てても settings.json には送らない（ファイルの値のまま。settingsSave.ts の savePayload）
function FollowUsersField({ users, onCommit }: { users: string[]; onCommit: (users: string[]) => void }) {
  const [text, setText] = useState(followText(users));
  useEffect(() => setText(followText(users)), [users]);
  const lines = followLines(text);
  const problem = followProblem(lines);
  function commit() {
    if (followText(lines) !== followText(users)) {
      onCommit(lines);
    }
  }
  return (
    <div className="settings-view">
      <textarea
        className="settings-text settings-follow"
        aria-label="追跡するユーザー"
        value={text}
        rows={8}
        autoComplete="off"
        spellCheck={false}
        aria-invalid={problem !== null}
        onChange={(event) => setText(event.target.value)}
        onBlur={commit}
      />
      {problem && <p className="settings-note settings-error">{problem}（この形のままでは保存しません）</p>}
    </div>
  );
}

export default SettingsEditor;
