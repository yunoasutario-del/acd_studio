// 検索の「ほかの探す場所」（Phase 44。F34。docs/windows-features-plan.md 28 章）
//
// 前もって指定したファイルとフォルダの一覧。どのフォルダを開いても同じ一覧を使う。
// - 足すのは、Rust 側が出す OS の選ぶ画面で選んだものだけ（commands.rs の add_search_places）。画面から絶対パスは受け取らない
// - 画面には、番号・名前・`~/` の形の場所だけを渡す
// - アプリのフォルダの search-places.json に、ここだけが書く。
//   形：{ "version": 1, "nextId": 3, "places": [{ "id": 1, "path": "<canonicalize したパス>", "kind": "folder" | "file", "enabled": true }] }
//   書き方・権限・読めないときの退避は、ほかの作業データと同じ（D-034〜D-036・D-039・D-041・D-173）
// - 番号は使い回さない（外した場所の番号を、あとで足した場所に付けない。足す条件 c）
// - 指定した場所の中身は、読むだけ。書く経路はない

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::sources;
use crate::storage::{self, Loaded, VERSION};

pub const PLACES_FILE: &str = "search-places.json";

// 番号の上限（画面の数〔f64〕で正しく表せる整数の上限）
const MAX_ID: u64 = (1 << 53) - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaceKind {
    File,
    Folder,
}

// 指定した場所。path は足したときに canonicalize したもの
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub id: u64,
    pub path: PathBuf,
    pub kind: PlaceKind,
    pub enabled: bool,
}

