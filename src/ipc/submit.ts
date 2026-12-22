// AtCoder のログインと提出のコマンドの呼び出し（Rust 側は src-tauri/src/session.rs・submit.rs。Phase 6。D-147・D-148）
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { ProblemId } from "./problem";
import type { Target } from "./workspace";

// ログインの状態。userName は、ログインの窓か提出のフォームで確かめたもの（起動し直すと、次に確かめるまで null）
export type SessionView = {
  loggedIn: boolean;
  userName: string | null;
  // ログインの窓で失敗したときの理由
  error: string | null;
};

// 判定（状態の JSON から。AtCoder のジャッジの値）
export type Judge = {
  // 判定中
  waiting: boolean;
  // ページの表記（例：AC、WA、WJ。判定中は進み具合が入ることがある）
  label: string;
  // 表記の英語名（例：Accepted）
  title: string | null;
  score: string | null;
  timeMs: number | null;
  memoryKib: number | null;
};

// rejected：受け付けられなかった、unknownId：受け付けられたが ID が分からない、waiting：判定待ち、
// judging：判定中、done：確定、unreadable：読めなかった（「更新」で読み直せる）
export type SubmissionState = "rejected" | "unknownId" | "waiting" | "judging" | "done" | "unreadable";

export type SubmissionView = {
  // このアプリの中での番号（「更新」に使う）
  key: number;
  contest: string;
  task: string;
  taskTitle: string;
  // 送った時刻（UNIX 時間のミリ秒）
  timeMs: number;
  language: string;
  // 作業領域のルートからのパス
  file: string;
  submissionId: number | null;
  state: SubmissionState;
  // 判定を読み続けている
  tracking: boolean;
  judge: Judge | null;
  message: string | null;
  detailUrl: string | null;
  listUrl: string;
};

// 「提出」の結果。送らなかったもの（outOfPeriod・notLoggedIn・refused）は、
// 「コードをコピーして公式の提出ページを開く」に使うファイルと注意を持つ
export type SubmitOutcome =
  | { kind: "outOfPeriod"; start: string; end: string; file: string; warnings: string[]; submitUrl: string }
  | { kind: "notLoggedIn"; message: string; file: string; warnings: string[]; submitUrl: string }
  | { kind: "refused"; reason: string; file: string; warnings: string[]; submitUrl: string }
  | { kind: "cancelled" }
  // dialogSkipped は、確認のダイアログを省いたときの、サンプルテストのケースの数（D-162）
  | { kind: "sent"; submission: SubmissionView; dialogSkipped?: number };

// ログインの窓を開く（済んだかどうかは onSession で届く）
export function atcoderLogin(): Promise<void> {
  return invoke("atcoder_login");
}

export function atcoderSession(): Promise<SessionView> {
  return invoke<SessionView>("atcoder_session");
}

// Keychain の値を消す（サーバーには何も送らない）
export function atcoderLogout(): Promise<SessionView> {
  return invoke<SessionView>("atcoder_logout");
}

// 提出する。確認のダイアログは Rust 側が出し、「提出する」のときだけ送る
export function atcoderSubmit(target: Target, problem: ProblemId): Promise<SubmitOutcome> {
  return invoke<SubmitOutcome>("atcoder_submit", {
    target,
    contest: problem.contest,
    task: problem.task,
  });
}

// このアプリを起動してから出した提出（新しい順）
export function atcoderSubmissions(): Promise<SubmissionView[]> {
  return invoke<SubmissionView[]>("atcoder_submissions");
}

// 「更新」：判定を読み直す（まだ判定中なら、また追う）
export function refreshSubmission(key: number): Promise<SubmissionView> {
  return invoke<SubmissionView>("atcoder_refresh_submission", { key });
}

// 公式の提出のページを既定のブラウザで開く
export function openSubmitPage(problem: ProblemId): Promise<void> {
  return invoke("open_submit_page", { contest: problem.contest, task: problem.task });
}

// 「コードをコピーして公式の提出ページを開く」でコピーする中身（Phase 27）。file は作業領域からのパス。
// C++ の main.cpp なら、提出と同じく `#include "…"` のヘッダーを展開したもの。Rust の bin のソースと Python の main.py も、提出と同じく展開したもの
// （Phase 28〜30）。ほかはファイルのまま。note は、展開しなかったときの理由（Python で、処理系がない・main.py に構文の誤りがある。Phase 30）
export type CopySource = { source: string; note: string | null };

export function submitSource(file: string): Promise<CopySource> {
  return invoke<CopySource>("submit_source", { file });
}

// 提出の詳細（submissionId があるとき）か、自分の提出の一覧を、既定のブラウザで開く
export function openSubmissionPage(contest: string, submissionId: number | null): Promise<void> {
  return invoke("open_submission_page", { contest, submissionId });
}

// サイドバーの「コンテスト」（Phase 18 作業 4。D-218）。問題ごとの提出状況
export type TaskStatus = {
  task: string;
  // 例：「A」。問題の一覧にない問題は空
  label: string;
  title: string;
  // AC の提出がある
  accepted: boolean;
  // いちばん新しい提出の判定と ID（提出がなければ null）
  last: string | null;
  lastId: number | null;
  count: number;
};

