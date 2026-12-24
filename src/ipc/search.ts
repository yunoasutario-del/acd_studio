// フォルダ全体の検索（Rust 側は src-tauri/src/search.rs。Phase 12 作業 2。D-183）
import { invoke } from "@tauri-apps/api/core";
import type { Stamp } from "./workspace";

export type SearchQuery = {
  pattern: string;
  caseSensitive: boolean;
  wholeWord: boolean;
  regex: boolean;
};

// line・column は 1 から（column は行の中の UTF-16 の位置）。preview は見せる行、start・end はその中の当たりの位置
export type LineMatch = { line: number; column: number; preview: string; start: number; end: number };

export type FileMatches = { path: string; stamp: Stamp; matches: LineMatch[] };

export type SearchResult = {
  files: FileMatches[];
  total: number;
  // 上限（2,000 件）で止めた
  truncated: boolean;
  // 読まなかったファイルの数（大きすぎる・文字のファイルでない・読めない）
  skipped: number;
  // 新しい検索が始まったので、途中でやめた（使わない）
  cancelled: boolean;
};

// run は検索の番号（searchPlaces.ts の nextRun）。もっと新しい番号の検索が始まると、cancelled の結果になる
export function searchWorkspace(query: SearchQuery, run: number): Promise<SearchResult> {
  return invoke<SearchResult>("search_workspace", { query, run });
}

// 置換（Phase 12 作業 3。D-184）。targets は検索の結果のファイルと、そのときの更新日時と大きさ
export type ReplaceResult = {
  // 確認のダイアログでキャンセルした
  cancelled: boolean;
  replaced: number;
  files: string[];
  // 検索のあとで変わったので置き換えなかった
  changed: string[];
  // 読めない・書けないなどで置き換えられなかった
  failed: string[];
};

export function replaceInWorkspace(
  query: SearchQuery,
  replacement: string,
  targets: { path: string; stamp: Stamp }[],
): Promise<ReplaceResult> {
  return invoke<ReplaceResult>("replace_in_workspace", { query, replacement, targets });
}

export type UndoResult = { restored: string[]; changed: string[]; failed: string[] };

export function undoReplace(): Promise<UndoResult> {
  return invoke<UndoResult>("undo_replace");
}

// 「ほかの探す場所」（Rust 側は src-tauri/src/search_places.rs。Phase 44。F34）。場所は番号で指し、絶対パスは渡さない
export type PlaceKind = "file" | "folder";

export type PlaceView = {
  // 使い回されない番号
  id: number;
  name: string;
  // 画面に出す場所（ホームの中なら ~/ で始める）
  location: string;
  kind: PlaceKind;
  enabled: boolean;
  missing: boolean;
};

// notice は、一覧を読めなかったときの知らせ
export type PlacesView = { places: PlaceView[]; notice: string | null };

export function searchPlaces(): Promise<PlacesView> {
  return invoke<PlacesView>("search_places");
}

// added は足した数。already はもう一覧にあったもの、failed は足せなかったものの名前
export type AddedPlaces = PlacesView & { added: number; already: string[]; failed: string[] };

// OS の選ぶ画面を出して足す。キャンセルなら null
export function addSearchPlaces(kind: PlaceKind): Promise<AddedPlaces | null> {
  return invoke<AddedPlaces | null>("add_search_places", { kind });
}

export function setSearchPlaceEnabled(id: number, enabled: boolean): Promise<PlacesView> {
  return invoke<PlacesView>("set_search_place_enabled", { id, enabled });
}

export function removeSearchPlace(id: number): Promise<PlacesView> {
  return invoke<PlacesView>("remove_search_place", { id });
}

// 場所の中のファイルの当たり。FileMatches と違って path・stamp を持たない（置換に渡せないようにする。F34 の 7）。
// workspacePath は、開いているフォルダの中のファイルのときの相対パス（いつものタブで開く）
export type PlaceFile = { placePath: string; workspacePath: string | null; matches: LineMatch[] };

export type PlaceResult = {
  id: number;
  // notSearched：当たりが上限に達していたので、探していない
  status: "searched" | "notSearched" | "missing" | "unreadable";
  files: PlaceFile[];
  total: number;
  truncated: boolean;
  skipped: number;
  cancelled: boolean;
  // 大きすぎるので途中で止めたとき、それまでに見た数
  stopped: number | null;
  // 重なるので出さなかった所が、どこに出ているか
  inWorkspace: boolean;
  inPlaces: number[];
  // 場所の全部が、ほかに出ている
  allCovered: boolean;
};

// 1 つの場所を探す。run は、開いているフォルダの検索（searchWorkspace）と同じ番号
export function searchPlace(id: number, query: SearchQuery, run: number): Promise<PlaceResult> {
  return invoke<PlaceResult>("search_place", { id, query, run });
}

export function readSearchPlaceFile(id: number, path: string): Promise<{ content: string; location: string }> {
  return invoke("read_search_place_file", { id, path });
}
