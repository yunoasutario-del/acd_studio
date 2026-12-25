// 「検索」の中の「ほかの探す場所」（Phase 44。F34）。前もって指定したファイルとフォルダの一覧で、どのフォルダを開いても同じ。
// 足すのは、Rust 側が出す OS の選ぶ画面から。外しても、本物のファイルは消えない
import { useRef, useState } from "react";
import {
  addSearchPlaces,
  removeSearchPlace,
  setSearchPlaceEnabled,
  type PlaceKind,
  type PlacesView,
} from "../ipc/search";
import { enterStep, type EnterEvent } from "./enterRelease";
import { addedNote } from "./searchPlaces";

type Props = {
  // 一覧。読み込む前と、読めないときは null
  view: PlacesView | null;
  // 一覧を変えた（入切・足す・外す）
  onChange: (view: PlacesView) => void;
  // 開いたときに呼ぶ（なくなった場所・戻った場所の印を新しくする）
  onOpen: () => void;
  // 置換の欄を開いている
  replacing: boolean;
};

function PlaceList({ view, onChange, onOpen, replacing }: Props) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const places = view?.places ?? [];

  // 一覧を変える。戻り値は、変えたあとの一覧と知らせ。null なら何も変わっていない（選ぶ画面でキャンセルした）
  async function change(work: () => Promise<{ view: PlacesView; note: string | null } | null>) {
    if (busy) {
      return;
    }
    setBusy(true);
    setNote(null);
    try {
      const done = await work();
      if (done) {
        onChange({ places: done.view.places, notice: done.view.notice });
        setNote(done.note);
      }
    } catch (e) {
      setNote(String(e));
    } finally {
      setBusy(false);
    }
  }

  const add = (kind: PlaceKind) =>
    change(async () => {
      const added = await addSearchPlaces(kind);
      return added && { view: added, note: addedNote(added) };
    });

  // 足すボタン。Enter は、押したときでなく離したときに動かす（押したままの Enter が、選ぶ画面に届かないように）
  const enterPressed = useRef(false);
  function onEnter(event: EnterEvent) {
    const next = enterStep(enterPressed.current, event);
    enterPressed.current = next.pressed;
    return next;
  }
  function addButton(kind: PlaceKind, label: string) {
    return (
      <button
        type="button"
        className="search-replace-all"
        disabled={busy}
        onClick={() => {
          onEnter({ type: "leave" });
          void add(kind);
        }}
        onKeyDown={(event) => {
          if (onEnter({ type: "down", key: event.key, repeat: event.repeat }).prevent) {
            event.preventDefault();
          }
        }}
        onKeyUp={(event) => {
          if (onEnter({ type: "up", key: event.key }).open) {
            void add(kind);
          }
        }}
        onBlur={() => onEnter({ type: "leave" })}
      >
        {label}
      </button>
    );
  }

  return (
    <div className="search-places">
      <button
        type="button"
        className="search-places-toggle"
        aria-expanded={open}
        onClick={() => {
          if (!open) {
            onOpen();
          }
          setOpen(!open);
        }}
      >
        <span className="search-twisty" aria-hidden="true">
          {open ? "▾" : "▸"}
        </span>
        ほかの探す場所
        {places.length > 0 && <span className="search-count">{places.length}</span>}
      </button>
      {/* 一覧を読めなかった知らせと、置換しない知らせは、たたんでいても出す */}
      {view?.notice && (
        <div className="search-summary search-error" role="alert">
          {view.notice}
        </div>
      )}
      {replacing && places.length > 0 && <div className="search-summary">ほかの探す場所は置換しません</div>}
      {open && (
        <>
          {places.length > 0 && (
            <div className="search-places-list">
              {places.map((place) => (
                <div key={place.id} className="search-place-row">
                  <label className="search-place-label" title={place.location}>
                    <input
                      type="checkbox"
                      checked={place.enabled}
                      disabled={busy}
                      aria-label={`${place.name} を探す`}
                      onChange={(event) => {
                        const enabled = event.target.checked;
                        void change(async () => ({ view: await setSearchPlaceEnabled(place.id, enabled), note: null }));
                      }}
                    />
                    <span className="search-place-name">{place.name}</span>
                    {place.missing ? (
                      <span className="search-file-dir search-error">見つかりません</span>
                    ) : (
                      <span className="search-file-dir">{place.location}</span>
                    )}
                  </label>
                  <button
                    type="button"
                    className="search-file-replace"
                    title={`${place.location} を一覧から外す（ファイルは消えません）`}
                    aria-label={`${place.name} を一覧から外す`}
                    disabled={busy}
                    onClick={() => void change(async () => ({ view: await removeSearchPlace(place.id), note: null }))}
                  >
                    外す
                  </button>
                </div>
              ))}
            </div>
          )}
          <div className="search-places-buttons">
            {addButton("folder", "フォルダを足す…")}
            {addButton("file", "ファイルを足す…")}
          </div>
        </>
      )}
      {note && <div className="search-summary">{note}</div>}
    </div>
  );
}

export default PlaceList;
