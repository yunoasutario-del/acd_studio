// 検索の番号と、「ほかの探す場所」（Phase 44。F34。docs/windows-features-plan.md 28 章）の出し方の計算。
// 画面（React）に依らないものだけを置く（テストは tests/searchPlaces.test.ts）
import type { AddedPlaces, PlaceResult, PlaceView, SearchQuery } from "../ipc/search";

// Rust 側（search.rs の MAX_MATCHES・search_places.rs の LIMITS）と同じ値
const MAX_MATCHES = 2000;
const MAX_ENTRIES = 20_000;

let lastRun = 0;

// 新しい検索の番号。Rust 側は、大きい番号ほど新しい検索と見なし、小さい番号の検索だけをやめる（足す条件 a）。
// フォルダを開き直すと検索の画面は作り直されるので、番号は画面の外（ここ）で数える。窓を読み直しても前より大きくなるように、時刻から始める
export function nextRun(now: number): number {
  lastRun = Math.max(lastRun + 1, now);
  return lastRun;
}

// 結果のファイル・場所のまとまりをたたむ印（と React の key）。placeId は、開いているフォルダなら null。
// 場所の違う同じ相対パスのファイルを、別々にたためるようにする（AC44-08）
export function fileKey(placeId: number | null, path: string): string {
  return placeId === null ? `workspace:${path}` : `place-${placeId}:${path}`;
}

export function groupKey(placeId: number): string {
  return `group-${placeId}`;
}

// 探せるか：フォルダを開いているか、入の場所が 1 つでもある（F34 の 8）
export function canSearch(workspaceName: string | null, places: PlaceView[]): boolean {
  return workspaceName !== null || places.some((place) => place.enabled);
}

// 入の場所の並び。変わったら探し直す（場所がなければ、いつも空）
export function enabledKey(places: PlaceView[]): string {
  return places
    .filter((place) => place.enabled)
    .map((place) => place.id)
    .join(",");
}

// 文の中での場所の名前。同じ名前の場所がほかにあれば、~/ の形の場所にする
function shownName(id: number, places: PlaceView[]): string {
  const place = places.find((each) => each.id === id);
  if (!place) {
    return "ほかの場所";
  }
  return places.some((each) => each.id !== id && each.name === place.name) ? place.location : place.name;
}

// 場所のまとまりに出す文。0 件のとき・出していない所があるときに、わけが分かるようにする（足す条件 b・d）
export function placeNotes(result: PlaceResult, places: PlaceView[]): string[] {
  switch (result.status) {
    case "missing":
      return ["この場所が見つかりません"];
    case "unreadable":
      return ["この場所を開けません"];
    case "notSearched":
      return [`当たりが上限（${MAX_MATCHES.toLocaleString("ja-JP")} 件）に達したので、探していません`];
    case "searched":
      break;
  }
  const covering = [
    ...(result.inWorkspace ? ["開いているフォルダ"] : []),
    ...result.inPlaces.map((id) => shownName(id, places)),
  ]
    .map((name) => `「${name}」`)
    .join("");
  const notes: string[] = [];
  if (result.allCovered) {
    notes.push(`この場所の中身は、全部${covering}に入っています。当たりは、そちらに出ます`);
  } else {
    if (result.total === 0) {
      notes.push(result.stopped === null ? "見つかりませんでした" : "見た所では、見つかりませんでした");
    }
    if (covering !== "") {
      notes.push(`${covering}と重なる所の当たりは、そちらに出ます`);
    }
  }
  if (result.truncated) {
    notes.push(
      `当たりが全部で ${MAX_MATCHES.toLocaleString("ja-JP")} 件に達したので、途中で止めました（条件を絞ってください）`,
    );
  }
  if (result.stopped !== null) {
    // 数の上限より前に止まったのは、時間の上限（30 秒）のため。一度読んだ所は速くなるので、次は先まで進むことがある
    const again = result.stopped < MAX_ENTRIES ? "（もう一度探すと、もっと先まで見られることがあります）" : "";
    notes.push(
      `大きいので、${result.stopped.toLocaleString("ja-JP")} 個まで見て止めました。中のフォルダを選び直してください${again}`,
    );
  }
  if (result.skipped > 0) {
    notes.push(`読まなかったファイル：${result.skipped}（1 MB より大きい・文字のファイルでないなど）`);
  }
  return notes;
}

