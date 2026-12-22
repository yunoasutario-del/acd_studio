// ペインの大きさの初期値と下限（px）。初期値は 01 §13.3 の推定値（D-019）。
// 下限は作業 2 で決めた仮の値を、作業 7a でそのまま使うと決めた（D-081）。
// ウィンドウの最小サイズ（800 × 500。src-tauri/tauri.conf.json）は、下限の合計を満たす大きさにしている（D-049）
export const ACTIVITYBAR_WIDTH = 52;

export const SIDEBAR_WIDTH = 275;
export const SIDEBAR_MIN = 160;

export const RIGHT_COLUMN_WIDTH = 440;
export const RIGHT_COLUMN_MIN = 240;

// エディタの列の最小幅。ほかの列を広げても、これより狭くしない（D-017）
export const CENTER_MIN = 320;

// 上下に分けたペインの高さの下限
export const PANEL_MIN_HEIGHT = 80;

// 下部パネル・右下パネルの高さの初期値（作業の場所の高さに対する割合）。
// 左右で共通なので、始めは高い方を使う（F32 の 3。layout/workArea.ts）
export const BOTTOM_PANEL_RATIO = 0.3; // 7:3
export const BOTTOM_RIGHT_PANEL_RATIO = 3 / 8; // 5:3

// 下限の半分より小さくドラッグしたら折りたたむ
export function shouldCollapse(size: number, min: number) {
  return size < min / 2;
}

export function clamp(value: number, min: number, max: number) {
  return Math.min(Math.max(value, min), Math.max(min, max));
}

// 縦の境目の太さの合計（サイドバーの右と、作業の場所の中。1px ずつ）
export const SPLITTERS_WIDTH = 2;
