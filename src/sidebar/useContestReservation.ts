// 「コンテストを作る」の予約の状態（Windows 版の Phase 41。docs/windows-features-plan.md 25 章・F30）。
// App が持つ（段を閉じても、フォルダの段が作り直されても消えない）。待つのは Rust のスレッドで、時計だけを見る。
// アプリの中だけに持ち、ファイルに残さない（AC41-06）
import { useEffect, useRef, useState } from "react";
import {
  cancelReservation,
  mainFile,
  reserveContest,
  runReservedContest,
  stopScaffold,
  type ContestCreated,
} from "../ipc/scaffold";
import { reserveStep, scaffoldStep, startReservation, type ActiveReservation } from "./reserveView.ts";

// 予約の結果（段に出す）。seq は、同じ結果を 2 回出さないための通し番号
export type ReservationResult =
  | { seq: number; kind: "done"; created: ContestCreated; late: number }
  | { seq: number; kind: "error"; contest: string; message: string };

type Options = {
  // 作り終えた。first は、作れた最初の問題の main（なければ null）
  onCreated: (first: string | null) => void;
  // 作り終えた・作れなかった（段を開く）
  onFinished: () => void;
  // 知らせ（別のフォルダを開いたので取り消した、など）
  onNotice: (message: string) => void;
  // 開いているフォルダが替わるたびに増える数
  workspaceSeq: number;
};

export function useContestReservation({ onCreated, onFinished, onNotice, workspaceSeq }: Options) {
  const [active, setActive] = useState<ActiveReservation | null>(null);
  const [result, setResult] = useState<ReservationResult | null>(null);
  const activeRef = useRef<ActiveReservation | null>(null);
  activeRef.current = active;
  const seqRef = useRef(0);
  // 最新の受け取り先（予約の間に App が描き直されても、古い関数を呼ばない）
  const handlers = useRef({ onCreated, onFinished, onNotice });
  handlers.current = { onCreated, onFinished, onNotice };

  // 別のフォルダを開いたら、予約を取り消して知らせる（作る先が、予約したときのフォルダと違ってしまうため）
  const lastSeq = useRef(workspaceSeq);
  useEffect(() => {
    if (lastSeq.current === workspaceSeq) {
      return;
    }
    lastSeq.current = workspaceSeq;
    const current = activeRef.current;
    if (current !== null) {
      setActive(null);
      void cancelReservation().catch(() => {});
      if (current.stage.kind === "creating") {
        void stopScaffold().catch(() => {});
      }
      handlers.current.onNotice("別のフォルダを開いたので、予約を取り消しました");
    }
  }, [workspaceSeq]);

  // 予約する。断られたら、その理由を返す（予約は 1 つだけ、など）。予約できたら null
  async function reserve(contest: string): Promise<string | null> {
    let reservation;
    try {
      reservation = await reserveContest(contest);
    } catch (e) {
      return String(e);
    }
    const generation = reservation.generation;
    const mine = (current: ActiveReservation | null) => current !== null && current.generation === generation;
    setActive(startReservation(reservation));
    runReservedContest(
      generation,
      (event) => setActive((current) => (mine(current) ? reserveStep(current!, event) : current)),
      (event) => setActive((current) => (mine(current) ? scaffoldStep(current!, event) : current)),
    )
      .then((outcome) => {
        setActive((current) => (mine(current) ? null : current));
        if (outcome.cancelled || outcome.created === null) {
          return;
        }
        seqRef.current += 1;
        setResult({ seq: seqRef.current, kind: "done", created: outcome.created, late: outcome.late });
        const first = outcome.created.packages.find((package_) => package_.error === null);
        handlers.current.onCreated(first ? mainFile(first) : null);
        handlers.current.onFinished();
      })
      .catch((e) => {
        setActive((current) => (mine(current) ? null : current));
        seqRef.current += 1;
        setResult({ seq: seqRef.current, kind: "error", contest, message: String(e) });
        handlers.current.onFinished();
      });
    return null;
  }

  // 取り消す（待っている間・読み直しの間）
  function cancel() {
    setActive(null);
    void cancelReservation().catch(() => {});
  }

  // 止める（作り始めたあと。今の問題を取り終えたところで止まる）
  function stop() {
    void stopScaffold().catch(() => {});
  }

  return { active, result, reserve, cancel, stop };
}
