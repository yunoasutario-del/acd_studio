// 問題・コンテストのパッケージを作る（Phase 7a。D-151。Rust 側は src-tauri/src/scaffold.rs）
import { Channel, invoke } from "@tauri-apps/api/core";
import type { ProblemId } from "./problem";
import type { Target } from "./workspace";
import type { Restarted } from "../panels/restart";
import { describeRandom, type RandomPrograms } from "../panels/randomPrograms";

// 1 問のパッケージを作った結果。パスは作業領域のルートからの相対パス
export type PackageResult = {
  task: string;
  // パッケージのフォルダ（例：abc480/abc480_a）
  path: string;
  // 新しく作ったファイル
  created: string[];
  // すでにあったので、そのままにしたファイル
  existed: string[];
  // すでにあって中身が違うので、書かなかったサンプル
  differed: string[];
  // 作れなかった理由。作れたら null
  error: string | null;
  // input! を入れたか（Phase 15 作業 4。D-198。入れる設定で main.rs を新しく書いたときだけ）
  input: string | null;
  // 作ったあとに開くファイル（例：abc480/abc480_a/src/main.rs、C++ なら abc480/abc480_a/main.cpp、Python なら main.py）
  main: string;
  // 生成器と愚直解（examples/gen.*・naive.*。Phase 35。D-259）。古い形の結果では、ないことがある（18 章の足す条件 a）
  random?: RandomPrograms;
};

export type ProblemCreated = {
  // 作った .cargo/config.toml（すでにあれば空）
  configCreated: string[];
  package: PackageResult;
};

export type ContestCreated = {
  contest: string;
  configCreated: string[];
  // 問題ごとの結果（一覧の順。止めたら、そこまで）
  packages: PackageResult[];
  // 一覧の問題の数
  total: number;
  // 途中で止めた
  stopped: boolean;
};

// コンテストを作っている間の知らせ。index は 0 から
export type ScaffoldEvent =
  | { type: "listed"; total: number }
  | { type: "started"; index: number; total: number; task: string }
  | { type: "finished"; result: PackageResult };

// 選択欄で選んだ問題のパッケージを作る。言語は settings.json の problem.language（Phase 16 作業 3。D-208）。
// すでにあるファイルは変えない
export function createProblemPackage(id: ProblemId): Promise<ProblemCreated> {
  return invoke<ProblemCreated>("create_problem_package", { ...id });
}

// 「白紙から解き直す」の確認（Phase 34。D-258）。パッケージが決まった形でなければ、聞かずに断る（エラー）。
// 「解き直す」を押したときだけ true
export function askRestartPackage(target: Target): Promise<boolean> {
  return invoke<boolean>("ask_restart_package", { target });
}

// 白紙から解き直す：main を old/ に写し、パッケージの言語のテンプレートで書き直す。stamp は手元の日時（"YYYYMMDD-HHMMSS"）
export function restartPackage(target: Target, stamp: string): Promise<Restarted> {
  return invoke<Restarted>("restart_package", { target, stamp });
}

// 前に作ったパッケージに、生成器と愚直解を置く（Phase 35。D-259）。すでにあるファイルは変えない
export function createRandomPrograms(target: Target): Promise<RandomPrograms> {
  return invoke<RandomPrograms>("create_random_programs", { target });
}

// コンテストの問題をすべて作る。終わるまで（止めたら、そこまでで）返らない。経過は onEvent で受け取る
// 言語は settings.json の problem.language（D-208）
export function createContestPackages(
  contest: string,
  onEvent: (event: ScaffoldEvent) => void,
): Promise<ContestCreated> {
  const channel = new Channel<ScaffoldEvent>();
  channel.onmessage = onEvent;
  return invoke<ContestCreated>("create_contest_packages", { contest, onEvent: channel });
}

// コンテストの問題を作るのを止める（今の問題を取り終えたところで止まる）
export function stopScaffold(): Promise<void> {
  return invoke<void>("stop_scaffold");
}

// ---- 「コンテストを作る」の予約（Windows 版の Phase 41。docs/windows-features-plan.md 25 章。Rust 側は src-tauri/src/reserve.rs） ----

// 予約（1 つだけ。アプリの中だけに持つ）。start は開始の時刻（UNIX 時間の秒）
export type Reservation = { generation: number; contest: string; start: number };

