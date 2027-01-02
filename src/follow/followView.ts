// 右下の「追跡」の表の出し方（Phase 31。元の版の D-253・D-254。docs/windows-features-plan.md 13 章）。
// 画面の部品（FollowPanel.tsx）と App から使う小さな関数。tests/followView.test.ts で確かめる
import type { CellState, FollowCell, FollowOutcome, FollowRow, FollowTable, StandingsOutcome } from "../ipc/submit";

// 順位表を読み始めてから、次に読めるまで（決めたこと 10）。「更新」と、開き直したときの読み直し（Phase 45）で共通
export const REFRESH_COOLDOWN_MS = 10_000;

// 右下のタブ（決めたこと 5：覚えない。起動したときは「提出結果」）
export type BottomTab = "submissions" | "follow";

// 画面に出している追跡の表（コンテストごと）
export type FollowState = {
  table: FollowTable | null;
  // 順位表を読んだ時刻（ミリ秒）
  readAtMs: number | null;
  // 最後に読もうとしたときの失敗の理由
  error: string | null;
  // コンテストが始まる前なので読まなかった
  notStarted: boolean;
  // ログインしていないので読めなかった
  notLoggedIn: boolean;
};

const NOT_STARTED: FollowState = { table: null, readAtMs: null, error: null, notStarted: true, notLoggedIn: false };

// 前の表（なければ空）
function kept(previous: FollowState | null): FollowState {
  return {
    table: previous?.table ?? null,
    readAtMs: previous?.readAtMs ?? null,
    error: null,
    notStarted: false,
    notLoggedIn: false,
  };
}

// 「追跡」の「更新」の結果から、出すものを決める。ログインしていない・失敗なら、前の表を残す
export function followAfterRead(previous: FollowState | null, outcome: FollowOutcome): FollowState {
  switch (outcome.kind) {
    case "read":
      return { table: outcome.table, readAtMs: outcome.readAtMs, error: null, notStarted: false, notLoggedIn: false };
    case "notStarted":
      return NOT_STARTED;
    case "notLoggedIn":
      return { ...kept(previous), notLoggedIn: true };
    case "failed":
      return { ...kept(previous), error: outcome.message };
  }
}

// サイドバーの「コンテスト」の読みで届いた順位表の結果から、出すものを決める（届かなければ前のまま。AC31-03）。
// 届いたときは「自分の提出」を読めた（ログインしている）ので、ログインの案内は消す
export function followFromStandings(
  previous: FollowState | null,
  outcome: StandingsOutcome | null | undefined,
): FollowState | null {
  if (!outcome) {
    return previous;
  }
  switch (outcome.kind) {
    case "read":
      return { table: outcome.follow, readAtMs: outcome.readAtMs, error: null, notStarted: false, notLoggedIn: false };
    case "notStarted":
      return NOT_STARTED;
    case "failed":
      return { ...kept(previous), error: outcome.message };
  }
}

// 「更新」を押せるか（前に読み始めた時刻から 10 秒たったか）
export function canRefresh(startedAt: number | null, now: number): boolean {
  return startedAt === null || now - startedAt >= REFRESH_COOLDOWN_MS;
}

// 「追跡」が見えているか（右下を開いていて、タブが「追跡」）と、問題文の欄の問題のコンテスト
export type FollowPlace = { shown: boolean; contest: string | null };

// 「追跡」が見えるようになったとき・見えたままコンテストが変わったときに、順位表を自分で読むか
// （Phase 45。計画書 29 章。Phase 31 の決めたこと 10 を変えた）。決まった間隔では読まない。
// 始まる前なら順位表を読まないことは、「更新」と同じく Rust 側が決める
export function followAutoRead({
  previous,
  current,
  state,
  startedAt,
  now,
  loggedIn,
  loading,
}: {
  previous: FollowPlace;
  current: FollowPlace;
  // current のコンテストの、今出している表
  state: FollowState | null;
  // 前に読み始めた時刻（「更新」も含む）
  startedAt: number | null;
  now: number;
  loggedIn: boolean;
  loading: boolean;
}): boolean {
  if (!current.shown || current.contest === null || !loggedIn || loading || !canRefresh(startedAt, now)) {
    return false;
  }
  const readAt = state?.readAtMs ?? null;
  if (!previous.shown) {
    // サイドバーの「コンテスト」の読みで届いたばかりの表があれば、読み直さない
    return canRefresh(readAt, now);
  }
  return previous.contest !== current.contest && readAt === null;
}

