// 右下の「追跡」のタブ（Phase 31。元の版の D-253・D-254。docs/windows-features-plan.md 13 章）。
// 問題文の欄の問題のコンテストについて、自分と追跡するユーザーの順位・得点・問題ごとの AC 状況・予想 perf（小さな作業 3。いちばん右の列）を、順位表から出す。
// 読むのは「更新」（順位表だけを 1 回。押してから 10 秒は押せない）と、サイドバーの「コンテスト」の読み（App が結果を渡す）のときだけ。
// タブを開いただけでは読まない（決めたこと 10）。並びと「#」は Rust 側が決める（D-254）
import { useEffect, useState } from "react";
import { ratingColor } from "../sidebar/standingsView";
import {
  canRefresh,
  cellView,
  followGuide,
  groupRankText,
  officialRankText,
  PERFORMANCE_TIP,
  performanceView,
  REFRESH_COOLDOWN_MS,
  rowNote,
  scoreText,
  showsPerformance,
  totalTimeText,
  userLabel,
  type FollowState,
} from "./followView";

type Props = {
  // 問題文の欄の問題のコンテスト。なければ null
  contest: string | null;
  // そのコンテストの、今出している表（まだ読んでいなければ null）
  state: FollowState | null;
  loggedIn: boolean;
  // 「更新」で読んでいる
  loading: boolean;
  onRefresh: () => void;
  onLogin: () => void;
  onOpenSettings: () => void;
};

function clock(ms: number): string {
  const date = new Date(ms);
  return [date.getHours(), date.getMinutes(), date.getSeconds()].map((n) => String(n).padStart(2, "0")).join(":");
}

function FollowPanel({ contest, state, loggedIn, loading, onRefresh, onLogin, onOpenSettings }: Props) {
  // 最後に「更新」を押した時刻（10 秒の待ちに使う。アプリを開いている間だけ）
  const [pressedAt, setPressedAt] = useState<number | null>(null);
  const [, setTick] = useState(0);

  // 待ちが終わったら、ボタンを押せるように描き直す
  useEffect(() => {
    if (pressedAt === null) {
      return;
    }
    const left = pressedAt + REFRESH_COOLDOWN_MS - Date.now();
    if (left <= 0) {
      return;
    }
    const timer = setTimeout(() => setTick((n) => n + 1), left);
    return () => clearTimeout(timer);
  }, [pressedAt]);

  function refresh() {
    const now = Date.now();
    if (!canRefresh(pressedAt, now)) {
      return;
    }
    setPressedAt(now);
    onRefresh();
  }

  if (!contest) {
    return (
      <div className="follow-body">
        <p className="contest-note">
          問題文の欄で問題を選ぶと、そのコンテストの順位表から、自分と追跡するユーザーの AC 状況を出します。
        </p>
      </div>
    );
  }

  const table = state?.table ?? null;
  const waiting = !canRefresh(pressedAt, Date.now());
  const showLogin = state?.notLoggedIn || (!loggedIn && table === null);
  const guide = table ? followGuide(table) : null;
  const showPerformance = table !== null && showsPerformance(table);
  return (
    <div className="follow-body">
      <div className="follow-head">
        <span className="follow-title">{contest} の追跡</span>
        <span className="follow-meta">
          {loading ? "読んでいます…" : state?.readAtMs ? `${clock(state.readAtMs)} に読みました` : ""}
        </span>
        <button
          type="button"
          className="contest-refresh"
          disabled={loading || waiting}
          title={waiting ? "押してから 10 秒は押せません" : "順位表を読み直します"}
          onClick={refresh}
        >
          更新
        </button>
      </div>
      {showLogin && (
        <div className="contest-login">
          <p className="contest-note">順位表を読むには、ログインが要ります。</p>
          <button type="button" className="settings-button" onClick={onLogin}>
            ログイン
          </button>
        </div>
      )}
      {state?.notStarted && <p className="contest-note">コンテストが始まる前なので、順位表は読みません。</p>}
      {state?.error && (
        <p className="contest-error" role="alert">
          順位表：{state.error}
        </p>
      )}
      {!state && !showLogin && (
        <p className="contest-note">
          「更新」を押すと、順位表を読みます（サイドバーの「コンテスト」で読んだときも、ここが新しくなります）。
        </p>
      )}
      {guide && (
        <p className="contest-note">
          {guide}{" "}
          <button type="button" className="follow-settings" onClick={onOpenSettings}>
            設定を開く
          </button>
        </p>
      )}
      {table && !table.meKnown && <p className="contest-note">自分の ID が分からないので、自分の行は出していません。</p>}
      {table && table.rows.length > 0 && table.performanceNote && <p className="contest-note">{table.performanceNote}</p>}
      {table && table.rows.length > 0 && (
        <div className="follow-scroll">
          <table className="follow-table">
            <thead>
              <tr>
                <th className="follow-num">#</th>
                <th className="follow-user">ユーザー</th>
                <th className="follow-num">順位</th>
                <th className="follow-num">得点</th>
                <th className="follow-num">誤答</th>
                <th className="follow-num">時間</th>
                {table.tasks.map((task) => (
                  <th key={task.task} className="follow-cell" title={task.task}>
                    {task.label}
                  </th>
                ))}
                {showPerformance && (
                  <th className="follow-num" title={PERFORMANCE_TIP}>
                    perf
                  </th>
                )}
              </tr>
            </thead>
            <tbody>
              {table.rows.map((row) => {
                const note = rowNote(row);
                const performance = performanceView(row);
                return (
                  <tr key={row.user.toLowerCase()} className={row.me ? "follow-me" : undefined}>
                    <td className="follow-num">{groupRankText(row)}</td>
                    <td
                      className="follow-user"
                      style={row.rating !== null ? { color: ratingColor(row.rating) } : undefined}
                    >
                      {userLabel(row)}
                    </td>
                    <td className="follow-num">{officialRankText(row)}</td>
                    {note ? (
                      <td className="follow-note" colSpan={3}>
                        {note}
                      </td>
                    ) : (
                      <>
                        <td className="follow-num">{scoreText(row.score)}</td>
                        <td className="follow-num">{row.penalty}</td>
                        <td className="follow-num">{totalTimeText(row)}</td>
                      </>
                    )}
                    {row.cells.map((cell, index) => {
                      const view = cellView(cell);
                      return (
                        <td key={table.tasks[index]?.task ?? index} className={`follow-cell follow-${view.kind}`}>
                          {view.text}
                          {view.sub && <span className="follow-sub">{view.sub}</span>}
                        </td>
                      );
                    })}
                    {showPerformance && (
                      <td
                        className="follow-num"
                        title={performance.tip ?? undefined}
                        style={performance.value !== null ? { color: ratingColor(performance.value) } : undefined}
                      >
                        {performance.text}
                      </td>
                    )}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

export default FollowPanel;
