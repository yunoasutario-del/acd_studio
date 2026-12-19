import { useEffect, useRef, useState, type FormEvent } from "react";
import {
  createContestPackages,
  describePackage,
  mainFile,
  stopScaffold,
  type ContestCreated,
  type PackageResult,
} from "../ipc/scaffold";
import { contestPeriod } from "../ipc/submit";
import { decideCreate, lateText, reservableText, tooFarText, type ActiveReservation } from "./reserveView.ts";
import type { ReservationResult } from "./useContestReservation";

// 「コンテストを作る」（Phase 7a。D-151、docs/phase7/01-pre-start.md §3.3）。ファイル一覧の上の段に出す。
// コンテスト ID を入れて「作る」を押すと、問題の一覧を読み、問題ごとのパッケージを作業領域の直下に作る。
// 予約（Windows 版の Phase 41。docs/windows-features-plan.md 25 章）：「作る」を押したら先に開催期間（トップ。覚えていれば読まない）を見て、
// 開始まで 24 時間以内の開始前なら、一覧を読まずに「開始したら作る（予約）」を出す。読めない・始まっている・終わったときは今までどおり作る

const nowSeconds = () => Math.floor(Date.now() / 1000);

type Phase =
  | { kind: "idle" }
  // 開催期間を見ている
  | { kind: "checking"; contest: string }
  // 開始前で、予約できる
  | { kind: "reservable"; contest: string; start: number }
  // 開始まで 24 時間より先
  | { kind: "tooFar"; contest: string; start: number }
  // 予約した
  | { kind: "reserved"; contest: string }
  // total は一覧を読むまで null。current は今取っている問題
  | {
      kind: "running";
      contest: string;
      total: number | null;
      current: { index: number; task: string } | null;
      results: PackageResult[];
      stopping: boolean;
    }
  // late は、予約で作ったとき開始の 1 秒後から何秒過ぎて作り始めたか（手で作ったときは 0）
  | { kind: "done"; created: ContestCreated; late: number }
  | { kind: "error"; message: string };

type Props = {
  // 閉じている（作っている途中でも、閉じて続けられる）
  hidden: boolean;
  // 入力欄の初めの値（今の問題のコンテスト）
  initialContest: string;
  // 作り終えた（止めたときも）。first は、作れた最初の問題の src/main.rs（なければ null）
  onCreated: (first: string | null) => void;
  onClose: () => void;
  // 今の予約（なければ null）と、予約の結果（新しく来たら段に出す）
  reservation: ActiveReservation | null;
  reservationResult: ReservationResult | null;
  // 予約する。断られたら理由、予約できたら null
  onReserve: (contest: string) => Promise<string | null>;
};

function Results({ results }: { results: PackageResult[] }) {
  return (
    <ul className="contest-creator-results">
      {results.map((result) => (
        <li key={result.task} className={result.error !== null ? "failed" : undefined}>
          <span className="contest-creator-task">{result.task}</span>
          {describePackage(result)}
        </li>
      ))}
    </ul>
  );
}

// 終わったときの 1 行
function summary(created: ContestCreated): string {
  const made = created.packages.filter((result) => result.error === null).length;
  const head = `${created.contest}：${created.total} 問のうち ${made} 問を作りました`;
  return created.stopped ? `${head}（途中で止めました）` : head;
}