// 足したあとの知らせ。全部足せたときは出さない（一覧に出るので）
export function addedNote(added: AddedPlaces): string | null {
  const parts = [
    ...(added.already.length > 0 ? [`もう一覧にあります：${added.already.join("、")}`] : []),
    ...(added.failed.length > 0 ? [`足せませんでした：${added.failed.join("、")}`] : []),
  ];
  return parts.length > 0 ? parts.join("。") : null;
}

// 一覧の読み直しの順番。読み直しを始めたあとに、一覧が変わった（入切・足す・外す）か、次の読み直しを始めていたら、
// その読み直しの結果は古いので使わない
export function createLoadOrder() {
  let latest = 0;
  return {
    // 読み直しを始める。返した番号を isLatest に渡す
    start: () => ++latest,
    // 一覧が変わった（Rust 側が返した新しい一覧を使った）
    changed: () => {
      latest += 1;
    },
    isLatest: (ticket: number) => ticket === latest,
  };
}

// 画面に出している、場所 1 つの結果。old は、新しい検索の結果がまだ来ていない「前の結果」。
// notes は、結果が来たときの一覧で作った文（探し直しの間に、文だけが変わらないように、いっしょに持つ）
export type ShownPlace = { result: PlaceResult; notes: string[]; old: boolean };

// 新しい検索の始め。結果をいちど消すと、下の欄が縮んでまた伸び、揺れて見えるので、前の結果として残す。
// 外した場所・切にした場所のものは残さない
export function keepOld(shown: ShownPlace[], places: PlaceView[]): ShownPlace[] {
  return shown
    .filter(({ result }) => places.some((place) => place.enabled && place.id === result.id))
    .map((each) => ({ ...each, old: true }));
}

// 新しい結果が来た場所を入れ替える（なければ足す）
export function showResult(shown: ShownPlace[], result: PlaceResult, notes: string[]): ShownPlace[] {
  return [...shown.filter((each) => each.result.id !== result.id), { result, notes, old: false }];
}

// 場所の検索が終わった・失敗した：前の結果のままのものを消す（古い結果が残り続けないように）
export function dropOld(shown: ShownPlace[]): ShownPlace[] {
  return shown.filter((each) => !each.old);
}

// たたんだ所を、探し直してもそのままにするか。場所を入切・足す・外すで同じ条件を探し直すたびに開くと、下が動く。
// 場所を足していなければ、検索のたびに全部開く（Phase 12 からの動き）
export function keepsCollapsed(before: SearchQuery | null, query: SearchQuery, places: PlaceView[]): boolean {
  return (
    places.length > 0 &&
    before !== null &&
    before.pattern === query.pattern &&
    before.caseSensitive === query.caseSensitive &&
    before.wholeWord === query.wholeWord &&
    before.regex === query.regex
  );
}

// 結果が来た所（placeId は、開いているフォルダなら null）の、たたむ印を消す
export function reopen(collapsed: Set<string>, placeId: number | null): Set<string> {
  const files = fileKey(placeId, "");
  return new Set(
    [...collapsed].filter((key) => !key.startsWith(files) && (placeId === null || key !== groupKey(placeId))),
  );
}

// 探している間、開いているフォルダのまとめの文をどうするか。
// searching：「探しています…」にする。previous：前の文を薄く残す（行の数が変わらないように）。none：出さない
export function whileSearching(
  workspaceName: string | null,
  hasResult: boolean,
  places: PlaceView[],
): "searching" | "previous" | "none" {
  if (!places.some((place) => place.enabled)) {
    return "searching";
  }
  if (workspaceName === null) {
    return "none";
  }
  return hasResult ? "previous" : "searching";
}
