// 設定2（VS Code 風の設定の画面。Phase 26。元の版の D-246。docs/windows-features-plan.md 8 章）の項目の表と、
// 「設定の検索」の絞り方・右をスクロールしたときの今の分類の決め方。tests/settingsItems.test.ts で確かめるために、ここに置く。
// キーの行と色の行は、画面が keybindings.ts・appearance.ts から作って渡す（node のテストでは偽の行を渡す）
// node のテストからも読めるように、拡張子を付ける（tsconfig の allowImportingTsExtensions）
import { SETTINGS_SECTIONS, type Section } from "./notifySettings.ts";

export type SettingsItemId =
  | "indentRainbow"
  | "fullWidthSpace"
  | "errorLens"
  | "breadcrumbs"
  | "editorFontSize"
  | "problemFontSize"
  | "settingsUi"
  | "problemButtons"
  | "problemLanguage"
  | "fillInput"
  | "mainLoop"
  | "testBeforeSubmit"
  | "confirmDialog"
  | "notifyJudge"
  | "notifyContestStart"
  | "pastUser"
  | "followUsers"
  | "interpreter"
  | "snippets"
  | "templates";

// 設定2に縦に並べる 1 つの項目：太字の名前・説明・settings.json の名前（ないものは null）
export type SettingsItem = {
  id: SettingsItemId;
  section: Section;
  label: string;
  description: string;
  json: string | null;
};

// 並びは、分類の中で上から出す順。キー・色の分類は、行（KeyRow・ColorRow）で出す
export const SETTINGS_ITEMS: SettingsItem[] = [
  {
    id: "indentRainbow",
    section: "view",
    label: "インデントの色分け",
    description: "インデントの段に色を付けます。",
    json: "editor.indentRainbow",
  },
  {
    id: "fullWidthSpace",
    section: "view",
    label: "全角スペースの強調",
    description: "エディタの全角スペースに、色と枠を付けます（コメント・文字列の中も）。",
    json: "editor.fullWidthSpace",
  },
  {
    id: "errorLens",
    section: "view",
    label: "診断のある行の表示",
    description: "診断（エラー・警告）のある行に、色とメッセージを出します。",
    json: "editor.errorLens",
  },
  {
    id: "breadcrumbs",
    section: "view",
    label: "パンくずリスト",
    description: "エディタの上に、パンくずリスト（ファイルの場所）を出します。",
    json: "editor.breadcrumbs",
  },
  {
    id: "editorFontSize",
    section: "view",
    label: "エディタの文字の大きさ",
    description: "8〜32 の整数（px）。数を打ったときは、欄を離れるか Enter で当てます。",
    json: "editor.fontSize",
  },
  {
    id: "problemFontSize",
    section: "view",
    label: "問題文の文字の大きさ",
    description: "8〜32 の整数（px）。数を打ったときは、欄を離れるか Enter で当てます。",
    json: "problem.fontSize",
  },
  {
    id: "settingsUi",
    section: "view",
    label: "設定の画面",
    description:
      "設定1は窓に重ねる画面（「保存」で書きます）、設定2はこの中央のタブの画面（変えるとすぐ書きます）。次に設定を開くときから効きます。",
    json: "editor.settingsUi",
  },
  {
    id: "problemButtons",
    section: "problem",
    label: "見出しに出すボタン",
    description:
      "問題文の欄の見出しの行に出すボタン。出さないものは「…」の一覧に入ります。「この問題を作る」は、選択欄で選んだ問題のときだけ出ます。",
    json: "problem.buttons",
  },
  {
    id: "problemLanguage",
    section: "problem",
    label: "問題を作るときの言語",
    description: "「コンテストを作る」「この問題を作る」は、この言語で作ります。",
    json: "problem.language",
  },
  {
    id: "fillInput",
    section: "problem",
    label: "問題を作るときに input! を入れておく",
    description:
      "「コンテストを作る」「この問題を作る」で、テンプレートの solve() の input!（C++・Python は入力のコード）を、問題文から作ったものにしておきます。すでにあるファイルは変えません。",
    json: "problem.fillInput",
  },
  {
    id: "mainLoop",
    section: "problem",
    label: "テストケースが複数のとき、main() に for も書く",
    description:
      "「solve() の input! を置き換える」で、テストケースの数を読み、solve() を for の中で呼ぶようにします。すでに for の中で呼んでいれば、そのままにします。",
    json: "problem.mainLoop",
  },
  {
    id: "testBeforeSubmit",
    section: "submit",
    label: "提出の前のサンプルテスト",
    description: "提出の前にサンプルテストを動かし、すべて AC でなければ提出しません。",
    json: "submit.testBeforeSubmit",
  },
  {
    id: "confirmDialog",
    section: "submit",
    label: "提出の確認のダイアログを出す",
    description:
      "出さないようにしても、省くのは、今のソースのサンプルテストがすべて AC で、提出の前の検査の注意がないときだけです。出さないようにするときは、OS の確認が出ます（キャンセルすると元に戻ります）。",
    json: "submit.confirmDialog",
  },
  {
    id: "notifyJudge",
    section: "notify",
    label: "判定の通知",
    description: "IDE から提出したものの判定が決まったら知らせます。",
    json: "notify.judge",
  },
  {
    id: "notifyContestStart",
    section: "notify",
    label: "コンテストの開始の通知",
    description: "ツールバーに残り時間を出しているコンテストが始まったら知らせます（1 回だけ）。",
    json: "notify.contestStart",
  },
  {
    id: "pastUser",
    section: "past",
    label: "AtCoder の ID",
    description:
      "過去問の表の AC 状況に使います（英数字と _ で、16 文字まで）。空なら、ログインしているアカウントの ID を使います。欄を離れるか Enter で当てます。",
    json: "atcoderProblems.user",
  },
  {
    id: "followUsers",
    section: "follow",
    label: "追跡するユーザー",
    description:
      "右下の「追跡」の表に、自分と並べて出すユーザーの AtCoder の ID。1 行に 1 人、30 人まで（英数字と _ で、16 文字まで）。形の違う ID があるときは保存しません。欄を離れたときに当てます。",
    json: "standings.follow",
  },
  {
    id: "interpreter",
    section: "python",
    label: "処理系",
    description: "main.py の実行・テストに使う処理系。処理系のパスは settings.json に書きます。",
    json: "python.interpreter",
  },
  {
    id: "snippets",
    section: "snippets",
    label: "スニペットのファイル",
    description: "言語ごとの、今読み込めているスニペットの一覧と、「ファイルを開く」「VS Code から取り込む」。保存とは関係ありません。",
    json: null,
  },
  {
    id: "templates",
    section: "templates",
    label: "雛形とライブラリのフォルダ",
    description:
      "「コンテストを作る」「この問題を作る」で作る問題の中身（templates/）と、C++ の自作のライブラリ（libraries/cpp/。提出のときに展開します）と、Rust の自作のライブラリ（libraries/rust/。問題の Cargo.toml の依存に書き、提出のときに展開します）と、Python の自作のモジュール（libraries/python/。提出のときに展開します）。保存とは関係ありません。",
    json: null,
  },
];

