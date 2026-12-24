// 検索の番号と、「ほかの探す場所」（Phase 44。F34。docs/windows-features-plan.md 28 章）の出し方の計算。
// 画面（React）に依らないものだけを置く（テストは tests/searchPlaces.test.ts）

let lastRun = 0;

// 新しい検索の番号。Rust 側は、大きい番号ほど新しい検索と見なし、小さい番号の検索だけをやめる（足す条件 a）。
// フォルダを開き直すと検索の画面は作り直されるので、番号は画面の外（ここ）で数える。窓を読み直しても前より大きくなるように、時刻から始める
export function nextRun(now: number): number {
  lastRun = Math.max(lastRun + 1, now);
  return lastRun;
}
