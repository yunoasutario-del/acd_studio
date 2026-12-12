// 中央の「過去問」のタブの中身（Phase 24。元の版の D-242。docs/windows-features-plan.md 7 章）。
// ABC・ARC・AGC を切り替えると、行はコンテスト（新しい順）、列は問題の記号の表を出す。
// ますは diff（AtCoder のレートの色）。AC は緑（「解説」と記録した AC は紫。Phase 33）、提出したが AC していないものは黄。ますを押すと、その問題を問題文の欄に出す。
// 読むのは、タブを開いたとき・表の種類を替えたとき（Rust 側が 24 時間・1 分を見て、読まずに保存を使うこともある）と「更新」だけ
import { useEffect, useRef, useState } from "react";
import type { ProblemId } from "../ipc/problem";
import { pastProblems, type PastCategory, type PastView } from "../ipc/atcoderProblems";
import type { Marks } from "../ipc/problemMarks";
import { ratingColor } from "../sidebar/standingsView";
import { cellClass, cellText, cellTitle, countText, markOf, PAST_CATEGORIES, sourceText } from "./pastTab";

type Props = {
  // 押したますの問題を、問題文の欄に出す（フォルダの問題と結び付いていれば、結び付きを外す）
  onSelectProblem: (id: ProblemId) => void;
  // 自力・解説の記録（Phase 33。App.tsx が 1 か所に持つ。変わったら表を読み直さずに出し直す）
  marks: Marks;
};

function PastProblems({ onSelectProblem, marks }: Props) {
  const [category, setCategory] = useState<PastCategory>("abc");
  const [view, setView] = useState<PastView | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // 遅れて届いた古い結果で上書きしない
  const requestRef = useRef(0);

  async function read(next: PastCategory, refresh: boolean) {
    const request = ++requestRef.current;
    setLoading(true);
    setError(null);
    try {
      const result = await pastProblems(next, refresh);
      if (request === requestRef.current) {
        setView(result);
      }
    } catch (e) {
      if (request === requestRef.current) {
        setError(String(e));
      }
    } finally {
      if (request === requestRef.current) {
        setLoading(false);
      }
    }
  }

  useEffect(() => {
    void read(category, false);
  }, [category]);

  const shown = view && view.category === category ? view : null;
  const showStatus = shown !== null && shown.userSource !== "none";
  return (
    <div className="past-view">
      <div className="past-header">
        <div className="past-categories" role="tablist">
          {PAST_CATEGORIES.map(({ value, label }) => (
            <button
              key={value}
              type="button"
              role="tab"
              aria-selected={category === value}
              className={`past-category ${category === value ? "selected" : ""}`}
              onClick={() => setCategory(value)}
            >
              {label}
            </button>
          ))}
        </div>
        <button type="button" className="past-refresh" disabled={loading} onClick={() => void read(category, true)}>
          更新
        </button>
        {shown && <span className="past-count">{countText(shown, marks)}</span>}
        <span className="past-meta">{loading ? "読んでいます…" : shown ? sourceText(shown) : ""}</span>
      </div>
      {error && (
        <p className="past-error" role="alert">
          {error}
        </p>
      )}
      {shown?.errors.map((message) => (
        <p key={message} className="past-error" role="alert">
          {message}
        </p>
      ))}
      <p className="past-note">
        データは AtCoder Problems（kenkoooo.com。非公式のサービス）から読みます。新しい提出が反映されるまで、5 分ほどかかります。
      </p>
      {shown && shown.rows.length > 0 && (
        <div className="past-table-wrap">
          <table className="past-table">
            <thead>
              <tr>
                <th className="past-contest">コンテスト</th>
                {shown.columns.map((column) => (
                  <th key={column}>{column}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {shown.rows.map((row) => (
                <tr key={row.contest}>
                  <th className="past-contest" scope="row">
                    {row.contest}
                  </th>
                  {row.cells.map((cell, index) =>
                    cell ? (
                      <td key={shown.columns[index]} className={`past-cell ${cellClass(cell, markOf(marks, cell.problem))}`}>
                        <button
                          type="button"
                          className="past-cell-button"
                          title={cellTitle(cell, showStatus, markOf(marks, cell.problem))}
                          style={cell.difficulty ? { color: ratingColor(cell.difficulty.value) } : undefined}
                          onClick={() => onSelectProblem({ contest: row.contest, task: cell.problem })}
                        >
                          {cellText(cell)}
                        </button>
                      </td>
                    ) : (
                      <td key={shown.columns[index]} className="past-cell past-empty" />
                    ),
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {shown && shown.rows.length === 0 && !loading && <p className="past-note">表に出すコンテストがありません。</p>}
    </div>
  );
}

export default PastProblems;