// 予約の経過。作り始めたあとの問題ごとの経過は ScaffoldEvent
export type ReserveEvent =
  | { type: "due"; late: number }
  | { type: "busy" }
  | { type: "listing"; attempt: number }
  | { type: "retrying"; attempt: number; of: number; wait: number; error: string };

// 予約の結果。取り消したら cancelled。late は、開始の 1 秒後から何秒過ぎて作り始めたか
export type ReserveOutcome = { cancelled: boolean; late: number; created: ContestCreated | null };

// 予約する（すぐ返る）。開始の時刻は、先に contestPeriod で読んで覚えたもの。もう予約があるときなどは断る（エラー）
export function reserveContest(contest: string): Promise<Reservation> {
  return invoke<Reservation>("reserve_contest", { contest });
}

// 予約を進める。開始の 1 秒後まで待って作る。終わるまで（取り消したら、そこで）返らない
export function runReservedContest(
  generation: number,
  onProgress: (event: ReserveEvent) => void,
  onEvent: (event: ScaffoldEvent) => void,
): Promise<ReserveOutcome> {
  const progress = new Channel<ReserveEvent>();
  progress.onmessage = onProgress;
  const channel = new Channel<ScaffoldEvent>();
  channel.onmessage = onEvent;
  return invoke<ReserveOutcome>("run_reserved_contest", { generation, onProgress: progress, onEvent: channel });
}

// 予約を取り消す（作り始めたあとは stopScaffold）
export function cancelReservation(): Promise<void> {
  return invoke<void>("cancel_reservation");
}

// 作ったパッケージで開くファイル（Rust は src/main.rs、C++ は main.cpp、Python は main.py）
export function mainFile(result: PackageResult): string {
  return result.main;
}

// 1 問の結果を短く説明する（例：「ファイルを 8 件作りました」）
export function describePackage(result: PackageResult): string {
  if (result.error !== null) {
    return `作れませんでした：${result.error}`;
  }
  const parts: string[] = [];
  if (result.created.length > 0) {
    parts.push(`ファイルを ${result.created.length} 件作りました`);
  }
  if (result.existed.length > 0) {
    parts.push(`${result.existed.length} 件はすでにありました`);
  }
  if (result.differed.length > 0) {
    const names = result.differed.map((file) => file.slice(file.lastIndexOf("/") + 1));
    parts.push(`${names.join("、")} は中身が違うので書いていません`);
  }
  if (result.input !== null) {
    parts.push(result.input);
  }
  const random = describeRandom(result.random);
  if (random !== null) {
    parts.push(random);
  }
  return parts.join("。");
}

// 雛形のファイル（アプリのフォルダの templates/main.rs・templates/dependencies.toml・main.cpp・main.py）があるか
// （Phase 13 作業 3。D-188。Python は Phase 19 作業 3。D-223）
export type TemplateFiles = { mainRs: boolean; dependencies: boolean; mainCpp: boolean; mainPy: boolean };

export function templateFiles(): Promise<TemplateFiles> {
  return invoke<TemplateFiles>("template_files");
}

// テンプレートのフォルダを Finder で開く（なければ空のフォルダを作る）
export function openTemplatesFolder(): Promise<void> {
  return invoke("open_templates_folder");
}

// C++ の自作のライブラリのフォルダ（アプリのフォルダの libraries/cpp/）を開く（なければ空のフォルダを作る。Phase 27）
export function openLibraryFolder(): Promise<void> {
  return invoke("open_library_folder");
}

// Rust の自作のライブラリのフォルダ（アプリのフォルダの libraries/rust/）を開く（なければ空のフォルダを作る。Phase 29。AC29-01）
export function openRustLibraryFolder(): Promise<void> {
  return invoke("open_rust_library_folder");
}

// Python の自作のモジュールのフォルダ（アプリのフォルダの libraries/python/）を開く（なければ空のフォルダを作る。Phase 30。AC30-01）
export function openPythonLibraryFolder(): Promise<void> {
  return invoke("open_python_library_folder");
}

// 問題の Cargo.toml の [dependencies] に写して使う行（`mylib = { path = "…/libraries/rust/mylib" }`。`/` 区切り。Phase 29）
export function rustLibraryDependency(): Promise<string> {
  return invoke<string>("rust_library_dependency");
}