// 画面に渡す場所（絶対パスは渡さない。ホームの外の場所だけは、location がそのままの場所になる）
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceView {
    pub id: u64,
    pub name: String,
    pub location: String,
    pub kind: PlaceKind,
    pub enabled: bool,
    // 今は見つからない（外で消えた・名前が変わったなど）。一覧には残す
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacesView {
    pub places: Vec<PlaceView>,
    // 一覧を読めなかったときの知らせ（一覧を変えたら消す）
    pub notice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddedPlaces {
    #[serde(flatten)]
    pub view: PlacesView,
    // 足した数と、もうあったので足さなかったもの・足せなかったものの名前
    pub added: usize,
    pub already: Vec<String>,
    pub failed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct List {
    next_id: u64,
    places: Vec<Place>,
}

#[derive(Default)]
struct Held {
    // 一度読んだら、アプリが終わるまで持つ（途中でファイルが消えても、番号が元に戻らない）
    list: Option<List>,
    notice: Option<String>,
}

#[derive(Default)]
pub struct PlacesState(Mutex<Held>);

impl PlacesState {
    fn lock(&self) -> Result<MutexGuard<'_, Held>, String> {
        self.0
            .lock()
            .map_err(|_| "ほかの探す場所の一覧を読めません".to_string())
    }

    // 一覧を使う（初めてなら読む）。読めなかったとき（壊れていたのではなく、開けない）は失敗にして、次にまた読む
    fn list(held: &mut Held, dir: &Path) -> Result<List, String> {
        if let Some(list) = &held.list {
            return Ok(list.clone());
        }
        let list = match storage::load_json(&dir.join(PLACES_FILE), parse_list)
            .map_err(|_| "ほかの探す場所の一覧を読めません".to_string())?
        {
            Loaded::Ok(list) => list,
            Loaded::Missing => List::empty(),
            Loaded::Broken(backup) => {
                let name = backup
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                held.notice = Some(format!(
                    "ほかの探す場所の一覧を読めなかったので、別の名前（{name}）で退避し、空の一覧で始めました"
                ));
                List::empty()
            }
        };
        held.list = Some(list.clone());
        Ok(list)
    }

    // 一覧を変えて保存する。保存できなければ、持っている一覧も変えない
    fn change<T>(
        &self,
        dir: &Path,
        change: impl FnOnce(&mut List) -> Result<T, String>,
    ) -> Result<(List, Option<String>, T), String> {
        let mut held = self.lock()?;
        let before = Self::list(&mut held, dir)?;
        let mut list = before.clone();
        let value = change(&mut list)?;
        if list != before {
            save_list(dir, &list)?;
            held.list = Some(list.clone());
            held.notice = None;
        }
        Ok((list, held.notice.clone(), value))
    }

    // 一覧を返す
    pub fn view(&self, dir: &Path, home: Option<&Path>) -> Result<PlacesView, String> {
        let (list, notice) = {
            let mut held = self.lock()?;
            (Self::list(&mut held, dir)?, held.notice.clone())
        };
        Ok(view_of(&list, notice, home))
    }

    // 選ばれたファイル・フォルダを足す。大きさや中身は調べない（F34 の 10）
    pub fn add(
        &self,
        dir: &Path,
        home: Option<&Path>,
        picked: &[PathBuf],
    ) -> Result<AddedPlaces, String> {
        let mut already = Vec::new();
        let mut failed = Vec::new();
        let (list, notice, added) = self.change(dir, |list| {
            let mut added = 0;
            for path in picked {
                // リンクや `..` を解決した、実際の場所を持つ
                let found = path
                    .canonicalize()
                    .ok()
                    .and_then(|real| Some((kind_of(&real)?, real)))
                    // 文字にできない名前は記録できない
                    .filter(|(_, real)| real.to_str().is_some());
                let Some((kind, real)) = found else {
                    failed.push(name_of(path));
                    continue;
                };
                if list.places.iter().any(|place| place.path == real) {
                    already.push(name_of(&real));
                    continue;
                }
                if list.next_id >= MAX_ID {
                    return Err("ほかの探す場所を、これ以上足せません".to_string());
                }
                list.places.push(Place {
                    id: list.next_id,
                    path: real,
                    kind,
                    enabled: true,
                });
                list.next_id += 1;
                added += 1;
            }
            Ok(added)
        })?;
        Ok(AddedPlaces {
            view: view_of(&list, notice, home),
            added,
            already,
            failed,
        })
    }

    // 入・切を変える
    pub fn set_enabled(
        &self,
        dir: &Path,
        home: Option<&Path>,
        id: u64,
        enabled: bool,
    ) -> Result<PlacesView, String> {
        let (list, notice, ()) = self.change(dir, |list| {
            let place = list
                .places
                .iter_mut()
                .find(|place| place.id == id)
                .ok_or_else(|| NOT_LISTED.to_string())?;
            place.enabled = enabled;
            Ok(())
        })?;
        Ok(view_of(&list, notice, home))
    }

    // 一覧から外す（本物のファイルには触らない）。番号は、次に足す場所にも付けない
    pub fn remove(&self, dir: &Path, home: Option<&Path>, id: u64) -> Result<PlacesView, String> {
        let (list, notice, ()) = self.change(dir, |list| {
            let at = list
                .places
                .iter()
                .position(|place| place.id == id)
                .ok_or_else(|| NOT_LISTED.to_string())?;
            list.places.remove(at);
            Ok(())
        })?;
        Ok(view_of(&list, notice, home))
    }
}

const NOT_LISTED: &str = "ほかの探す場所の一覧にない場所です";

impl List {
    fn empty() -> List {
        List {
            next_id: 1,
            places: Vec::new(),
        }
    }
}

// 一覧の形を確かめる。おかしければ None（退避して、空の一覧で始める）
fn parse_list(value: Value) -> Option<List> {
    let next_id = value.get("nextId")?.as_u64()?;
    let places: Vec<Place> = serde_json::from_value(value.get("places")?.clone()).ok()?;
    let mut ids: Vec<u64> = places.iter().map(|place| place.id).collect();
    ids.sort_unstable();
    ids.dedup();
    let fits = next_id <= MAX_ID
        && ids.len() == places.len()
        && ids.iter().all(|id| (1..next_id).contains(id))
        && places.iter().all(|place| place.path.is_absolute());
    fits.then_some(List { next_id, places })
}

fn save_list(dir: &Path, list: &List) -> Result<(), String> {
    let value = serde_json::json!({
        "version": VERSION,
        "nextId": list.next_id,
        "places": list.places,
    });
    let failed = |_| "ほかの探す場所の一覧を保存できません".to_string();
    let bytes = serde_json::to_vec_pretty(&value).map_err(|_| failed(String::new()))?;
    storage::write_atomic(&dir.join(PLACES_FILE), &bytes).map_err(failed)
}

// 今、そこにあるものの種類。なければ None
fn kind_of(path: &Path) -> Option<PlaceKind> {
    let metadata = fs::metadata(path).ok()?;
    if metadata.is_dir() {
        Some(PlaceKind::Folder)
    } else if metadata.is_file() {
        Some(PlaceKind::File)
    } else {
        None
    }
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        // ドライブの一番上など、名前のない場所
        .unwrap_or_else(|| sources::shown_location(path, None))
}

fn view_of(list: &List, notice: Option<String>, home: Option<&Path>) -> PlacesView {
    PlacesView {
        places: list
            .places
            .iter()
            .map(|place| PlaceView {
                id: place.id,
                name: name_of(&place.path),
                location: sources::shown_location(&place.path, home),
                kind: place.kind,
                enabled: place.enabled,
                missing: kind_of(&place.path) != Some(place.kind),
            })
            .collect(),
        notice,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
                "atcoder-studio-places-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }

        fn file(&self, relative: &str, content: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    // フォルダの中の全部のファイルの、相対パスと中身（前と後で変わらないことを見る）
    fn snapshot(root: &Path) -> Vec<(String, Option<Vec<u8>>)> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Option<Vec<u8>>)>) {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                if entry.file_type().unwrap().is_dir() {
                    out.push((name, None));
                    walk(root, &path, out);
                } else {
                    out.push((name, Some(fs::read(&path).unwrap())));
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort();
        out
    }

    fn ids(view: &PlacesView) -> Vec<u64> {
        view.places.iter().map(|place| place.id).collect()
    }

    // 3 つの形のフォルダとファイルを足せて、開き直しても同じ一覧になる（AC44-01〜05・17）
    #[test]
    fn adds_files_and_folders_and_keeps_them() {
        let app = TempDir::new("add-app");
        let home = TempDir::new("add-home");
        // a：ソースコードだけの平らなフォルダ、b：深いフォルダ、c：アプリが作った形
        home.file("flat/a.cpp", "int a;");
        home.file("deep/abc001/x/a.cpp", "int b;");
        home.file("made/abc002_a/main.cpp", "int c;");
        home.file("made/abc002_a/tests/examples/sample-1.in", "1");
        let single = home.file("one.cpp", "int d;");
        let before = snapshot(&home.0);
        let state = PlacesState::default();
        let picked: Vec<PathBuf> = ["flat", "deep", "made"]
            .iter()
            .map(|name| home.0.join(name))
            .chain([single])
            .collect();
        let done = state.add(&app.0, Some(&home.0), &picked).unwrap();
        assert_eq!(done.added, 4);
        assert!(done.already.is_empty() && done.failed.is_empty());
        let shown: Vec<_> = done
            .view
            .places
            .iter()
            .map(|place| (place.name.as_str(), place.location.as_str(), place.kind))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("flat", "~/flat", PlaceKind::Folder),
                ("deep", "~/deep", PlaceKind::Folder),
                ("made", "~/made", PlaceKind::Folder),
                ("one.cpp", "~/one.cpp", PlaceKind::File),
            ]
        );
        // 足した場所は「入」で始まり、知らせは出ない
        assert!(
            done.view
                .places
                .iter()
                .all(|place| place.enabled && !place.missing)
        );
        assert_eq!(done.view.notice, None);
        // 別の状態（アプリを開き直したあと）でも同じ
        let reopened = PlacesState::default();
        assert_eq!(reopened.view(&app.0, Some(&home.0)).unwrap(), done.view);
        // 指定した場所には、何も作らない・書かない
        assert_eq!(snapshot(&home.0), before);
    }

    // もうある場所は、書き方が違っても足さない。ないものは足せない
    #[test]
    fn skips_places_already_in_the_list() {
        let app = TempDir::new("twice-app");
        let home = TempDir::new("twice-home");
        home.file("lib/a.cpp", "");
        let state = PlacesState::default();
        state
            .add(&app.0, Some(&home.0), &[home.0.join("lib")])
            .unwrap();
        let done = state
            .add(
                &app.0,
                Some(&home.0),
                &[
                    home.0.join("lib"),
                    home.0.join("lib").join("..").join("lib"),
                    home.0.join("none"),
                ],
            )
            .unwrap();
        assert_eq!(done.added, 0);
        assert_eq!(done.already, vec!["lib", "lib"]);
        assert_eq!(done.failed, vec!["none"]);
        assert_eq!(done.view.places.len(), 1);
    }

    // 外した場所の番号は、あとで足した場所に付けない。開き直したあとも同じ（足す条件 c）
    #[test]
    fn never_reuses_a_number() {
        let app = TempDir::new("ids-app");
        let home = TempDir::new("ids-home");
        for name in ["a", "b", "c", "d"] {
            home.file(&format!("{name}/x.cpp"), "");
        }
        let add = |state: &PlacesState, name: &str| {
            let view = state.add(&app.0, None, &[home.0.join(name)]).unwrap().view;
            view.places.last().unwrap().id
        };
        let state = PlacesState::default();
        let first = add(&state, "a");
        let second = add(&state, "b");
        state.remove(&app.0, None, second).unwrap();
        let third = add(&state, "c");
        assert!(third > second && second > first);
        // 全部外してから開き直しても、前の番号に戻らない
        state.remove(&app.0, None, first).unwrap();
        state.remove(&app.0, None, third).unwrap();
        let reopened = PlacesState::default();
        assert!(add(&reopened, "d") > third);
        // 開いている間に一覧のファイルが消えても、番号は戻らない
        fs::remove_file(app.0.join(PLACES_FILE)).unwrap();
        assert!(add(&reopened, "a") > third + 1);
    }

    // 入切と、外すこと。外しても本物のファイルは消えない（AC44-18）
    #[test]
    fn switches_and_removes_without_touching_files() {
        let app = TempDir::new("switch-app");
        let home = TempDir::new("switch-home");
        home.file("a/x.cpp", "int x;");
        home.file("b/y.cpp", "int y;");
        let before = snapshot(&home.0);
        let state = PlacesState::default();
        let added = state
            .add(&app.0, None, &[home.0.join("a"), home.0.join("b")])
            .unwrap()
            .view;
        let (a, b) = (added.places[0].id, added.places[1].id);
        let view = state.set_enabled(&app.0, None, a, false).unwrap();
        assert!(!view.places[0].enabled && view.places[1].enabled);
        assert_eq!(PlacesState::default().view(&app.0, None).unwrap(), view);
        let view = state.remove(&app.0, None, a).unwrap();
        assert_eq!(ids(&view), vec![b]);
        assert_eq!(
            ids(&PlacesState::default().view(&app.0, None).unwrap()),
            [b]
        );
        // 一覧にない番号は断る
        assert!(state.set_enabled(&app.0, None, a, true).is_err());
        assert!(state.remove(&app.0, None, a).is_err());
        assert_eq!(snapshot(&home.0), before);
    }

    // なくなった場所は、一覧に残して印を付ける。戻れば印が消える（AC44-16）
    #[test]
    fn keeps_missing_places_in_the_list() {
        let app = TempDir::new("missing-app");
        let home = TempDir::new("missing-home");
        home.file("a/x.cpp", "");
        let state = PlacesState::default();
        state
            .add(&app.0, Some(&home.0), &[home.0.join("a")])
            .unwrap();
        fs::rename(home.0.join("a"), home.0.join("moved")).unwrap();
        let view = state.view(&app.0, Some(&home.0)).unwrap();
        assert!(view.places[0].missing);
        assert_eq!(view.places[0].location, "~/a");
        // 同じ名前のファイルに変わったときも、見つからないものとして扱う
        home.file("a", "file");
        assert!(state.view(&app.0, None).unwrap().places[0].missing);
        fs::remove_file(home.0.join("a")).unwrap();
        fs::rename(home.0.join("moved"), home.0.join("a")).unwrap();
        assert!(!state.view(&app.0, None).unwrap().places[0].missing);
    }

    // 壊れた一覧は退避し、空の一覧で始めて知らせる。一覧を変えたら知らせは消える（AC44-17）
    #[test]
    fn starts_empty_when_the_list_is_broken() {
        let home = TempDir::new("broken-home");
        home.file("a/x.cpp", "");
        let absolute = serde_json::to_string(&home.0.join("a")).unwrap();
        let place =
            |id: &str| format!(r#"{{"id":{id},"path":{absolute},"kind":"folder","enabled":true}}"#);
        for (n, broken) in [
            "{".to_string(),
            r#"{"version":99,"nextId":1,"places":[]}"#.to_string(),
            r#"{"version":1,"places":[]}"#.to_string(),
            // 番号が次の番号以上・同じ番号が 2 つ・大きすぎる番号・相対パス
            format!(r#"{{"version":1,"nextId":1,"places":[{}]}}"#, place("1")),
            format!(
                r#"{{"version":1,"nextId":3,"places":[{},{}]}}"#,
                place("1"),
                place("1")
            ),
            r#"{"version":1,"nextId":9007199254740993,"places":[]}"#.to_string(),
            r#"{"version":1,"nextId":2,"places":[{"id":1,"path":"a","kind":"folder","enabled":true}]}"#
                .to_string(),
        ]
        .iter()
        .enumerate()
        {
            let app = TempDir::new(&format!("broken-app-{n}"));
            fs::write(app.0.join(PLACES_FILE), broken).unwrap();
            let state = PlacesState::default();
            let view = state.view(&app.0, None).unwrap();
            assert!(view.places.is_empty(), "{n}");
            let notice = view.notice.unwrap();
            assert!(notice.contains("search-places.broken-"), "{notice}");
            // 知らせに、フォルダの場所は出さない
            assert!(!notice.contains(&*app.0.to_string_lossy()));
            // 退避したファイルが残っている
            let kept = snapshot(&app.0);
            assert_eq!(kept.len(), 1);
            assert_eq!(kept[0].1.as_deref(), Some(broken.as_bytes()));
            // 見直しても知らせは残り、足したら消える
            assert!(state.view(&app.0, None).unwrap().notice.is_some());
            let done = state.add(&app.0, None, &[home.0.join("a")]).unwrap();
            assert_eq!((done.added, done.view.notice), (1, None));
        }
    }

    // 一覧のファイルを読めない・書けないときは、中身を変えずに失敗を返す
    #[test]
    fn keeps_the_list_when_it_cannot_be_read_or_saved() {
        let app = TempDir::new("unsaved-app");
        let home = TempDir::new("unsaved-home");
        home.file("a/x.cpp", "");
        home.file("b/x.cpp", "");
        let state = PlacesState::default();
        state.add(&app.0, None, &[home.0.join("a")]).unwrap();
        let before = state.view(&app.0, None).unwrap();
        // 書く先をフォルダに変えて、書けなくする
        fs::remove_file(app.0.join(PLACES_FILE)).unwrap();
        fs::create_dir_all(app.0.join(PLACES_FILE).join("x")).unwrap();
        assert!(state.add(&app.0, None, &[home.0.join("b")]).is_err());
        // （入切と外すことも、同じ change を通る。書けないときに少し待って試し直すので、1 回だけ見る）
        assert_eq!(state.view(&app.0, None).unwrap(), before);
        // 読めないだけなら、退避も上書きもしない
        assert!(PlacesState::default().view(&app.0, None).is_err());
        assert!(app.0.join(PLACES_FILE).join("x").is_dir());
    }

    // 名前に記号があっても、そのまま出す（足す条件 e）
    #[test]
    fn shows_names_with_symbols_as_they_are() {
        let app = TempDir::new("names-app");
        let home = TempDir::new("names-home");
        let picked: Vec<PathBuf> = ["a%20b.cpp", "a#b.cpp", "a b.cpp", "日本語.cpp"]
            .iter()
            .map(|name| home.file(name, ""))
            .collect();
        let view = PlacesState::default()
            .add(&app.0, Some(&home.0), &picked)
            .unwrap()
            .view;
        let names: Vec<_> = view
            .places
            .iter()
            .map(|place| place.name.as_str())
            .collect();
        assert_eq!(names, ["a%20b.cpp", "a#b.cpp", "a b.cpp", "日本語.cpp"]);
        assert_eq!(view.places[0].location, "~/a%20b.cpp");
    }
}
