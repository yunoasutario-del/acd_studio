// 読み取り専用のタブのキー。
// - 作業領域の外の標準ライブラリ・依存クレートのソース（Phase 3b-2 作業 5。D-133）：rust-analyzer などが返した file: の URI
// - 検索の「ほかの探す場所」のファイル（Phase 44。F34）：place://<場所の番号>/<場所からの相対パス>
// 作業領域のファイルのタブのキーは作業領域のルートからの相対パス。相対パスが file:// や place:// で始まることはない
// （空の要素〔//〕を含まない）ので、これで見分ける
export function isReadOnlyKey(key: string): boolean {
  return key.startsWith("file://") || key.startsWith("place://");
}

// 「ほかの探す場所」のファイルのキー。タブの名前はパーセントエンコードを戻して出すので、名前の % や # も符号にしておく
// （「a%20b.cpp」が「a b.cpp」にならない。足す条件 e）。場所の番号は使い回されないので、外した場所のタブとまざらない（足す条件 c）
export function placeKey(id: number, path: string): string {
  return `place://${id}/${path.split("/").map(encodeURIComponent).join("/")}`;
}

// 読み直した中身を、タブに入れ直すか。shown は今のタブの中身（開いていなければ null）。
// 変わっていなければ入れ直さない（スクロールの位置などを残す）
export function needsFreshText(shown: string | null, text: string): boolean {
  return shown !== text;
}
