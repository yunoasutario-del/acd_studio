// 中央の「過去問」のタブの中身（Phase 24。元の版の D-242。docs/windows-features-plan.md 7 章）。
// ABC・ARC・AGC・JOI を切り替えると、行はコンテスト（新しい順）、列は問題の記号（JOI は何問目か）の表を出す。その右の「解き直し」では、解き直しの印を付けた問題の一覧（Phase 34。RetryList.tsx）、
// 「解説 AC」では、「解説」と記録した問題の一覧（Phase 37。EditorialList.tsx）。
// ますは diff（AtCoder のレートの色）。AC は緑（「解説」と記録した AC は紫。Phase 33）、提出したが AC していないものは黄。ますを押すと、その問題を問題文の欄に出す。
// 読むのは、タブを開いたとき・表の種類を替えたとき（Rust 側が 24 時間・1 分を見て、読まずに保存を使うこともある）と「更新」だけ。
// 「JOI」（Phase 36。元の版の D-260）では、表の上に小分けの切り替えを出し、列は「1・2・3 …」、ますは問題の記号。小分けを替えたときも読む（F22 の 6）
// 表の上の絞り込み（Phase 40。元の版の D-264。F27）：状況と diff の範囲に合わないますを薄くし（押せるまま）、合うますのない回を隠す。判定は pastFilter.ts
import { useEffect, useRef, useState } from "react";
import type { ProblemId } from "../ipc/problem";
import { pastProblems, type JoiKind, type PastCategory, type PastView } from "../ipc/atcoderProblems";
import type { Marks } from "../ipc/problemMarks";
import { ratingColor } from "../sidebar/standingsView";
import { joiKindOf, joiKindsShown } from "./pastJoi";
import { cellClass, cellText, cellTitle, countText, markOf, PAST_CATEGORIES, retryOf, sourceText } from "./pastTab";
import RetryList from "./RetryList";
import EditorialList from "./EditorialList";
import type { EditorialSort } from "./editorialRows";
import { memoOf } from "../sidebar/memo";
import {
  canClear,
  filterCountText,
  filterRows,
  NO_MATCH_TEXT,
  PAST_FILTER_DEFAULT,
  resolveFilter,
  STATUS_FILTERS,
  statusDisabled,
  tableHasDifficulty,
  type PastFilter,
  type StatusFilter,
} from "./pastFilter";

type Props = {
  // 「JOI」で選んだ小分け（state.json の pastJoi。App.tsx が持つ。知らない値・null は一次予選）
  pastJoi: string | null;
  // 小分けを押した（App.tsx が state.json に残す）
  onPastJoi: (kind: JoiKind) => void;
  // 押したますの問題を、問題文の欄に出す（フォルダの問題と結び付いていれば、結び付きを外す）
  onSelectProblem: (id: ProblemId) => void;
  // 自力・解説の記録と解き直しの印（Phase 33・34。App.tsx が 1 か所に持つ。変わったら表を読み直さずに出し直す）
  marks: Marks;
  // 記録を読めていない・保存している間（一覧の「外す」を押せない）
  marksBusy: boolean;
  // 一覧の「外す」・「解説 AC」の一覧の「解き直す」を押した（Phase 34・37）
  onRetry: (problem: string) => void;
  // 「解説 AC」の一覧の並べ方（Phase 37。App.tsx が持つ。アプリを開いている間は残る。F23 の 9）
  editorialSort: EditorialSort;
  onEditorialSort: (sort: EditorialSort) => void;
  // 表の絞り込み（Phase 40。App.tsx が持つ。アプリを開いている間だけ残る。F27 の 4）
  filter: PastFilter;
  onFilter: (filter: PastFilter) => void;
};

// 表の代わりに出している一覧（「解き直し」は Phase 34、「解説 AC」は Phase 37。どちらも覚えない）
type PastList = "retry" | "editorial" | null;