// 「提出結果」を出すとき（提出・送らなかったとき）のタブ（AC31-07。決めたこと 7）
export function tabOnShowSubmissions(_current: BottomTab): BottomTab {
  return "submissions";
}

// 経過時間（秒）を m:ss に（60 分を超えても分で数える。公式の順位表の書き方と同じかは、CP3 で見る）
export function elapsedText(secs: number | null): string {
  if (secs === null) {
    return "";
  }
  const minutes = Math.floor(secs / 60);
  const seconds = secs % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

// 得点（整数ならそのまま）
export function scoreText(score: number): string {
  return Number.isInteger(score) ? String(score) : String(Math.round(score * 100) / 100);
}

// 1 つのます：出す文字と、その下の小さな文字
export function cellView(cell: FollowCell): { kind: CellState; text: string; sub: string | null } {
  switch (cell.state) {
    case "accepted":
      return {
        kind: "accepted",
        text: elapsedText(cell.elapsedSecs),
        sub: cell.penalty > 0 ? `(+${cell.penalty})` : null,
      };
    case "tried":
      // 誤答に数えない提出（コンパイルエラーなど）だけのときは、提出の回数
      return { kind: "tried", text: `−${cell.penalty > 0 ? cell.penalty : cell.count}`, sub: null };
    case "pending":
      return { kind: "pending", text: "…", sub: null };
    case "empty":
      return { kind: "empty", text: "", sub: null };
  }
}

// 「#」の列（提出のある行だけ。ほかは「—」。D-254）
export function groupRankText(row: FollowRow): string {
  return row.groupRank === null ? "—" : String(row.groupRank);
}

// 公式の順位の列
export function officialRankText(row: FollowRow): string {
  return row.rank === null ? "—" : String(row.rank);
}

// 名前の列（自分には「（自分）」を添える。決めたこと 3）
export function userLabel(row: FollowRow): string {
  return row.me ? `${row.user}（自分）` : row.user;
}

// 得点の欄の代わりに出す文（順位表にいない・提出がない。AC31-04）。出さなければ null
export function rowNote(row: FollowRow): string | null {
  if (!row.found) {
    return "この順位表にいません";
  }
  return row.submitted ? null : "提出なし";
}

// 合計の時間の列
export function totalTimeText(row: FollowRow): string {
  return row.elapsedSecs === null ? "—" : elapsedText(row.elapsedSecs);
}

// 追跡するユーザーが 0 人のときの案内（AC31-08）。いれば null
export function followGuide(table: FollowTable): string | null {
  return table.followCount === 0
    ? "追跡するユーザーはいません。設定の「追跡」で ID を足すと（1 行に 1 人、30 人まで）、ここに並びます。"
    : null;
}

// 「perf」の列の見出しと値にマウスを乗せたときの文（小さな作業 3。計画書 26 章）
export const PERFORMANCE_TIP = "予想 perf（近似）";

// 「perf」の列を出すか（AHC・Rated でないコンテストなどでは、列の代わりに理由を出す）
export function showsPerformance(table: FollowTable): boolean {
  return table.performanceNote === null;
}

// 「perf」の列：出す文字・マウスを乗せたときの文・色を付ける値。提出のない人・順位表にいない人は「—」
export function performanceView(row: FollowRow): { text: string; tip: string | null; value: number | null } {
  if (row.performance === null) {
    return { text: "—", tip: null, value: null };
  }
  return {
    text: String(row.performance),
    tip: row.rated
      ? PERFORMANCE_TIP
      : `${PERFORMANCE_TIP}。Unrated の参加なので、Rated の人の中に入れたときの順位で計算`,
    value: row.performance,
  };
}
