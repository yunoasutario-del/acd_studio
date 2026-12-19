// AtCoder Problems（kenkoooo.com。非公式のサービス）のデータ（Phase 24。D-241・D-242。Rust 側は src-tauri/src/atcoder_problems.rs）
import { invoke } from "@tauri-apps/api/core";

// 難易度。value は 400 未満を直した整数。experimental は試験的な推定（「?」を付ける）
export type Difficulty = { value: number; experimental: boolean };

export type DifficultiesView = {
  // 難易度のある問題だけ（問題 ID → 難易度）
  values: Record<string, Difficulty>;
  // 読めなかった理由（保存してあるものを使ったときも入る）
  error: string | null;
};

// 問題の難易度。AtCoder Problems のデータを、保存から 24 時間は読み直さずに使う。AtCoder の ID は送らない
export function problemDifficulties(problems: string[]): Promise<DifficultiesView> {
  return invoke<DifficultiesView>("problem_difficulties", { problems });
}

// ---- 過去問の表（Phase 24 作業 2。src-tauri/src/atcoder_problems.rs の PastView） ----

// 表の種類（Phase 36 で JOI、小さな作業 2 の件 6 で AWC〔元の版の D-255〕を足した。F28）
export type PastCategory = "abc" | "arc" | "agc" | "awc" | "joi";

// JOI の小分け（Phase 36。元の版の D-260。Rust の JoiKind）。yo1 一次予選・yo 予選／二次予選・ho 本選・sc 春合宿・open JOI Open・joig JOIG・other その他
export type JoiKind = "yo1" | "yo" | "ho" | "sc" | "open" | "joig" | "other";

// AC 状況。ac は AC した、tried は AC していない提出がある
export type PastStatus = "ac" | "tried";

export type PastCell = {
  problem: string;
  difficulty: Difficulty | null;
  status: PastStatus | null;
  // 問題の記号（A・Ex・K1・anagram など。JOI の表のますに出す。Phase 36）
  index: string;
};

export type PastRow = {
  contest: string;
  // columns と同じ並び。その記号の問題がなければ null
  cells: (PastCell | null)[];
};

export type PastView = {
  category: string;
  // 列の記号（A・B・…・H・Ex。F2 は F のすぐあと）
  columns: string[];
  // コンテストの開始の新しい順
  rows: PastRow[];
  acCount: number;
  problemCount: number;
  // AC 状況に使った ID の出どころ（ID そのものは返らない）
  userSource: "settings" | "login" | "none";
  // 読めなかった理由（保存してあるもので表を出したときも入る）
  errors: string[];
  // 提出を 20 回で読み切れなかった（続きは次の「更新」で読む）
  truncated: boolean;
  // JOI の表のとき、作った小分け（JOI でなければ null。「その他」の回がないのに「その他」を頼むと一次予選。Phase 36）
  joiKind: JoiKind | null;
  // JOI の表のとき、「その他」の回があるか（Phase 36）
  joiOther: boolean;
};

// 過去問の表。AtCoder の ID を AtCoder Problems に送るのは、これ（表を開いたとき・「更新」）だけ。
// refresh なら、データのファイルを 24 時間を待たずに読み直し、提出も 1 分を待たずに読む。
// joi は JOI の表の小分け（JOI のときだけ使う。Phase 36）
export function pastProblems(category: PastCategory, refresh: boolean, joi: JoiKind | null = null): Promise<PastView> {
  return invoke<PastView>("past_problems", { category, joi, refresh });
}

// ---- 解き直しの一覧（Phase 34。元の版の D-258。src-tauri/src/atcoder_problems.rs の RetryView） ----

// 問題の場所（コンテストと、その中の記号）
export type RetryPlace = { contest: string; index: string };

export type RetryInfo = {
  problem: string;
  // 過去問の表の種類（ABC・ARC・AGC・JOI）のコンテストだけ。なければ最初の 1 つ。保存がなければ空
  places: RetryPlace[];
  difficulty: Difficulty | null;
  status: PastStatus | null;
};

export type RetryView = {
  // 問題 ID の順
  problems: RetryInfo[];
  // contest-problem.json の保存があるか（ないときは場所を出せない。過去問の表を一度開くと読む）
  hasPlaces: boolean;
  // AC 状況の保存があるか
  hasStatus: boolean;
};

// 解き直しの一覧の情報。保存してある AtCoder Problems のデータと AC 状況だけで作り、読みに行かない（F20 の 6）
export function retryProblems(problems: string[]): Promise<RetryView> {
  return invoke<RetryView>("retry_problems", { problems });
}
