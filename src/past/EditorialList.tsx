// 「過去問」の「解説 AC」の一覧（Phase 37。元の版の D-261。docs/windows-features-plan.md 20 章）。
// 問題文の欄で「解説」を付けた問題すべて（AC 状況は問わない）を、問題・diff・AC 状況・付けた日・解き直し・メモで出す。
// メモの列は 1 行目（マウスを乗せると全部。Phase 39。F26 の 8）。
// 「付けた日」「問題」「diff」の見出しで並べ方を選び、同じ見出しで昇順・降順を入れ替える（並べ方は App.tsx が持つ。F23 の 9）。
// 行を押すと問題文の欄に出す。「解説」を外すのは問題文の欄だけ。問題名は出さない。
// 場所・diff・AC 状況は、解き直しの一覧と同じく、保存してある AtCoder Problems のデータと AC 状況だけで Rust 側が作り、読みに行かない（F23 の 3）
import { useEffect, useRef, useState } from "react";
import type { ProblemId } from "../ipc/problem";
import { retryProblems, type RetryView } from "../ipc/atcoderProblems";
import type { Marks } from "../ipc/problemMarks";
import { ratingColor } from "../sidebar/standingsView";
import { difficultyLabel, EXPERIMENTAL_TIP } from "./difficulty";
import {
  dayText,
  editorialProblemIds,
  editorialRows,
  nextSort,
  retryCell,
  sortMark,
  type EditorialSort,
  type EditorialSortKey,
} from "./editorialRows";
import { placeText, rowProblem, statusText } from "./retryRows";
import { memoFirstLine, memoOf } from "../sidebar/memo";

type Props = {
  marks: Marks;
  // 記録を読めていない・保存している間（「解き直す」を押せない）
  busy: boolean;
  // 並べ方（App.tsx が持つ。アプリを開いている間は残る）
  sort: EditorialSort;
  onSort: (sort: EditorialSort) => void;
  onSelectProblem: (id: ProblemId) => void;
  // 「解き直す」を押した（印があれば外し、なければ今日で付ける）
  onRetry: (problem: string) => void;
};

// 並べ方を選べる見出し
const SORT_HEADERS: { key: EditorialSortKey; label: string }[] = [
  { key: "problem", label: "問題" },
  { key: "diff", label: "diff" },
];

function EditorialList({ marks, busy, sort, onSort, onSelectProblem, onRetry }: Props) {
  const [view, setView] = useState<RetryView | null>(null);
  const [error, setError] = useState<string | null>(null);
  // 遅れて届いた古い結果で上書きしない
  const requestRef = useRef(0);
  const ids = editorialProblemIds(marks);
  const key = ids.join(",");

  // 「解説」を付けた問題が変わったら（増えた・減った）、場所・diff・AC 状況を読み直す（保存してあるものだけ）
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

  const rows = editorialRows(marks, view, sort);
  const hasStatus = view?.hasStatus ?? false;
  const header = (sortKey: EditorialSortKey, label: string) => {
    const mark = sortMark(sort, sortKey);
    return (
      <th key={sortKey} aria-sort={mark === "" ? undefined : sort.descending ? "descending" : "ascending"}>
        <button type="button" className="past-sort" onClick={() => onSort(nextSort(sort, sortKey))}>
          {label}
          {mark && ` ${mark}`}
        </button>
      </th>
    );
  };
  return (
    <>
      {error && (
        <p className="past-error" role="alert">
          {error}
        </p>
      )}
      <p className="past-note">
        問題文の欄で「解説」と記録した問題です（AC 状況は問いません）。「解説」を外すときは、問題文の欄の「解説」を押します。コンテスト・記号・diff・AC
        状況は、保存してある AtCoder Problems のデータと AC 状況だけで出します（新しく読みません）。
      </p>
      {view && !view.hasPlaces && (
        <p className="past-note">
          AtCoder Problems のデータがまだ保存されていないので、問題 ID だけを出しています。「ABC」などの表を一度開くと、コンテスト・記号・diff
          が出ます。
        </p>
      )}
      {rows.length === 0 ? (
        <p className="past-note">「解説」と記録した問題はありません。</p>
      ) : (
        <div className="past-table-wrap">
          <table className="past-table retry-table">
            <thead>
              <tr>
                {SORT_HEADERS.map(({ key: sortKey, label }) => header(sortKey, label))}
                <th>AC 状況</th>
                {header("date", "付けた日")}
                <th>解き直し</th>
                <th>メモ</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => {
                const target = rowProblem(row);
                const difficulty = row.info?.difficulty ?? null;
                const retry = retryCell(row, busy);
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
                    <td>{dayText(row.solvedOn)}</td>
                    <td className="editorial-retry">
                      <button
                        type="button"
                        className={`past-refresh ${retry.pressed ? "selected" : ""}`}
                        aria-pressed={retry.pressed}
                        disabled={retry.disabled}
                        title={retry.pressed ? "解き直しの印を外します" : "解き直しの印を付けます（今日の日付）"}
                        onClick={() => onRetry(row.problem)}
                      >
                        解き直す
                      </button>
                      {retry.date && <span className="editorial-retry-date">{retry.date}</span>}
                    </td>
                    <td className="memo-cell" title={memo ?? undefined}>
                      {memoFirstLine(memo)}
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

export default EditorialList;
