// 言語サーバーから届いた文を、LSP の部品（@codemirror/lsp-client）に渡す前に直す（小さな作業 1 の件 7）

// clangd の「Included header … is not used directly」の知らせの code。clangd は --enable-config=false で
// 動かしている（D-210）ので、.clangd では止められない。画面の側で、この code の知らせだけを除く
const UNUSED_INCLUDES = "unused-includes";

// server（"clangd" など）から届いた文 text を、LSP の部品に渡す形にする。
// clangd の textDocument/publishDiagnostics からだけ、code が "unused-includes" の知らせを除く。
// ほかのサーバー・ほかの code・知らせでない文・形の違う文は、そのまま返す（除くものがなければ、文を変えない）
export function filterServerMessage(server: string, text: string): string {
  if (server !== "clangd") {
    return text;
  }
  let message: unknown;
  try {
    message = JSON.parse(text);
  } catch {
    return text;
  }
  if (typeof message !== "object" || message === null || Array.isArray(message)) {
    return text;
  }
  const { method, params } = message as { method?: unknown; params?: unknown };
  if (method !== "textDocument/publishDiagnostics" || typeof params !== "object" || params === null) {
    return text;
  }
  const diagnostics = (params as { diagnostics?: unknown }).diagnostics;
  if (!Array.isArray(diagnostics)) {
    return text;
  }
  const kept = diagnostics.filter(
    (diagnostic) =>
      !(typeof diagnostic === "object" && diagnostic !== null && (diagnostic as { code?: unknown }).code === UNUSED_INCLUDES),
  );
  if (kept.length === diagnostics.length) {
    return text;
  }
  return JSON.stringify({ ...message, params: { ...params, diagnostics: kept } });
}
