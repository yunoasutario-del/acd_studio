// サイドバーの「検索」（Phase 12 作業 2。D-183）。作業領域のファイルを 1 行ずつ探す（Rust 側の search_workspace）。
// 入力を止めて 300 ms で探す（Enter ならすぐ）。結果はファイルごとにまとめ、押すとその場所へ移る。
// 置換（Phase 12 作業 3。D-184）：「▸」で置換の欄を開き、すべて・ファイルごとに置き換える。直後の置換は元に戻せる
// ほかの探す場所（Phase 44。F34）：開いているフォルダの結果を先に出し、そのあと、指定した場所を 1 つずつ探して、
// 場所ごとのまとまりで足していく。場所のファイルは読み取り専用で開き、置換しない。
// 探し直すときは、前の結果を薄く残し、新しい結果が来た場所から入れ替える（いちど消すと、下の欄が揺れて見える）
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  replaceInWorkspace,
  searchPlace,
  searchPlaces,
  searchWorkspace,
  undoReplace,
  type FileMatches,
  type LineMatch,
  type PlacesView,
  type PlaceView,
  type SearchQuery,
  type SearchResult,
} from "../ipc/search";
import FileIcon from "./FileIcon";
import PlaceList from "./PlaceList";
import {
  canSearch,
  createLoadOrder,
  dropOld,
  enabledKey,
  fileKey,
  groupKey,
  keepOld,
  keepsCollapsed,
  nextRun,
  placeNotes,
  reopen,
  showResult,
  whileSearching,
  type ShownPlace,
} from "./searchPlaces";

// 入力を止めてから探すまで
const DEBOUNCE_MS = 300;

type Props = {
  // 開いている作業領域の名前。なければ、ほかの探す場所だけを探せる
  workspaceName: string | null;
  // ⇧⌘F・アクティビティバーで出したとき（seq が増える）。text があれば、それを探す文字にする（エディタで選んでいた文字）
  request: { seq: number; text: string | null };
  // 探す前に呼ぶ（未保存のタブを保存する。検索はディスクの中身を見る）
  onBeforeSearch: () => Promise<void>;
  onOpenMatch: (path: string, line: number, column: number) => void;
  // ほかの探す場所の当たり（場所の番号と、場所からの相対パス）
  onOpenPlaceMatch: (id: number, path: string, line: number, column: number) => void;
  // 置換・元に戻すで書き換えたファイル（開いているタブを読み直す）
  onReplaced: (paths: string[]) => Promise<void>;
};

// 置換の結果の知らせに出すファイルの数
const LISTED_FILES = 5;

function listFiles(paths: string[]): string {
  const shown = paths.slice(0, LISTED_FILES).join("、");
  return paths.length > LISTED_FILES ? `${shown} ほか ${paths.length - LISTED_FILES} 個` : shown;
}

// 1 つのファイルの当たり（開いているフォルダと、ほかの探す場所で同じ見た目）
function MatchedFile(props: {
  path: string;
  matches: LineMatch[];
  open: boolean;
  onToggle: () => void;
  onOpen: (match: LineMatch) => void;
  // ファイルの行の右端に置くもの（「置換」のボタン）
  action?: ReactNode;
}) {
  const { path, matches, open } = props;
  const slash = path.lastIndexOf("/");
  const name = path.slice(slash + 1);
  const dir = slash >= 0 ? path.slice(0, slash) : "";
  return (
    <div className="search-file">
      <div className="search-file-row">
        <button
          type="button"
          className="search-file-header"
          title={path}
          aria-expanded={open}
          onClick={props.onToggle}
        >
          <span className="search-twisty" aria-hidden="true">
            {open ? "▾" : "▸"}
          </span>
          <FileIcon name={name} isDir={false} open={false} />
          <span className="search-file-name">{name}</span>
          <span className="search-file-dir">{dir}</span>
          <span className="search-count">{matches.length}</span>
        </button>
        {props.action}
      </div>
      {open &&
        matches.map((match) => (
          <button
            key={`${match.line}:${match.column}`}
            type="button"
            className="search-match"
            title={`${path}:${match.line}:${match.column}`}
            onClick={() => props.onOpen(match)}
          >
            {match.preview.slice(0, match.start)}
            <mark className="search-hit">{match.preview.slice(match.start, match.end)}</mark>
            {match.preview.slice(match.end)}
          </button>
        ))}
    </div>
  );
}

