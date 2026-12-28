// タブの名前の出し方（TabBar.tsx から分けた。Phase 44。画面に依らないので、テストは tests/tabLabel.test.ts）

// 名前を決めるのに使う、タブの一部（useTabs.ts の Tab）
type NamedTab = { path: string; readOnly?: { location: string; place?: boolean } };

function baseName(path: string) {
  return path.slice(path.lastIndexOf("/") + 1);
}

// 読み取り専用のタブのキーは URI なので、名前はパーセントエンコードを戻して出す
function decodeName(name: string) {
  try {
    return decodeURIComponent(name);
  } catch {
    return name;
  }
}

function folderParts(path: string) {
  return path.includes("/") ? path.slice(0, path.lastIndexOf("/")).split("/") : [];
}

// 画面に出す場所（~/ の形か、ホームの外の絶対パス）のフォルダ。ホームの外の Windows のパスだけは \ で区切る
function locationFolders(location: string) {
  return location.startsWith("~/") || location.startsWith("/")
    ? folderParts(location)
    : folderParts(location.replaceAll("\\", "/"));
}

// 同じ名前のほかのタブと見分けられる、一番内側のフォルダの名前（D-191）。内側から順に、同じ深さ（内側から数えて）の
// フォルダの名前がほかのどのタブとも違うものを探す。その外にまだフォルダがあれば「…/」を付ける。
// 見分けられないときは、フォルダ全体（作業領域の直下なら「./」）
export function shortFolder(parts: string[], others: string[][]): string {
  for (let depth = 0; depth < parts.length; depth++) {
    const part = parts[parts.length - 1 - depth];
    if (others.every((other) => other[other.length - 1 - depth] !== part)) {
      return parts.length - 1 - depth > 0 ? `…/${part}` : part;
    }
  }
  return parts.length > 0 ? parts.join("/") : "./";
}

function nameOf(tab: NamedTab) {
  const name = baseName(tab.path);
  return tab.readOnly ? decodeName(name) : name;
}

// 同じ名前のファイルが複数開いているときは、見分けられるフォルダの名前を添える。
// - いつものタブ：いつものタブどうしで同じ名前のとき
// - 定義へのジャンプのタブ：添えない
// - 「ほかの探す場所」のタブ：どのタブとでも同じ名前のとき（違うコンテストの a.cpp を並べることが多い。Phase 44。足す条件 f）
export function tabLabel(tab: NamedTab, tabs: NamedTab[]): { name: string; folder: string | null } {
  const name = nameOf(tab);
  if (tab.readOnly && !tab.readOnly.place) {
    return { name, folder: null };
  }
  const placed = tab.readOnly?.place === true;
  const others = tabs.filter((t) => t !== tab && (placed || !t.readOnly) && nameOf(t) === name);
  if (others.length === 0) {
    return { name, folder: null };
  }
  const folders = (t: NamedTab) => (t.readOnly ? locationFolders(t.readOnly.location) : folderParts(t.path));
  return { name, folder: shortFolder(folders(tab), others.map(folders)) };
}
