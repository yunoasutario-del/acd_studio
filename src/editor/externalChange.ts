// 外部での変更の確認（D-038）の結果（小さな作業 2 の件 2。F28）。Rust の confirm.rs の ExternalChoice と同じ 3 つ。
// 「再読み込み」（既定）・「上書き」・「キャンセル」（Esc・×。何もしない）

export type ExternalChoice = "reload" | "overwrite" | "cancel";

// Rust から受け取った値を読む。"reload"・"overwrite" とぴったり同じときだけ、そのとおりにする。
// ほか（"cancel"・知らない値）は何もしない（上書きしない）
export function readExternalChoice(value: unknown): ExternalChoice {
  return value === "reload" || value === "overwrite" ? value : "cancel";
}