function SearchView({
  workspaceName,
  request,
  onBeforeSearch,
  onOpenMatch,
  onOpenPlaceMatch,
  onReplaced,
}: Props) {
  const [pattern, setPattern] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [wholeWord, setWholeWord] = useState(false);
  const [regex, setRegex] = useState(false);
  const [result, setResult] = useState<SearchResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  // ほかの探す場所の一覧（読み込む前は null）と、読めなかったわけ
  const [placesView, setPlacesView] = useState<PlacesView | null>(null);
  const [listError, setListError] = useState<string | null>(null);
  // 場所の結果（前の結果も含む）・今探している場所・探せなかったわけ
  const [shownPlaces, setShownPlaces] = useState<ShownPlace[]>([]);
  const [placeSearching, setPlaceSearching] = useState<number | null>(null);
  const [placeError, setPlaceError] = useState<string | null>(null);
  const [loadOrder] = useState(createLoadOrder);
  const places = placesView?.places ?? [];
  // 閉じたファイル・場所のまとまり（searchPlaces.ts の fileKey・groupKey）
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  // 置換の欄を開いている・置換の文・置換と元に戻すの知らせ・直前の置換を元に戻せる・置換か元に戻すの途中
  const [showReplace, setShowReplace] = useState(false);
  const [replacement, setReplacement] = useState("");
  const [notice, setNotice] = useState<string | null>(null);
  const [canUndo, setCanUndo] = useState(false);
  const [busy, setBusy] = useState(false);
  // 今の結果を出した条件（置換は、この条件で Rust 側が探し直す）
  const resultQuery = useRef<SearchQuery | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  // 最後に始めた検索の番号（古い検索の結果を使わない）
  const searchSeq = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  // 出すように頼まれたら、入力欄に移る。選んでいた文字があれば、それを探す
  useEffect(() => {
    if (request.seq === 0) {
      return;
    }
    if (request.text !== null) {
      setPattern(request.text);
    }
    inputRef.current?.focus();
    inputRef.current?.select();
  }, [request.seq]);

  // 一覧を読み直す（この画面ができたとき・一覧を開いたとき・なくなった場所か戻った場所が見つかったとき）。
  // 待つ間に入切・足す・外すで一覧が変わっていたら、届いたのは古い一覧かもしれないので使わない
  async function loadPlaces() {
    const ticket = loadOrder.start();
    try {
      const view = await searchPlaces();
      if (loadOrder.isLatest(ticket)) {
        setPlacesView(view);
        setListError(null);
      }
    } catch (e) {
      if (loadOrder.isLatest(ticket)) {
        setListError(String(e));
      }
    }
  }
  useEffect(() => {
    void loadPlaces();
  }, []);

  function changePlaces(view: PlacesView) {
    loadOrder.changed();
    setPlacesView(view);
    setListError(null);
  }

  async function run() {
    if (timer.current !== null) {
      clearTimeout(timer.current);
      timer.current = null;
    }
    const seq = ++searchSeq.current;
    setPlaceSearching(null);
    if (pattern === "" || !canSearch(workspaceName, places)) {
      setResult(null);
      setShownPlaces([]);
      setPlaceError(null);
      setError(null);
      setSearching(false);
      return;
    }
    setSearching(true);
    setShownPlaces((current) => keepOld(current, places));
    try {
      await onBeforeSearch();
      // 保存を待つ間に新しい検索が始まっていれば、古い方は始めない
      if (seq !== searchSeq.current) {
        return;
      }
      const query = { pattern, caseSensitive, wholeWord, regex };
      const number = nextRun(Date.now());
      const found = workspaceName ? await searchWorkspace(query, number) : null;
      if (seq !== searchSeq.current) {
        return;
      }
      if (found?.cancelled) {
        setShownPlaces(dropOld);
        return;
      }
      const keeps = keepsCollapsed(resultQuery.current, query, places);
      resultQuery.current = query;
      setResult(found);
      setError(null);
      if (!keeps) {
        setCollapsed((current) => reopen(current, null));
      }
      // 場所は遅いことがあるので、待たない（開いているフォルダの結果と置換は、先に使える）
      void runPlaces(query, number, seq, keeps);
    } catch (e) {
      if (seq === searchSeq.current) {
        setResult(null);
        setShownPlaces([]);
        setPlaceError(null);
        setError(String(e));
      }
    } finally {
      if (seq === searchSeq.current) {
        setSearching(false);
      }
    }
  }

  // 入の場所を、一覧の順に 1 つずつ探して、結果を入れ替えていく。number は、開いているフォルダの検索と同じ番号。
  // 新しい検索が始まっていたら、次の場所を探さずにやめる
  async function runPlaces(query: SearchQuery, number: number, seq: number, keeps: boolean) {
    // 一覧の「見つかりません」の印が、探した結果と違っていたか
    let stale = false;
    try {
      for (const place of places.filter((each) => each.enabled)) {
        setPlaceSearching(place.id);
        const found = await searchPlace(place.id, query, number);
        if (seq !== searchSeq.current || found.cancelled) {
          return;
        }
        setPlaceError(null);
        setShownPlaces((current) => showResult(current, found, placeNotes(found, places)));
        if (!keeps) {
          setCollapsed((current) => reopen(current, place.id));
        }
        // 上限で探していない場所は、あるかどうかを見ていない
        stale ||= found.status !== "notSearched" && (found.status === "missing") !== place.missing;
      }
      setPlaceError(null);
      if (stale) {
        await loadPlaces();
      }
    } catch (e) {
      if (seq === searchSeq.current) {
        setPlaceError(String(e));
      }
    } finally {
      // 途中で終わったときに、前の結果を残さない（最後まで探せていれば、残っているものはない）
      if (seq === searchSeq.current) {
        setShownPlaces(dropOld);
        setPlaceSearching(null);
      }
    }
  }

  // 条件が変わったら、少し待ってから探す（前の置換の知らせは消す）
  useEffect(() => {
    setNotice(null);
    if (timer.current !== null) {
      clearTimeout(timer.current);
    }
    timer.current = setTimeout(() => void run(), DEBOUNCE_MS);
    return () => {
      if (timer.current !== null) {
        clearTimeout(timer.current);
      }
    };
  }, [pattern, caseSensitive, wholeWord, regex, workspaceName, enabledKey(places)]);

  // 置き換える（files は今の結果のうち、置き換えるファイル）。確認のダイアログは Rust 側が出す
  async function replace(files: FileMatches[]) {
    const query = resultQuery.current;
    if (busy || !query || files.length === 0) {
      return;
    }
    setBusy(true);
    setNotice(null);
    try {
      // 未保存のタブを保存してから（保存したファイルは、検索のあとで変わったものとして置き換えない）
      await onBeforeSearch();
      const done = await replaceInWorkspace(
        query,
        replacement,
        files.map((file) => ({ path: file.path, stamp: file.stamp })),
      );
      if (done.cancelled) {
        return;
      }
      const parts = [
        done.replaced > 0
          ? `${done.files.length} 個のファイルの ${done.replaced} 件を置き換えました`
          : "置き換えたものはありません",
      ];
      if (done.changed.length > 0) {
        parts.push(
          `検索のあとで変わったので置き換えなかったファイル：${listFiles(done.changed)}（もう一度探してから置換してください）`,
        );
      }
      if (done.failed.length > 0) {
        parts.push(`置き換えられなかったファイル：${listFiles(done.failed)}`);
      }
      setCanUndo(done.files.length > 0);
      await onReplaced(done.files);
      await run();
      setNotice(parts.join("。"));
    } catch (e) {
      setNotice(String(e));
    } finally {
      setBusy(false);
    }
  }

  // 直前の置換を元に戻す
  async function undo() {
    if (busy) {
      return;
    }
    setBusy(true);
    setNotice(null);
    try {
      const done = await undoReplace();
      const parts = [`${done.restored.length} 個のファイルを元に戻しました`];
      if (done.changed.length > 0) {
        parts.push(`置換のあとで変わったので戻さなかったファイル：${listFiles(done.changed)}`);
      }
      if (done.failed.length > 0) {
        parts.push(`戻せなかったファイル：${listFiles(done.failed)}`);
      }
      await onReplaced(done.restored);
      await run();
      setNotice(parts.join("。"));
    } catch (e) {
      setNotice(String(e));
    } finally {
      setCanUndo(false);
      setBusy(false);
    }
  }

  // たたむ・開く（key は fileKey か groupKey）
  function toggle(key: string) {
    setCollapsed((current) => {
      const next = new Set(current);
      if (next.has(key)) {
        next.delete(key);
      } else {
        next.add(key);
      }
      return next;
    });
  }

  const options = [
    { label: "Aa", title: "大文字と小文字を区別する", on: caseSensitive, set: setCaseSensitive },
    { label: "ab", title: "単語単位で探す", on: wholeWord, set: setWholeWord },
    { label: ".*", title: "正規表現で探す", on: regex, set: setRegex },
  ];

  const waiting = searching ? whileSearching(workspaceName, result !== null, places) : null;
  let summary: string | null = null;
  if (!canSearch(workspaceName, places)) {
    summary = "フォルダを開くと、検索できます";
  } else if (waiting === "searching") {
    summary = "探しています…";
  } else if (result) {
    const parts = [
      result.total === 0 ? "見つかりませんでした" : `${result.total} 件（${result.files.length} ファイル）`,
    ];
    if (result.truncated) {
      parts.push(`${result.total.toLocaleString()} 件で止めました（条件を絞ってください）`);
    }
    if (result.skipped > 0) {
      parts.push(`読まなかったファイル：${result.skipped}（1 MB より大きい・文字のファイルでないなど）`);
    }
    summary = parts.join("。");
    // 場所のまとまりと並ぶときは、どこの数かを付ける
    if (places.some((place) => place.enabled)) {
      summary = `開いているフォルダ：${summary}`;
    }
  }

  // 場所のまとまり（結果のある場所と、今探している場所）
  function placeGroup(place: PlaceView) {
    const shown = shownPlaces.find((each) => each.result.id === place.id);
    const found = shown?.result;
    const now = placeSearching === place.id;
    if (!found && !now) {
      return null;
    }
    const open = !collapsed.has(groupKey(place.id));
    return (
      <div
        key={groupKey(place.id)}
        className={`search-place-group ${shown?.old ? "old" : ""}`}
        aria-busy={now || shown?.old}
      >
        <button
          type="button"
          className="search-file-header search-place-header"
          title={place.location}
          aria-expanded={open}
          onClick={() => toggle(groupKey(place.id))}
        >
          <span className="search-twisty" aria-hidden="true">
            {open ? "▾" : "▸"}
          </span>
          <span className="search-place-name">{place.name}</span>
          <span className="search-file-dir">{place.location}</span>
          {/* 行を増やさないように、見出しの中に出す */}
          {now && <span className="search-place-now">探しています…</span>}
          {found && found.status === "searched" && <span className="search-count">{found.total}</span>}
        </button>
        {shown?.notes.map((note) => (
          <div key={note} className="search-summary">
            {note}
          </div>
        ))}
        {open &&
          found?.files.map((file) => {
            const key = fileKey(place.id, file.placePath);
            return (
              <MatchedFile
                key={key}
                path={file.placePath}
                matches={file.matches}
                open={!collapsed.has(key)}
                onToggle={() => toggle(key)}
                onOpen={(match) =>
                  file.workspacePath !== null
                    ? onOpenMatch(file.workspacePath, match.line, match.column)
                    : onOpenPlaceMatch(place.id, file.placePath, match.line, match.column)
                }
              />
            );
          })}
      </div>
    );
  }

  return (
    <div className="search-view">
      <div className="sidebar-title">検索</div>
      <div className="search-row">
      <button
        type="button"
        className="search-replace-toggle"
        title={showReplace ? "置換の欄を閉じる" : "置換の欄を開く"}
        aria-label={showReplace ? "置換の欄を閉じる" : "置換の欄を開く"}
        aria-expanded={showReplace}
        onClick={() => setShowReplace(!showReplace)}
      >
        {showReplace ? "▾" : "▸"}
      </button>
      <div className="search-fields">
      <div className="search-form">
        <input
          ref={inputRef}
          className="search-input"
          value={pattern}
          placeholder="検索"
          aria-label="検索する文字"
          spellCheck={false}
          onChange={(event) => setPattern(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              void run();
            }
          }}
        />
        <div className="search-options">
          {options.map((option) => (
            <button
              key={option.label}
              type="button"
              className={`search-option ${option.on ? "on" : ""}`}
              title={option.title}
              aria-label={option.title}
              aria-pressed={option.on}
              onClick={() => option.set(!option.on)}
            >
              {option.label}
            </button>
          ))}
        </div>
      </div>
      {showReplace && (
        <div className="search-replace-row">
          <div className="search-form">
            <input
              className="search-input"
              value={replacement}
              placeholder={regex ? "置換（$1 で当たりの組）" : "置換"}
              aria-label="置き換える文字"
              spellCheck={false}
              onChange={(event) => setReplacement(event.target.value)}
            />
          </div>
          <button
            type="button"
            className="search-replace-all"
            title="すべて置換"
            disabled={busy || searching || !result || result.total === 0}
            onClick={() => void replace(result?.files ?? [])}
          >
            すべて置換
          </button>
        </div>
      )}
      </div>
      </div>
      <PlaceList
        view={placesView}
        onChange={changePlaces}
        onOpen={() => void loadPlaces()}
        replacing={showReplace}
      />
      {(notice || canUndo) && (
        <div className="search-summary search-notice">
          {notice}
          {canUndo && (
            <button type="button" className="search-undo" disabled={busy} onClick={() => void undo()}>
              置換を元に戻す
            </button>
          )}
        </div>
      )}
      {error && (
        <div className="search-summary search-error" role="alert">
          {error}
        </div>
      )}
      {!error && summary && (
        <div
          className={`search-summary ${waiting === "previous" ? "old" : ""}`}
          aria-busy={waiting === "previous" || undefined}
        >
          {summary}
        </div>
      )}
      {(placeError ?? listError) && (
        <div className="search-summary search-error" role="alert">
          {placeError ?? listError}
        </div>
      )}
      {(result || shownPlaces.length > 0 || placeSearching !== null) && !error && (
        <div className="search-results">
          {result?.files.map((file) => {
            const key = fileKey(null, file.path);
            return (
              <MatchedFile
                key={key}
                path={file.path}
                matches={file.matches}
                open={!collapsed.has(key)}
                onToggle={() => toggle(key)}
                onOpen={(match) => onOpenMatch(file.path, match.line, match.column)}
                action={
                  showReplace && (
                    <button
                      type="button"
                      className="search-file-replace"
                      title={`${file.path} を置換`}
                      disabled={busy || searching}
                      onClick={() => void replace([file])}
                    >
                      置換
                    </button>
                  )
                }
              />
            );
          })}
          {places.filter((place) => place.enabled).map(placeGroup)}
        </div>
      )}
    </div>
  );
}

export default SearchView;
