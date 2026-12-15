// 「過去問」の「JOI」の小分け（Phase 36。元の版の D-260。docs/windows-features-plan.md 19 章）。
// tests/pastJoi.test.ts で確かめるために、ここに置く
import type { JoiKind } from "../ipc/atcoderProblems";

// 小分けの並びと名前（F22 の 2。予選・二次予選は 1 つ）。どのコンテストが入るかは Rust 側（atcoder_problems.rs の joi_kind）が決める
export const JOI_KINDS: readonly { value: JoiKind; label: string }[] = [
  { value: "yo1", label: "一次予選" },
  { value: "yo", label: "予選・二次予選" },
  { value: "ho", label: "本選" },
  { value: "sc", label: "春合宿" },
  { value: "open", label: "JOI Open" },
  { value: "joig", label: "JOIG" },
  { value: "other", label: "その他" },
];

// 出す小分け。「その他」は、その回があるとき（other）だけ
export function joiKindsShown(other: boolean): readonly { value: JoiKind; label: string }[] {
  return other ? JOI_KINDS : JOI_KINDS.filter(({ value }) => value !== "other");
}

// 残した値から小分けを決める。知らない値・形の違う値は一次予選（F22 の 4）
export function joiKindOf(value: unknown): JoiKind {
  const found = JOI_KINDS.find((kind) => kind.value === value);
  return found ? found.value : "yo1";
}

// state.json の layout の pastJoi を戻す。文字列ならそのまま残し（知らない値でも、利用者が選び直すまで変えない）、ほかは null
export function restorePastJoi(layout: { pastJoi?: string | null }): string | null {
  return typeof layout.pastJoi === "string" ? layout.pastJoi : null;
}