// キーの行：コマンドの名前と、今のキーの表示（Windows は Ctrl+R、macOS は ⌘R の形。なしは空）
export type KeyRow = { command: string; label: string; key: string };
// 色の行：色の変数の名前（settings.json の colors の名前）・色の名前・まとまりの名前
export type ColorRow = { name: string; label: string; group: string };

export type SettingsFilter = {
  // 出す分類（SETTINGS_SECTIONS の順）
  sections: Section[];
  items: Set<SettingsItemId>;
  commands: Set<string>;
  colors: Set<string>;
};

// 検索の文字：前後の空白を除き、大文字と小文字を区別しない。「⌘」などは読み替えない（決めたこと 9）
function normalize(text: string): string {
  return text.trim().toLowerCase();
}

function hit(query: string, texts: (string | null)[]): boolean {
  return texts.some((text) => text !== null && text.toLowerCase().includes(query));
}

// 「設定の検索」で残すもの。比べるのは、項目の名前・説明・settings.json の名前、キーの行はコマンドの名前とキーの表示、
// 色の行は色の名前・色の変数の名前（決めたこと 8）・まとまりの名前。分類の名前に合ったら、その分類を全部出す（決めたこと 7）。
// 空なら全部
export function filterSettings(text: string, keys: KeyRow[], colors: ColorRow[]): SettingsFilter {
  const query = normalize(text);
  const sectionHit = new Set<Section>(
    SETTINGS_SECTIONS.filter(([, label]) => query === "" || hit(query, [label])).map(([id]) => id),
  );
  const items = new Set<SettingsItemId>(
    SETTINGS_ITEMS.filter(
      (item) => sectionHit.has(item.section) || hit(query, [item.label, item.description, item.json]),
    ).map((item) => item.id),
  );
  const commands = new Set<string>(
    keys
      .filter((row) => sectionHit.has("keys") || hit(query, [row.label, row.key, "keyBindings"]))
      .map((row) => row.command),
  );
  const colorNames = new Set<string>(
    colors
      .filter((row) => sectionHit.has("colors") || hit(query, [row.label, row.name, row.group]))
      .map((row) => row.name),
  );
  const sections = SETTINGS_SECTIONS.map(([id]) => id).filter(
    (id) =>
      sectionHit.has(id) ||
      (id === "keys" && commands.size > 0) ||
      (id === "colors" && colorNames.size > 0) ||
      SETTINGS_ITEMS.some((item) => item.section === id && items.has(item.id)),
  );
  return { sections, items, commands, colors: colorNames };
}

// 見出しへ移ったときの端数を許す幅（px）
const SECTION_SLACK = 8;

// 右の一覧の今の分類：見出しの上の端（一覧の中での位置）が、スクロールした位置を過ぎた最後の分類。
// いちばん下までスクロールしたら最後の分類（短い最後の分類も選べるように）。分類がなければ null
export function currentSection<T extends string>(
  tops: readonly { id: T; top: number }[],
  scrollTop: number,
  clientHeight: number,
  scrollHeight: number,
): T | null {
  if (tops.length === 0) {
    return null;
  }
  if (scrollTop + clientHeight >= scrollHeight - 1) {
    return tops[tops.length - 1].id;
  }
  let current = tops[0].id;
  for (const { id, top } of tops) {
    if (top <= scrollTop + SECTION_SLACK) {
      current = id;
    }
  }
  return current;
}
