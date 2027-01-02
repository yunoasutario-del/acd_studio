import type { StepAction } from "../ipc/debug";
import { useEffect, useState } from "react";
import { tipSide, type ButtonView, type debugButtons } from "./runState";
import { IS_MAC } from "../keybindings";
import { RUN_MODES, runHint, type RunMode } from "./typedInput";

type Props = {
  run: ButtonView;
  test: ButtonView;
  random: ButtonView;
  // 「計算量」（Phase 43。F33 の 9）
  complexity: ButtonView;
  interactive: ButtonView;
  debug: ButtonView;
  // 「提出」（Phase 6。D-148 §2.2）。「デバッグ」の右に、少し間をあけて置く
  submit: ButtonView;
  // 提出する問題（例：「awc0186_a」）。有効なボタンのツールチップに出す
  submitLabel: string | null;
  // デバッグ中なら、「デバッグ」の代わりに並べるボタン（D-146 2.5）。デバッグしていなければ null
  debugging: ReturnType<typeof debugButtons> | null;
  // 有効なボタンのツールチップに出す実行の対象（例：「abc の a」）
  targetLabel: string | null;
  // 「実行」の動かし方（Phase 45。F36 の 3）。macOS では選べない
  runMode: RunMode;
  onRunMode: (mode: RunMode) => void;
  onRun: () => void;
  onTest: () => void;
  onRandom: () => void;
  onComplexity: () => void;
  onInteractive: () => void;
  onDebug: () => void;
  onDebugAction: (action: StepAction) => void;
  onDebugStop: () => void;
  onSubmit: () => void;
};

// 1 つのボタン。無効なときもツールチップが出るように、disabled ではなく aria-disabled にする（D-023）。
// ツールチップは title ではなく自前で描く。WebView の title のツールチップが、画面で出なかったため
// （docs/phase2/05-sample-test.md §6）。マウスを乗せたときと、キーボードで選んだときに出す
function RunButton({
  view,
  hint,
  onClick,
  className,
}: {
  view: ButtonView;
  hint: string | undefined;
  onClick: () => void;
  // 見た目を変えるときに足すクラス（「提出」は青）
  className?: string;
}) {
  const disabled = view.disabledReason !== null;
  const tip = view.disabledReason ?? hint;
  const [side, setSide] = useState<"left" | "right">("left");
  const place = (element: HTMLElement) => setSide(tipSide(element.getBoundingClientRect().left, window.innerWidth));
  return (
    <span
      className="run-button-wrap"
      data-tip={tip}
      data-tip-side={side}
      onPointerEnter={(event) => place(event.currentTarget)}
      onFocus={(event) => place(event.currentTarget)}
    >
      <button
        type="button"
        className={`run-button ${className ?? ""}`}
        aria-disabled={disabled}
        aria-description={tip}
        onClick={() => {
          if (!disabled) {
            onClick();
          }
        }}
      >
        {view.label}
      </button>
    </span>
  );
}

// 「実行」の横の ▾（Phase 45。F36 の 3）。動かし方を選ぶだけで、選んでも始めない（始めるのは「実行」とショートカット）
function RunModeMenu({ mode, onSelect }: { mode: RunMode; onSelect: (mode: RunMode) => void }) {
  const [open, setOpen] = useState(false);
  // 外を押すか Esc で閉じる
  useEffect(() => {
    if (!open) {
      return;
    }
    const close = () => setOpen(false);
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        close();
      }
    };
    window.addEventListener("click", close);
    window.addEventListener("blur", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("blur", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);
  return (
    <span className="run-button-wrap" data-tip={open ? undefined : "「実行」の動かし方を選びます"}>
      <button
        type="button"
        className="run-button run-mode-button"
        aria-label="「実行」の動かし方"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={(event) => {
          // 開いたクリックが窓まで届くと、すぐ閉じてしまうので止める
          event.stopPropagation();
          setOpen(!open);
        }}
      >
        ▾
      </button>
      {open && (
        <div className="context-menu run-mode-menu" role="menu">
          {RUN_MODES.map((item) => (
            <button
              key={item.mode}
              type="button"
              role="menuitemradio"
              aria-checked={item.mode === mode}
              onClick={() => onSelect(item.mode)}
            >
              {item.mode === mode ? "✓ " : "\u3000 "}
              {item.label}
            </button>
          ))}
        </div>
      )}
    </span>
  );
}

// ボタンゾーンの「実行」「サンプルテスト」「ランダムテスト」「計算量」「対話テスト」「デバッグ」「提出」（D-044・D-100・D-143・D-144・D-146・D-148）。
// デバッグ中は「デバッグ」の位置に、続行／一時停止・ステップオーバー・ステップイン・ステップアウト・停止を並べる
function RunButtons({
  run,
  test,
  random,
  complexity,
  interactive,
  debug,
  submit,
  submitLabel,
  debugging,
  targetLabel,
  runMode,
  onRunMode,
  onRun,
  onTest,
  onRandom,
  onComplexity,
  onInteractive,
  onDebug,
  onDebugAction,
  onDebugStop,
  onSubmit,
}: Props) {
  const hint = targetLabel ? `実行の対象：${targetLabel}` : undefined;
  return (
    <div className="run-buttons">
      {IS_MAC ? (
        <RunButton view={run} hint={hint} onClick={onRun} />
      ) : (
        <span className="run-with-mode">
          <RunButton view={run} hint={runHint(runMode, hint)} onClick={onRun} />
          <RunModeMenu mode={runMode} onSelect={onRunMode} />
        </span>
      )}
      <RunButton view={test} hint={hint} onClick={onTest} />
      <RunButton view={random} hint={hint} onClick={onRandom} />
      <RunButton view={complexity} hint={hint} onClick={onComplexity} />
      <RunButton view={interactive} hint={hint} onClick={onInteractive} />
      {debugging ? (
        <span className="debug-buttons" role="group" aria-label="デバッグの操作">
          <RunButton
            view={debugging.resume}
            hint={debugging.resume.action === "pause" ? "一時停止（F5）" : "続行（F5）"}
            onClick={() => onDebugAction(debugging.resume.action)}
          />
          <RunButton view={debugging.next} hint="ステップオーバー（F10）" onClick={() => onDebugAction("next")} />
          <RunButton view={debugging.stepIn} hint="ステップイン（F11）" onClick={() => onDebugAction("stepIn")} />
          <RunButton view={debugging.stepOut} hint={IS_MAC ? "ステップアウト（⇧F11）" : "ステップアウト（Shift+F11）"} onClick={() => onDebugAction("stepOut")} />
          <RunButton view={debugging.stop} hint={IS_MAC ? "デバッグを止める（⌘.）" : "デバッグを止める（Ctrl+.）"} onClick={onDebugStop} />
        </span>
      ) : (
        <RunButton view={debug} hint={hint ? `${hint}（F5）` : undefined} onClick={onDebug} />
      )}
      {/* プルダウンは付けない（D-016）。送る前に、サンプルテストと Rust 側の確認のダイアログで確かめる（D-162） */}
      <span className="submit-gap">
        <RunButton
          view={submit}
          hint={submitLabel ? `AtCoder に提出：${submitLabel}（送る前に確かめます）` : undefined}
          onClick={onSubmit}
          className="submit-button"
        />
      </span>
    </div>
  );
}

export default RunButtons;
