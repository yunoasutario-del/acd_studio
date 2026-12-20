// ツールバーの右端の残り時間（Phase 22。元の版の D-238。docs/windows-features-plan.md 5 章の決めたこと 4〜6）の、
// 表示の形と決め方。tests/contestClockView.test.ts で確かめるため、ここに置く（時刻は UNIX 時間の秒）

export type Period = { contest: string; name: string; start: number; end: number };

// 残り 5 分（300 秒）を切ったら注意の色
export const WARN_SECONDS = 300;

const two = (n: number) => String(n).padStart(2, "0");

// 1 時間未満は「分:秒」、24 時間未満は「時:分:秒」、24 時間以上は「… 日 時:分:秒」
export function formatDuration(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  if (days > 0) {
    return `${days} 日 ${hours}:${two(minutes)}:${two(secs)}`;
  }
  if (hours > 0) {
    return `${hours}:${two(minutes)}:${two(secs)}`;
  }
  return `${minutes}:${two(secs)}`;
}

// 今の表示。終わったあとは null（何も出さない）
export type ClockView = { text: string; warn: boolean } | null;

export function clockView(period: Period, now: number): ClockView {
  if (now < period.start) {
    return { text: `開始まで ${formatDuration(period.start - now)}`, warn: false };
  }
  if (now < period.end) {
    const left = period.end - now;
    return { text: `残り ${formatDuration(left)}`, warn: left < WARN_SECONDS };
  }
  return null;
}

// 日本時間の「年-月-日」と「時:分」
function jst(seconds: number): { date: string; time: string } {
  const d = new Date((seconds + 9 * 3600) * 1000);
  return {
    date: `${d.getUTCFullYear()}-${two(d.getUTCMonth() + 1)}-${two(d.getUTCDate())}`,
    time: `${two(d.getUTCHours())}:${two(d.getUTCMinutes())}`,
  };
}

// 開始の日時（日本時間。例：2026-10-26 21:00）。予約の段の文に使う（Phase 41）
export function formatStart(seconds: number): string {
  const at = jst(seconds);
  return `${at.date} ${at.time}`;
}

// マウスを乗せたときの開催期間（日本時間。PC のタイムゾーンに依らない）。例：2026-10-26 21:00〜22:40
export function formatPeriod(start: number, end: number): string {
  const from = jst(start);
  const to = jst(end);
  return from.date === to.date
    ? `${from.date} ${from.time}〜${to.time}`
    : `${from.date} ${from.time}〜${to.date} ${to.time}`;
}

// 残り時間が 0 になったときに、1 回だけ読み直すか（延長に備える。5 章の決めたこと 5）。
// fetchedAt は読んだ時刻。読んだときにもう終わっていたものと、読み直したあとは読み直さない
export function needsRefresh(period: Period, fetchedAt: number, now: number, refreshed: boolean): boolean {
  return !refreshed && fetchedAt < period.end && now >= period.end;
}

// 開始の通知（Phase 22。D-239）のために Rust に伝えるコンテスト。始まる前のものだけ（ほかは null）
export function startWatchTarget(period: Period | null, now: number): string | null {
  return period !== null && now < period.start ? period.contest : null;
}

// どのコンテストの時間を出すか。選択欄で「一覧」を押したコンテスト（listed）があればそれ、なければ今の問題のコンテスト
export function clockContest(problemContest: string | null, listed: string | null): string | null {
  const chosen = listed?.trim();
  if (chosen) {
    return chosen;
  }
  return problemContest?.trim() || null;
}
