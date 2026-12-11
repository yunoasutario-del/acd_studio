// 言語サーバーから届いた文を LSP の部品に渡す前に直す所（src/editor/lspFilter.ts。小さな作業 1 の件 7。S1-07・足す条件 c）のテスト。
// 動かし方は logLinks.test.ts と同じ（node --test）。ファイルの場所と知らせの文は偽のもの
import { test } from "node:test";
import assert from "node:assert/strict";
import { filterServerMessage } from "../src/editor/lspFilter.ts";

const URI = "file:///work/abc999/a/main.cpp";

function diagnostic(code: string | number | undefined, message: string, source = "clangd") {
  return {
    range: { start: { line: 0, character: 0 }, end: { line: 0, character: 10 } },
    severity: 2,
    ...(code === undefined ? {} : { code }),
    source,
    message,
  };
}

const UNUSED = diagnostic("unused-includes", "Included header vector is not used directly (fix available)");
const ERROR = { ...diagnostic("undeclared_var_use", "Use of undeclared identifier 'x'"), severity: 1 };
const OTHER = diagnostic("-Wunused-variable", "Unused variable 'y'");
const NO_CODE = diagnostic(undefined, "なにかの知らせ");

function publish(diagnostics: unknown[]): string {
  return JSON.stringify({
    jsonrpc: "2.0",
    method: "textDocument/publishDiagnostics",
    params: { uri: URI, version: 3, diagnostics },
  });
}

function diagnosticsOf(text: string): unknown[] {
  return JSON.parse(text).params.diagnostics;
}

test("clangd の知らせのうち、code が unused-includes のものだけを除く", () => {
  const filtered = filterServerMessage("clangd", publish([UNUSED, ERROR, OTHER, NO_CODE, UNUSED]));
  assert.deepEqual(diagnosticsOf(filtered), [ERROR, OTHER, NO_CODE]);
  // ほかの所（uri・version など）はそのまま
  const parsed = JSON.parse(filtered);
  assert.equal(parsed.method, "textDocument/publishDiagnostics");
  assert.equal(parsed.params.uri, URI);
  assert.equal(parsed.params.version, 3);
  // 全部除くと、空の一覧（前の知らせを消すため、文そのものは渡す）
  assert.deepEqual(diagnosticsOf(filterServerMessage("clangd", publish([UNUSED]))), []);
});

test("clangd のほかの code の知らせは、そのまま通す（除くものがなければ、文を変えない）", () => {
  const text = publish([ERROR, OTHER, NO_CODE]);
  assert.equal(filterServerMessage("clangd", text), text);
  // code が似ているだけのもの・数の code も通す
  const similar = publish([diagnostic("unused-include", "x"), diagnostic("Unused-Includes", "y"), diagnostic(42, "z")]);
  assert.equal(filterServerMessage("clangd", similar), similar);
});

test("ほかのサーバー（rust-analyzer・basedpyright）の知らせは、code が unused-includes でもそのまま通す", () => {
  const text = publish([UNUSED, ERROR]);
  for (const server of ["rust-analyzer", "basedpyright"]) {
    assert.equal(filterServerMessage(server, text), text, server);
  }
});

test("知らせでない文・形の違う文は、そのまま通す", () => {
  const texts = [
    JSON.stringify({ jsonrpc: "2.0", id: 1, result: { capabilities: {} } }),
    JSON.stringify({ jsonrpc: "2.0", method: "window/logMessage", params: { type: 3, message: "unused-includes" } }),
    JSON.stringify({ jsonrpc: "2.0", method: "textDocument/publishDiagnostics", params: { uri: URI } }),
    JSON.stringify({ jsonrpc: "2.0", method: "textDocument/publishDiagnostics", params: { uri: URI, diagnostics: "x" } }),
    JSON.stringify([1, 2]),
    "null",
    "{ 形の壊れた文",
  ];
  for (const text of texts) {
    assert.equal(filterServerMessage("clangd", text), text, text);
  }
});