function ContestCreator({
  hidden,
  initialContest,
  onCreated,
  onClose,
  reservation,
  reservationResult,
  onReserve,
}: Props) {
  const [contest, setContest] = useState(initialContest);
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  const running = phase.kind === "running";
  const busy = running || phase.kind === "checking";
  const inputRef = useRef<HTMLInputElement>(null);

  // 予約の結果が来たら、段に出す（手で作っている途中なら、その表示を消さない）
  const shownResult = useRef<number | null>(null);
  useEffect(() => {
    if (reservationResult === null || shownResult.current === reservationResult.seq) {
      return;
    }
    shownResult.current = reservationResult.seq;
    setPhase((current) => {
      if (current.kind === "running" || current.kind === "checking") {
        return current;
      }
      return reservationResult.kind === "done"
        ? { kind: "done", created: reservationResult.created, late: reservationResult.late }
        : { kind: "error", message: `${reservationResult.contest}：${reservationResult.message}` };
    });
  }, [reservationResult]);

  // 開いたら、入力欄に移る
  useEffect(() => {
    if (!hidden) {
      inputRef.current?.focus();
    }
  }, [hidden]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    const id = contest.trim();
    if (!id || busy) {
      return;
    }
    // 先に開催期間を見る（トップをログインなしで 1 回。覚えていれば読まない）。読めなければ今までどおり作る
    setPhase({ kind: "checking", contest: id });
    const period = await contestPeriod(id, false).catch(() => null);
    const decision = decideCreate(period, nowSeconds());
    if (decision.kind === "reserve") {
      setPhase({ kind: "reservable", contest: id, start: decision.start });
      return;
    }
    if (decision.kind === "tooFar") {
      setPhase({ kind: "tooFar", contest: id, start: decision.start });
      return;
    }
    setPhase({
      kind: "running",
      contest: id,
      total: null,
      current: null,
      results: [],
      stopping: false,
    });
    try {
      const created = await createContestPackages(id, (event) => {
        setPhase((current) => {
          if (current.kind !== "running") {
            return current;
          }
          switch (event.type) {
            case "listed":
              return { ...current, total: event.total };
            case "started":
              return {
                ...current,
                total: event.total,
                current: { index: event.index, task: event.task },
              };
            case "finished":
              return { ...current, current: null, results: [...current.results, event.result] };
          }
        });
      });
      setPhase({ kind: "done", created, late: 0 });
      const first = created.packages.find((result) => result.error === null);
      onCreated(first ? mainFile(first) : null);
    } catch (e) {
      setPhase({ kind: "error", message: String(e) });
    }
  }

  async function reserve(target: string) {
    const refused = await onReserve(target);
    setPhase(refused === null ? { kind: "reserved", contest: target } : { kind: "error", message: refused });
  }

  function stop() {
    setPhase((current) => (current.kind === "running" ? { ...current, stopping: true } : current));
    stopScaffold().catch(() => {});
  }

  return (
    <div className="contest-creator" hidden={hidden}>
      <form className="contest-creator-form" onSubmit={(event) => void submit(event)}>
        <input
          ref={inputRef}
          className="contest-creator-input"
          value={contest}
          placeholder="コンテスト ID（例：abc480）"
          aria-label="作るコンテストの ID"
          spellCheck={false}
          disabled={busy}
          onChange={(event) => setContest(event.target.value)}
        />

        {running ? (
          <button
            type="button"
            className="run-button contest-creator-button"
            aria-disabled={phase.stopping}
            onClick={stop}
          >
            {phase.stopping ? "止めています…" : "止める"}
          </button>
        ) : (
          <button
            type="submit"
            className="run-button contest-creator-button"
            aria-disabled={phase.kind === "checking"}
          >
            {phase.kind === "checking" ? "確かめています…" : "作る"}
          </button>
        )}
        <button
          type="button"
          className="file-tree-action"
          title="閉じる"
          aria-label="閉じる"
          onClick={onClose}
        >
          ×
        </button>
      </form>
      {phase.kind === "running" && (
        <>
          <div className="contest-creator-status">
            {phase.total === null
              ? `${phase.contest} の問題の一覧を読んでいます…`
              : phase.current
                ? `${phase.current.index + 1} / ${phase.total}：${phase.current.task}`
                : `${phase.results.length} / ${phase.total}`}
          </div>
          <Results results={phase.results} />
        </>
      )}
      {phase.kind === "reservable" && (
        <>
          <div className="contest-creator-status">{reservableText(phase.contest, phase.start)}</div>
          {reservation !== null && reservation.contest === phase.contest ? (
            <div className="contest-creator-note">予約しています（ツールバーで取り消せます）</div>
          ) : (
            <button
              type="button"
              className="run-button contest-creator-reserve"
              onClick={() => void reserve(phase.contest)}
            >
              開始したら作る（予約）
            </button>
          )}
        </>
      )}
      {phase.kind === "tooFar" && (
        <div className="contest-creator-status">{tooFarText(phase.contest, phase.start)}</div>
      )}
      {phase.kind === "reserved" && (
        <div className="contest-creator-status">
          {reservation !== null && reservation.contest === phase.contest
            ? `${phase.contest} を予約しました。開始の 1 秒後に作り始めます（ツールバーで取り消せます。アプリを閉じると予約は消えます）`
            : `${phase.contest} の予約を取り消しました`}
        </div>
      )}
      {phase.kind === "done" && (
        <>
          <div className="contest-creator-status">{summary(phase.created)}</div>
          {lateText(phase.late) !== null && <div className="contest-creator-note">{lateText(phase.late)}</div>}
          {phase.created.configCreated.length > 0 && (
            <div className="contest-creator-note">
              {phase.created.configCreated.join("、")} を作りました（ビルドの置き場所を共有する）
            </div>
          )}
          <Results results={phase.created.packages} />
        </>
      )}
      {phase.kind === "error" && (
        <div className="contest-creator-status failed" role="alert">
          {phase.message}
        </div>
      )}
    </div>
  );
}

export default ContestCreator;