export type ContestStatus = {
  contest: string;
  tasks: TaskStatus[];
  // 読んだ時刻（UNIX 時間のミリ秒）
  readAtMs: number;
  // 上限のページまで読んでも続きがあった
  truncated: boolean;
  pages: number;
  // 順位表の結果（Phase 21。D-230）
  standings: StandingsOutcome | null;
};

// 自分の結果（Phase 21）
export type MyResult = {
  // 全体の順位
  rank: number;
  // Rated 内の順位（同順位は平均。Unrated の参加なら、Rated の人の中に入れたときの順位）
  ratedRank: number;
  rated: boolean;
};

export type TaskDifficulty = {
  task: string;
  // 予想 diff（出せなければ null）
  difficulty: number | null;
};

export type StandingsSummary = {
  // 参加していなければ null
  mine: MyResult | null;
  // 予想 perf（近似）。出さないときは null
  performance: number | null;
  tasks: TaskDifficulty[];
  // 予想 perf・予想 diff を出さない理由
  note: string | null;
  fixed: boolean;
};

// 追跡の表（Phase 31。D-253・D-254）。Rust 側の standings.rs の FollowTable と同じ形
export type FollowTask = {
  task: string;
  // 問題の記号（A など）
  label: string;
};

// accepted：得点がある・pending：判定待ち（欄の名前は推測）・tried：出したが得点がない・empty：出していない
export type CellState = "accepted" | "pending" | "tried" | "empty";

export type FollowCell = {
  state: CellState;
  score: number;
  // AC までの経過時間（秒）。得点がなければ null
  elapsedSecs: number | null;
  // 誤答の数
  penalty: number;
  // 提出の回数
  count: number;
};

export type FollowRow = {
  user: string;
  me: boolean;
  // 順位表にいる
  found: boolean;
  // 提出がある
  submitted: boolean;
  // 公式の順位（提出があるときだけ）
  rank: number | null;
  // 追跡の表の中の順位（D-254。提出のある行だけ）
  groupRank: number | null;
  rating: number | null;
  score: number;
  penalty: number;
  elapsedSecs: number | null;
  // Rated の参加（順位表にいなければ false）
  rated: boolean;
  // 予想 perf（近似。小さな作業 3）。出さないときは null
  performance: number | null;
  cells: FollowCell[];
};

export type FollowTable = {
  tasks: FollowTask[];
  rows: FollowRow[];
  // 自分の ID が分かった
  meKnown: boolean;
  // 設定の追跡するユーザーの数
  followCount: number;
  // 予想 perf を出さない理由。あれば「perf」の列を出さない（小さな作業 3）
  performanceNote: string | null;
};

export type StandingsOutcome =
  | { kind: "read"; summary: StandingsSummary; follow: FollowTable; readAtMs: number }
  | { kind: "notStarted" }
  | { kind: "failed"; message: string };

// 「追跡」の「更新」の結果（Phase 31）
export type FollowOutcome =
  | { kind: "read"; table: FollowTable; readAtMs: number }
  | { kind: "notStarted" }
  | { kind: "notLoggedIn" }
  | { kind: "failed"; message: string };

// 順位表だけを 1 回読み、追跡の表を作る（Phase 31。「追跡」の「更新」）。ログインしていなければ読まない。
// 始まる前なら順位表を読まない。追跡するユーザーは、Rust 側が settings.json から読む
export function contestStandings(contest: string): Promise<FollowOutcome> {
  return invoke<FollowOutcome>("contest_standings", { contest });
}

export type StatusOutcome =
  | { kind: "read"; status: ContestStatus }
  | { kind: "notLoggedIn" }
  | { kind: "failed"; message: string };

// 「自分の提出」のページを読み、問題ごとに数える。続けて順位表を読み、順位・予想 perf・予想 diff を計算する（Phase 21）
export function contestStatus(contest: string): Promise<StatusOutcome> {
  return invoke<StatusOutcome>("contest_status", { contest });
}

// コンテストの開催期間（Phase 22。ツールバーの残り時間）。トップをログインなしで読み、Rust 側がアプリを開いている間は覚える。
// refresh は、残り時間が 0 になったとき（延長に備えて 1 回だけ読み直す）。時刻は UNIX 時間の秒
export type ContestPeriod = { contest: string; name: string; start: number; end: number };

export function contestPeriod(contest: string, refresh: boolean): Promise<ContestPeriod> {
  return invoke<ContestPeriod>("contest_period", { contest, refresh });
}

// 開始の通知（Phase 22）：残り時間を出している、始まる前のコンテストを Rust に伝える（なくなったら null）。
// 待つのは Rust のスレッドで、時計だけを見る（AtCoder は読まない）
export function watchContestStart(contest: string | null): Promise<void> {
  return invoke("watch_contest_start", { contest });
}

// ログインの状態が変わった（ログインの窓・提出のとき）
export function onSession(handler: (view: SessionView) => void): Promise<UnlistenFn> {
  return listen<SessionView>("atcoder-session", (event) => handler(event.payload));
}

// 提出の判定が変わった
export function onSubmission(handler: (view: SubmissionView) => void): Promise<UnlistenFn> {
  return listen<SubmissionView>("atcoder-submission", (event) => handler(event.payload));
}
