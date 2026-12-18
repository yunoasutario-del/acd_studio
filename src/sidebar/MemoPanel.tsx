// サイドバーの「メモ」（Phase 39。元の版の D-263。docs/windows-features-plan.md 22 章。F26）。
// 上は問題文の欄に出している問題のメモの欄、下はメモのある問題の一覧（最後に書いた日の新しい順。押すとその問題を出す）。
// 保存は、書くのが止まって 1 秒・欄から離れたとき・問題を切り替えたとき・サイドバーを閉じた／ほかの中身にしたとき・アプリを閉じるとき（F26 の 5）。
// 保存の結果が届いても、書いている欄の文字は書き換えない（足す条件 c）。超えた分（10,000 文字より後）は保存しない（F26 の 3）。
// 一覧の場所・diff は、解き直しの一覧と同じく、保存してある AtCoder Problems のデータだけで Rust 側が作り、読みに行かない（F26 の 9）
import { useEffect, useRef, useState, type MutableRefObject } from "react";
import type { ProblemId } from "../ipc/problem";
import { retryProblems, type RetryView } from "../ipc/atcoderProblems";
import type { Marks } from "../ipc/problemMarks";
import { ratingColor } from "./standingsView";
import { difficultyLabel } from "../past/difficulty";
import { placeText, rowProblem } from "../past/retryRows";
import {
  cutMemo,
  memoCountText,
  memoFirstLine,
  memoOf,
  memoOverText,
  memoProblemIds,
  memoRows,
  needsSave,
  nextDraft,
  type MemoDraft,
} from "./memo";

type Props = {
  // 問題文の欄に出している問題（なければ null）
  problem: ProblemId | null;
  // 記録（読めていなければ null。欄を押せなくする）
  marks: Marks | null;
  // サイドバーで「メモ」を出しているか（隠れたら保存する）
  visible: boolean;
  // problem のメモを memo（10,000 文字までに切ったもの）で保存する。App.tsx が保存の列に入れる。失敗したら reject
  onSave: (problem: string, memo: string) => Promise<void>;
  onSelectProblem: (id: ProblemId) => void;
  // 書きかけを今すぐ保存する処理（App.tsx が閉じる前に呼ぶ。保存できたか、要らなければ true）
  flushRef: MutableRefObject<(() => Promise<boolean>) | null>;
};

// 書くのが止まってから保存するまで
const SAVE_DELAY_MS = 1000;

