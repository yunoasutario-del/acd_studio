// 「過去問」の「解き直し」の一覧（Phase 34。元の版の D-258。docs/windows-features-plan.md 17 章）の出し方。
// tests/retryRows.test.ts で確かめるために、ここに置く
import type { ProblemId } from "../ipc/problem";
import type { PastStatus, RetryInfo, RetryPlace, RetryView } from "../ipc/atcoderProblems";
import type { Marks, Solved } from "../ipc/problemMarks";

// 一覧の 1 行。info は Rust 側から届いた場所・diff・AC 状況（まだ届いていなければ null）
export type RetryRow = { problem: string; retry: string; solved?: Solved; info: RetryInfo | null };

const pad = (value: number, width: number) => String(value).padStart(width, "0");

// 手元の時刻の年月日（"YYYY-MM-DD"）。解き直しの印を付けた日に使う（F20 の 2。Rust 側が形を確かめる）
export function localDate(date: Date): string {
  return `${pad(date.getFullYear(), 4)}-${pad(date.getMonth() + 1, 2)}-${pad(date.getDate(), 2)}`;
}

// 印のある問題（自分の項目だけ）
function retryEntries(marks: Marks): [string, string][] {
  return Object.keys(marks).flatMap((problem) => {
    const retry = marks[problem].retry;
    return retry ? [[problem, retry] as [string, string]] : [];
  });
}

// 印のある問題の ID（ID の順）。一覧の情報を読み直すかを決めるのに使う
export function retryProblemIds(marks: Marks): string[] {
  return retryEntries(marks)
    .map(([problem]) => problem)
    .sort();
}

// 一覧の行：印のある問題を、付けた日の新しい順（同じ日は問題 ID の順）に並べる
export function retryRows(marks: Marks, view: RetryView | null): RetryRow[] {
  const infos = new Map(view?.problems.map((info) => [info.problem, info]) ?? []);
  return retryEntries(marks)
    .sort(([a, aOn], [b, bOn]) => (aOn === bOn ? (a < b ? -1 : a > b ? 1 : 0) : aOn < bOn ? 1 : -1))
    .map(([problem, retry]) => ({ problem, retry, solved: marks[problem].solved, info: infos.get(problem) ?? null }));
}

// 問題の場所の文字：「ABC990 C / ARC980 C」。場所がなければ問題 ID（17 章の足す条件 g）
export function placeText(places: RetryPlace[], problem: string): string {
  if (places.length === 0) {
    return problem;
  }
  return places.map((place) => `${place.contest.toUpperCase()} ${place.index}`).join(" / ");
}

// AC 状況の文字。AC 状況の保存がなければ「—」
export function statusText(status: PastStatus | null | undefined, hasStatus: boolean): string {
  if (!hasStatus) {
    return "—";
  }
  return status === "ac" ? "AC" : status === "tried" ? "提出あり" : "未提出";
}

// 自力・解説の記録の文字
export function solvedText(solved: Solved | undefined): string {
  return solved === "self" ? "自力" : solved === "editorial" ? "解説" : "—";
}

// 行を押したときに出す問題。場所があれば最初の場所。なければ問題 ID の最後の _ より前をコンテストにする（決まらなければ null）。
// 「解説 AC」の一覧（Phase 37。editorialRows.ts）の行でも使うので、問題 ID と情報だけを受け取る
export function rowProblem(row: Pick<RetryRow, "problem" | "info">): ProblemId | null {
  const first = row.info?.places[0];
  if (first) {
    return { contest: first.contest, task: row.problem };
  }
  const index = row.problem.lastIndexOf("_");
  if (index <= 0 || index === row.problem.length - 1) {
    return null;
  }
  return { contest: row.problem.slice(0, index), task: row.problem };
}