function PastProblems({
  pastJoi,
  onPastJoi,
  onSelectProblem,
  marks,
  marksBusy,
  onRetry,
  editorialSort,
  onEditorialSort,
  filter,
  onFilter,
}: Props) {
  const [category, setCategory] = useState<PastCategory>("abc");
  // 「解き直し」「解説 AC」の一覧を出しているか（表の種類の切り替えの右に置く。覚えない）
  const [list, setList] = useState<PastList>(null);
  const [view, setView] = useState<PastView | null>(null);
  // view を頼んだときの表の種類と小分け（JOI の小分けを替えたとき、前の小分けの表を出さない）
  const [viewKey, setViewKey] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // 遅れて届いた古い結果で上書きしない
  const requestRef = useRef(0);
  // 頼む小分け（JOI のときだけ使う）
  const joi = joiKindOf(pastJoi);
  const key = category === "joi" ? `joi/${joi}` : category;

  async function read(next: PastCategory, nextJoi: JoiKind, refresh: boolean) {
    const request = ++requestRef.current;
    setLoading(true);
    setError(null);
    try {
      const result = await pastProblems(next, refresh, next === "joi" ? nextJoi : null);
      if (request === requestRef.current) {
        setView(result);
        setViewKey(next === "joi" ? `joi/${nextJoi}` : next);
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
    void read(category, joi, false);
  }, [key]);

  const shown = view && viewKey === key && view.category === category ? view : null;
  const showStatus = shown !== null && shown.userSource !== "none";
  // 絞り込み（Phase 40）。JOI の表は diff の欄を押せなくするだけで、入れた文字は消さない（足す条件 c）。
  // 表を読んでいる間は、AC 状況が要る状況も押せるままにする（表が届いてから決める）
  const hasDifficulty = tableHasDifficulty(category);
  const name = PAST_CATEGORIES.find(({ value }) => value === category)?.label;
  const resolved = shown ? resolveFilter(filter, { hasDifficulty, showStatus, name }) : null;
  const filtered = shown && resolved ? filterRows(shown, marks, resolved) : null;
  const statusUsable = shown === null || showStatus;
  const filterBar = (
    <div className="past-filter">
      <label className="past-filter-item">
        状況
        <select
          className="past-filter-input"
          value={filter.status}
          onChange={(event) => onFilter({ ...filter, status: event.target.value as StatusFilter })}
        >
          {STATUS_FILTERS.map(({ value, label }) => (
            <option key={value} value={value} disabled={statusDisabled(value, statusUsable)}>
              {label}
            </option>
          ))}
        </select>
      </label>
      <span className="past-filter-item">
        diff
        <input
          type="text"
          inputMode="numeric"
          className="past-filter-input past-filter-diff"
          aria-label="diff の下限"
          placeholder="下限"
          value={filter.min}
          disabled={!hasDifficulty}
          onChange={(event) => onFilter({ ...filter, min: event.target.value })}
        />
        〜
        <input
          type="text"
          inputMode="numeric"
          className="past-filter-input past-filter-diff"
          aria-label="diff の上限"
          placeholder="上限"
          value={filter.max}
          disabled={!hasDifficulty}
          onChange={(event) => onFilter({ ...filter, max: event.target.value })}
        />
      </span>
      <button
        type="button"
        className="past-refresh past-filter-clear"
        disabled={!canClear(filter)}
        onClick={() => onFilter(PAST_FILTER_DEFAULT)}
      >
        解除
      </button>
    </div>
  );
  // JOI の小分けの切り替え。押されて見えるのは、Rust 側が作った小分け（「その他」の回がなければ一次予選）
  const joiShown = shown?.joiKind ?? joi;
  const joiTabs = category === "joi" && (
    <div className="past-categories past-joi-kinds" role="tablist" aria-label="JOI の小分け">
      {joiKindsShown(shown?.joiOther ?? false).map(({ value, label }) => (
        <button
          key={value}
          type="button"
          role="tab"
          aria-selected={joiShown === value}
          className={`past-category ${joiShown === value ? "selected" : ""}`}
          onClick={() => onPastJoi(value)}
        >
          {label}
        </button>
      ))}
    </div>
  );
  // 表の種類の切り替えと、その右の「解き直し」（Phase 34。D-258）・「解説 AC」（Phase 37。D-261）
  const listTab = (value: Exclude<PastList, null>, label: string) => (
    <button
      type="button"
      role="tab"
      aria-selected={list === value}
      className={`past-category ${list === value ? "selected" : ""}`}
      onClick={() => setList(value)}
    >
      {label}
    </button>
  );
  const tabs = (
    <div className="past-categories" role="tablist">
      {PAST_CATEGORIES.map(({ value, label }) => (
        <button
          key={value}
          type="button"
          role="tab"
          aria-selected={list === null && category === value}
          className={`past-category ${list === null && category === value ? "selected" : ""}`}
          onClick={() => {
            setCategory(value);
            setList(null);
          }}
        >
          {label}
        </button>
      ))}
      {listTab("retry", "解き直し")}
      {listTab("editorial", "解説 AC")}
    </div>
  );
  if (list === "retry") {
    return (
      <div className="past-view">
        <div className="past-header">{tabs}</div>
        <RetryList marks={marks} busy={marksBusy} onSelectProblem={onSelectProblem} onRetry={onRetry} />
      </div>
    );
  }
  if (list === "editorial") {
    return (
      <div className="past-view">
        <div className="past-header">{tabs}</div>
        <EditorialList
          marks={marks}
          busy={marksBusy}
          sort={editorialSort}
          onSort={onEditorialSort}
          onSelectProblem={onSelectProblem}
          onRetry={onRetry}
        />
      </div>
    );
  }
  return (
    <div className="past-view">
      <div className="past-header">
        {tabs}
        <button type="button" className="past-refresh" disabled={loading} onClick={() => void read(category, joi, true)}>
          更新
        </button>
        {shown && <span className="past-count">{countText(shown, marks)}</span>}
        {resolved?.active && filtered && <span className="past-count">{filterCountText(resolved, filtered.count)}</span>}
        <span className="past-meta">{loading ? "読んでいます…" : shown ? sourceText(shown) : ""}</span>
      </div>
      {joiTabs}
      {filterBar}
      {resolved?.notices.map((notice) => (
        <p key={notice} className="past-note past-filter-note" role="status">
          {notice}
        </p>
      ))}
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
      {shown && filtered && shown.rows.length > 0 && filtered.rows.length === 0 && <p className="past-note">{NO_MATCH_TEXT}</p>}
      {shown && filtered && filtered.rows.length > 0 && (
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
              {filtered.rows.map(({ row, matches }) => (
                <tr key={row.contest}>
                  <th className="past-contest" scope="row">
                    {row.contest}
                  </th>
                  {row.cells.map((cell, index) =>
                    cell ? (
                      <td
                        key={shown.columns[index]}
                        className={`past-cell ${cellClass(cell, markOf(marks, cell.problem), retryOf(marks, cell.problem))}${
                          matches[index] ? "" : " past-dim"
                        }`}
                      >
                        <button
                          type="button"
                          className={category === "joi" ? "past-cell-button past-joi-label" : "past-cell-button"}
                          title={cellTitle(
                            cell,
                            showStatus,
                            markOf(marks, cell.problem),
                            retryOf(marks, cell.problem),
                            category,
                            memoOf(marks, cell.problem),
                          )}
                          style={category !== "joi" && cell.difficulty ? { color: ratingColor(cell.difficulty.value) } : undefined}
                          onClick={() => onSelectProblem({ contest: row.contest, task: cell.problem })}
                        >
                          {cellText(cell, category)}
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