function MemoPanel({ problem, marks, visible, onSave, onSelectProblem, flushRef }: Props) {
  const problemKey = problem?.task ?? null;
  const [draft, setDraft] = useState<MemoDraft>({ problem: null, text: "", loaded: false });
  const [saveError, setSaveError] = useState<string | null>(null);
  // 遅れて動く保存（タイマー・閉じる前）から、いまの欄と記録を見る
  const draftRef = useRef(draft);
  const marksRef = useRef(marks);
  marksRef.current = marks;
  const onSaveRef = useRef(onSave);
  onSaveRef.current = onSave;
  const timer = useRef<number | null>(null);

  function clearTimer() {
    if (timer.current !== null) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
  }

  // target の欄を、要るときだけ保存する（保存してあるメモと同じなら送らない）
  async function saveDraft(target: MemoDraft): Promise<boolean> {
    if (target.problem === null || !target.loaded || !needsSave(target.text, memoOf(marksRef.current, target.problem))) {
      return true;
    }
    try {
      await onSaveRef.current(target.problem, cutMemo(target.text).saved);
      setSaveError(null);
      return true;
    } catch (e) {
      setSaveError(`メモを保存できません：${String(e)}`);
      return false;
    }
  }

  function flush(): Promise<boolean> {
    clearTimer();
    return saveDraft(draftRef.current);
  }
  flushRef.current = flush;

  function changeDraft(next: MemoDraft) {
    draftRef.current = next;
    setDraft(next);
  }

  // 問題文の欄の問題・記録が変わった。問題が変わったら、前の問題の書きかけを前の問題の ID で保存してから、その問題のメモにする
  useEffect(() => {
    const current = draftRef.current;
    const next = nextDraft(current, problemKey, marks);
    if (next === current) {
      return;
    }
    if (current.problem !== problemKey) {
      clearTimer();
      void saveDraft(current);
      setSaveError(null);
    }
    changeDraft(next);
  }, [problemKey, marks]);

  // サイドバーを閉じた・ほかの中身にした（欄が隠れた）ら保存する
  useEffect(() => {
    if (!visible) {
      void flush();
    }
  }, [visible]);

  useEffect(
    () => () => {
      clearTimer();
      flushRef.current = null;
    },
    [],
  );

  function handleChange(text: string) {
    changeDraft({ ...draftRef.current, problem: problemKey, text });
    clearTimer();
    timer.current = window.setTimeout(() => {
      timer.current = null;
      void saveDraft(draftRef.current);
    }, SAVE_DELAY_MS);
  }

  // 一覧の場所・diff（メモのある問題が変わったら読み直す。保存してあるものだけ）
  const [view, setView] = useState<RetryView | null>(null);
  const [listError, setListError] = useState<string | null>(null);
  const requestRef = useRef(0);
  const ids = memoProblemIds(marks ?? {});
  const key = ids.join(",");
  useEffect(() => {
    const request = ++requestRef.current;
    if (ids.length === 0) {
      setView(null);
      setListError(null);
      return;
    }
    retryProblems(ids)
      .then((result) => {
        if (request === requestRef.current) {
          setView(result);
          setListError(null);
        }
      })
      .catch((e) => {
        if (request === requestRef.current) {
          setListError(`一覧の情報を読めません：${String(e)}`);
        }
      });
  }, [key]);

  const rows = memoRows(marks ?? {}, view);
  const over = memoOverText(draft.text);
  return (
    <>
      <div className="sidebar-title">メモ</div>
      <div className="memo-panel">
        {problemKey === null ? (
          <p className="memo-note">問題文の欄に問題を出すと、その問題のメモを書けます。</p>
        ) : (
          <>
            <div className="memo-target">{problemKey}</div>
            <textarea
              className="memo-input"
              value={draft.text}
              disabled={marks === null}
              spellCheck={false}
              aria-label={`${problemKey} のメモ`}
              placeholder="解き方の要点・はまった所・学んだことなど"
              onChange={(event) => handleChange(event.target.value)}
              onBlur={() => void flush()}
            />
            <div className="memo-count">{memoCountText(draft.text)}</div>
            {over && (
              <p className="memo-error" role="alert">
                {over}
              </p>
            )}
            {saveError && (
              <p className="memo-error" role="alert">
                {saveError}
              </p>
            )}
            {marks === null && <p className="memo-note">記録を読めていないので、メモを書けません。</p>}
          </>
        )}
        <div className="memo-list-title">メモのある問題</div>
        {listError && (
          <p className="memo-error" role="alert">
            {listError}
          </p>
        )}
        {view && !view.hasPlaces && (
          <p className="memo-note">
            AtCoder Problems のデータがまだ保存されていないので、問題 ID だけを出しています。過去問の表を一度開くと、コンテスト・記号・diff が出ます。
          </p>
        )}
        {rows.length === 0 ? (
          <p className="memo-note">メモのある問題はありません。</p>
        ) : (
          <ul className="memo-list">
            {rows.map((row) => {
              const target = rowProblem(row);
              const difficulty = row.info?.difficulty ?? null;
              return (
                <li key={row.problem}>
                  <button
                    type="button"
                    className={`memo-row ${row.problem === problemKey ? "selected" : ""}`}
                    disabled={target === null}
                    title={target ? `${row.problem}（押すと問題文の欄に出します）` : `${row.problem}（コンテストが分かりません）`}
                    onClick={() => target && onSelectProblem(target)}
                  >
                    <span className="memo-row-head">
                      <span
                        className="memo-row-place"
                        style={difficulty ? { color: ratingColor(difficulty.value) } : undefined}
                        title={difficulty ? `diff ${difficultyLabel(difficulty)}` : undefined}
                      >
                        {placeText(row.info?.places ?? [], row.problem)}
                      </span>
                      <span className="memo-row-date">{row.memoOn ?? "—"}</span>
                    </span>
                    <span className="memo-row-line">{memoFirstLine(row.memo)}</span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </>
  );
}

export default MemoPanel;
