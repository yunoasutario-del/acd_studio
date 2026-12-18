// 「過去問」の「解き直し」の一覧（Phase 34。元の版の D-258。docs/windows-features-plan.md 17 章）。
// 解き直しの印を付けた問題を、付けた日の新しい順に、問題（コンテストと記号）・diff・AC 状況・自力／解説・付けた日・メモ・「外す」で出す。
// メモの列は 1 行目（マウスを乗せると全部。Phase 39。F26 の 8）。
// 行を押すと問題文の欄に出す。問題名は出さない。場所・diff・AC 状況は、保存してある AtCoder Problems のデータと
// AC 状況だけで Rust 側が作り、読みに行かない（F20 の 6・足す条件 g）。付けた日・自力／解説は App.tsx の記録から出す
import { useEffect, useRef, useState } from "react";
import type { ProblemId } from "../ipc/problem";
import { retryProblems, type RetryView } from "../ipc/atcoderProblems";
import type { Marks } from "../ipc/problemMarks";
import { ratingColor } from "../sidebar/standingsView";
import { difficultyLabel, EXPERIMENTAL_TIP } from "./difficulty";
import { placeText, retryProblemIds, retryRows, rowProblem, solvedText, statusText } from "./retryRows";
import { memoFirstLine, memoOf } from "../sidebar/memo";

type Props = {
  marks: Marks;
  // 記録を読めていない・保存している間（「外す」を押せない）
  busy: boolean;
  onSelectProblem: (id: ProblemId) => void;
  // 「外す」を押した
  onRetry: (problem: string) => void;
};

function RetryList({ marks, busy, onSelectProblem, onRetry }: Props) {
  const [view, setView] = useState<RetryView | null>(null);
  const [error, setError] = useState<string | null>(null);
  // 遅れて届いた古い結果で上書きしない
  const requestRef = useRef(0);
  const ids = retryProblemIds(marks);
  const key = ids.join(",");

  // 印のある問題が変わったら（増えた・減った）、場所・diff・AC 状況を読み直す（保存してあるものだけ）
  useEffect(() => {
    const request = ++requestRef.current;
    if (ids.length === 0) {
      setView(null);
      setError(null);
      return;
    }
    retryProblems(ids)
      .then((result) => {
        if (request === requestRef.current) {
          setView(result);
          setError(null);
        }
      })
      .catch((e) => {
        if (request === requestRef.current) {
          setError(`一覧の情報を読めません：${String(e)}`);
        }
      });
  }, [key]);

  const rows = retryRows(marks, view);
  const hasStatus = view?.hasStatus ?? false;
  return (
    <>
      {error && (
        <p className="past-error" role="alert">
          {error}
        </p>
      )}
      <p className="past-note">
        問題文の欄の「解き直す」で印を付けた問題です（付けた日の新しい順）。コンテスト・記号・diff・AC
        状況は、保存してある AtCoder Problems のデータと AC 状況だけで出します（新しく読みません）。
      </p>
      {view && !view.hasPlaces && (
        <p className="past-note">
          AtCoder Problems のデータがまだ保存されていないので、問題 ID だけを出しています。「ABC」などの表を一度開くと、コンテスト・記号・diff
          が出ます。
        </p>
      )}
      {rows.length === 0 ? (
        <p className="past-note">解き直しの印を付けた問題はありません。</p>
      ) : (
        <div className="past-table-wrap">
          <table className="past-table retry-table">
            <thead>
              <tr>
                <th>問題</th>
                <th>diff</th>
                <th>AC 状況</th>
                <th>自力／解説</th>
                <th>付けた日</th>
                <th>メモ</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => {
                const target = rowProblem(row);
                const difficulty = row.info?.difficulty ?? null;
                const memo = memoOf(marks, row.problem);
                return (
                  <tr key={row.problem}>
                    <td className="retry-problem">
                      <button
                        type="button"
                        className="retry-link"
                        disabled={target === null}
                        title={target ? `${row.problem}（押すと問題文の欄に出します）` : `${row.problem}（コンテストが分かりません）`}
                        onClick={() => target && onSelectProblem(target)}
                      >
                        {placeText(row.info?.places ?? [], row.problem)}
                      </button>
                    </td>
                    <td
                      style={difficulty ? { color: ratingColor(difficulty.value), fontWeight: "bold" } : undefined}
                      title={difficulty?.experimental ? EXPERIMENTAL_TIP : undefined}
                    >
                      {difficulty ? difficultyLabel(difficulty) : "—"}
                    </td>
                    <td>{statusText(row.info?.status, hasStatus)}</td>
                    <td>{solvedText(row.solved)}</td>
                    <td>{row.retry}</td>
                    <td className="memo-cell" title={memo ?? undefined}>
                      {memoFirstLine(memo)}
                    </td>
                    <td>
                      <button type="button" className="past-refresh" disabled={busy} onClick={() => onRetry(row.problem)}>
                        外す
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </>
  );
}

export default RetryList;
