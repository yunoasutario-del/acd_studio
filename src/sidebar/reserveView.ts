// 「コンテストを作る」の予約（Windows 版の Phase 41。docs/windows-features-plan.md 25 章・F30）の、決め方と表示の文。
// tests/reserveView.test.ts で確かめるため、ここに置く（時刻は UNIX 時間の秒。時計は PC の時計）
import type { Reservation, ReserveEvent, ScaffoldEvent } from "../ipc/scaffold";
import { formatDuration, formatStart, type Period } from "../panels/contestClockView.ts";

// 予約できるのは、開始までこの秒数以内（ちょうどは予約できる側。Rust 側の reserve::WINDOW_SECONDS と同じ）
export const WINDOW_SECONDS = 24 * 3600;

export type CreateDecision = { kind: "create" } | { kind: "reserve"; start: number } | { kind: "tooFar"; start: number };

// 「作る」を押したときに、作るか・予約のボタンを出すか・先すぎるかを決める。
// 開催期間が読めないとき（null）・始まっている・終わったときは、今までどおり作る（決めたこと 1・2）
export function decideCreate(period: Period | null, now: number): CreateDecision {
  if (period === null || now >= period.start) {
    return { kind: "create" };
  }
  if (period.start - now > WINDOW_SECONDS) {
    return { kind: "tooFar", start: period.start };
  }
  return { kind: "reserve", start: period.start };
}

// 段の文：開始前で予約できるとき
export function reservableText(contest: string, start: number): string {
  return `${contest} は開始前です（開始は ${formatStart(start)}、日本時間）`;
}

// 段の文：開始まで 24 時間より先のとき（一覧は読まない）
export function tooFarText(contest: string, start: number): string {
  return `${contest} の開始は ${formatStart(start)}（日本時間）です。予約できるのは開始の 24 時間前からです`;
}

// 予約の今の段階
export type ReservationStage =
  | { kind: "waiting" }
  | { kind: "busy" }
  | { kind: "listing"; attempt: number }
  | { kind: "retrying"; attempt: number; of: number; wait: number }
  | { kind: "creating"; total: number; index: number | null };

export type ActiveReservation = Reservation & { stage: ReservationStage; late: number };

export function startReservation(reservation: Reservation): ActiveReservation {
  return { ...reservation, stage: { kind: "waiting" }, late: 0 };
}

// 予約の経過を受け取る
export function reserveStep(current: ActiveReservation, event: ReserveEvent): ActiveReservation {
  switch (event.type) {
    case "due":
      return { ...current, late: event.late, stage: { kind: "listing", attempt: 1 } };
    case "busy":
      return { ...current, stage: { kind: "busy" } };
    case "listing":
      return { ...current, stage: { kind: "listing", attempt: event.attempt } };
    case "retrying":
      return { ...current, stage: { kind: "retrying", attempt: event.attempt, of: event.of, wait: event.wait } };
  }
}

// 作り始めたあとの経過を受け取る
export function scaffoldStep(current: ActiveReservation, event: ScaffoldEvent): ActiveReservation {
  switch (event.type) {
    case "listed":
      return { ...current, stage: { kind: "creating", total: event.total, index: null } };
    case "started":
      return { ...current, stage: { kind: "creating", total: event.total, index: event.index } };
    case "finished":
      return current;
  }
}

// ツールバーの文とボタン（待っている間・読み直しの間は「取り消す」、作り始めたあとは「止める」）
export type BadgeView = { text: string; button: "cancel" | "stop" };

export function badgeView(current: ActiveReservation, now: number): BadgeView {
  const contest = current.contest;
  const stage = current.stage;
  switch (stage.kind) {
    case "waiting":
      return {
        text:
          now < current.start
            ? `予約 ${contest}：開始まで ${formatDuration(current.start - now)}`
            : `予約 ${contest}：まもなく作り始めます`,
        button: "cancel",
      };
    case "busy":
      return { text: `${contest}：ほかのコンテストを作り終えるのを待っています`, button: "cancel" };
    case "listing":
      return {
        text:
          stage.attempt > 1
            ? `${contest} の問題の一覧を読んでいます（${stage.attempt} 回目）`
            : `${contest} の問題の一覧を読んでいます`,
        button: "cancel",
      };
    case "retrying":
      return {
        text: `${contest}：一覧をまだ読めません。${stage.wait} 秒あとに読み直します（${stage.attempt} / ${stage.of}）`,
        button: "cancel",
      };
    case "creating":
      return {
        text: `${contest} を作っています ${stage.index === null ? 0 : stage.index + 1} / ${stage.total}`,
        button: "stop",
      };
  }
}

// 遅れて作ったとき（PC が眠っていたなど）の文。1 分より短ければ出さない（決めたこと 4）
export function lateText(late: number): string | null {
  if (late < 60) {
    return null;
  }
  return `開始を ${Math.floor(late / 60)} 分過ぎてから作りました`;
}
