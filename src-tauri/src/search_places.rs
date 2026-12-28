// 検索の「ほかの探す場所」（Phase 44。F34。docs/windows-features-plan.md 28 章）
// 一覧と、場所の検索と、場所のファイルの読み取り専用の読み込み
//
// 前もって指定したファイルとフォルダの一覧。どのフォルダを開いても同じ一覧を使う。
// - 足すのは、Rust 側が出す OS の選ぶ画面で選んだものだけ（commands.rs の add_search_places）。画面から絶対パスは受け取らない
// - 画面には、番号・名前・`~/` の形の場所だけを渡す
// - アプリのフォルダの search-places.json に、ここだけが書く。
//   形：{ "version": 1, "nextId": 3, "places": [{ "id": 1, "path": "<canonicalize したパス>", "kind": "folder" | "file", "enabled": true }] }
//   書き方・権限・読めないときの退避は、ほかの作業データと同じ（D-034〜D-036・D-039・D-041・D-173）
// - 番号は使い回さない（外した場所の番号を、あとで足した場所に付けない。足す条件 c）
// - 指定した場所の中身は、読むだけ。書く経路はない

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::search::{self, LineMatch, MAX_MATCHES, SearchControl, Step, Walk};
use crate::sources;
use crate::storage::{self, Loaded, VERSION};
use crate::workspace::{self, PathError};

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

    // 番号の場所。一覧になければ断る
    pub fn get(&self, dir: &Path, id: u64) -> Result<Place, String> {
        let mut held = self.lock()?;
        Self::list(&mut held, dir)?
            .places
            .into_iter()
            .find(|place| place.id == id)
            .ok_or_else(|| NOT_LISTED.to_string())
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

// ---- 場所の検索 ----

// 1 つの場所で、1 回の検索に見る上限（F34 の 10）。早いほうで止める
pub struct Limits {
    // 見るファイルとフォルダの数の合計
    pub entries: usize,
    pub time: Duration,
}

pub const LIMITS: Limits = Limits {
    entries: 20_000,
    time: Duration::from_secs(30),
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaceStatus {
    Searched,
    // 当たりが上限に達していたので、探していない（0 件とは違う。足す条件 b）
    NotSearched,
    // 見つからない
    Missing,
    // あるが、開けない
    Unreadable,
}

// 場所の中の 1 つのファイルの当たり。開いているフォルダの FileMatches とは名前を変えて、置換に渡せないようにする（F34 の 7）
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceFile {
    // 場所からの相対パス（区切りは `/`）。場所がファイルなら、その名前
    pub place_path: String,
    // 開いているフォルダの中のファイルなら、そのルートからの相対パス（いつものタブで開く。F34 の 6）
    pub workspace_path: Option<String>,
    pub matches: Vec<LineMatch>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceResult {
    pub id: u64,
    pub status: PlaceStatus,
    pub files: Vec<PlaceFile>,
    pub total: usize,
    // 当たりが、全部で MAX_MATCHES 件に達して止めた
    pub truncated: bool,
    pub skipped: usize,
    pub cancelled: bool,
    // 大きすぎるので途中で止めたとき、それまでに見たファイルとフォルダの数
    pub stopped: Option<usize>,
    // 重なるので出さなかった所が、どこに出ているか（開いているフォルダ・上の場所の番号）。足す条件 d
    pub in_workspace: bool,
    pub in_places: Vec<u64>,
    // 重ならないファイルが 1 つもなかった（場所の全部が、ほかに出ている）
    pub all_covered: bool,
}

impl PlaceResult {
    fn new(id: u64, status: PlaceStatus) -> PlaceResult {
        PlaceResult {
            id,
            status,
            files: Vec::new(),
            total: 0,
            truncated: false,
            skipped: 0,
            cancelled: false,
            stopped: None,
            in_workspace: false,
            in_places: Vec::new(),
            all_covered: false,
        }
    }

    fn cancelled(id: u64) -> PlaceResult {
        PlaceResult {
            cancelled: true,
            ..PlaceResult::new(id, PlaceStatus::Searched)
        }
    }
}

// 場所の今の実際の場所と、探し始めるフォルダ。種類が変わっていれば、なくなったものとして扱う
fn locate(place: &Place) -> Option<(PathBuf, PathBuf)> {
    let real = place.path.canonicalize().ok()?;
    if kind_of(&real) != Some(place.kind) {
        return None;
    }
    let root = match place.kind {
        PlaceKind::Folder => real.clone(),
        PlaceKind::File => real.parent()?.to_path_buf(),
    };
    Some((real, root))
}

// 開いているフォルダの検索が見る所か（F34 の 9）。検索が読まないフォルダ（target など）の中は、見ない所
fn covered_by(workspace: &Path, path: &Path, is_dir: bool) -> bool {
    let Ok(inside) = path.strip_prefix(workspace) else {
        return false;
    };
    let folders = if is_dir {
        Some(inside)
    } else {
        inside.parent()
    };
    !folders
        .into_iter()
        .flat_map(Path::components)
        .any(|part| is_skipped(part.as_os_str()))
}

fn is_skipped(name: &OsStr) -> bool {
    search::SKIPPED_DIRS.iter().any(|skipped| name == *skipped)
}

// 1 つの場所を探す。run は、開いているフォルダの検索と同じ番号（SearchControl::join）。workspace は開いているフォルダ。
// elapsed は、この場所を探し始めてからの時間（テストでは偽のもの）
pub fn search_place(
    place: &Place,
    workspace: Option<&Path>,
    regex: &Regex,
    control: &SearchControl,
    run: u64,
    limits: &Limits,
    elapsed: &dyn Fn() -> Duration,
) -> PlaceResult {
    if !control.join(run) {
        return PlaceResult::cancelled(place.id);
    }
    let Some(before) = control.progress(run).map(|progress| progress.total) else {
        return PlaceResult::cancelled(place.id);
    };
    if before >= MAX_MATCHES {
        return PlaceResult::new(place.id, PlaceStatus::NotSearched);
    }
    let Some((real, root)) = locate(place) else {
        return PlaceResult::new(place.id, PlaceStatus::Missing);
    };
    if place.kind == PlaceKind::Folder && fs::read_dir(&real).is_err() {
        return PlaceResult::new(place.id, PlaceStatus::Unreadable);
    }
    let mut result = PlaceResult::new(place.id, PlaceStatus::Searched);
    // 見たものの数と、重ならなかったファイルの数
    let mut entries = 0;
    let mut own = 0;
    let mut step = |path: &Path, is_dir: bool| -> Step {
        if entries >= limits.entries || elapsed() >= limits.time {
            result.stopped = Some(entries);
            return Step::Stop;
        }
        entries += 1;
        if workspace.is_some_and(|workspace| covered_by(workspace, path, is_dir)) {
            result.in_workspace = true;
            return Step::Skip;
        }
        if is_dir {
            return Step::Enter;
        }
        let Some(mut progress) = control.progress(run) else {
            // もっと新しい検索が始まった
            result.cancelled = true;
            return Step::Stop;
        };
        match progress.seen.get(path) {
            // 上の場所で見たファイル
            Some(other) => {
                if !result.in_places.contains(other) {
                    result.in_places.push(*other);
                }
                Step::Skip
            }
            None => {
                progress.seen.insert(path.to_path_buf(), place.id);
                own += 1;
                Step::Enter
            }
        }
    };
    let mut walk = Walk::new(&root, regex, control, run, MAX_MATCHES - before);
    // 場所そのものが、開いているフォルダの検索が見る所に入っていれば、中をたどらない
    match (place.kind, step(&real, place.kind == PlaceKind::Folder)) {
        (PlaceKind::Folder, Step::Enter) => {
            walk.folder("", &mut step);
        }
        (PlaceKind::File, Step::Enter) => {
            walk.file(&name_of(&real));
        }
        _ => {}
    }
    let found = walk.result;
    result.cancelled |= found.cancelled;
    result.all_covered = own == 0
        && result.stopped.is_none()
        && (result.in_workspace || !result.in_places.is_empty());
    result.total = found.total;
    result.truncated = found.truncated;
    result.skipped = found.skipped;
    result.files = found
        .files
        .into_iter()
        .map(|file| PlaceFile {
            workspace_path: workspace
                .and_then(|workspace| inside_workspace(workspace, &root.join(&file.path))),
            place_path: file.path,
            matches: file.matches,
        })
        .collect();
    match control.progress(run) {
        Some(mut progress) => progress.total += result.total,
        None => result.cancelled = true,
    }
    result
}

// 開いているフォルダの中のファイルなら、そのルートからの相対パス（`/` 区切り）
fn inside_workspace(workspace: &Path, path: &Path) -> Option<String> {
    let parts = path
        .strip_prefix(workspace)
        .ok()?
        .components()
        .map(|part| part.as_os_str().to_str())
        .collect::<Option<Vec<_>>>()?;
    Some(parts.join("/"))
}

// ---- 場所のファイルを読み取り専用で開く ----

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceSource {
    pub content: String,
    // 画面に出す場所（ホームの中なら ~/ で始める）
    pub location: String,
}

// 場所の中のファイルを読む。読めるのは、検索が見るファイルだけ（場所の外・リンクの先・読まないフォルダの中・
// 大きすぎるもの・文字でないものは断る）。拡張子は見ない
pub fn read_place_file(
    place: &Place,
    relative: &str,
    home: Option<&Path>,
) -> Result<PlaceSource, String> {
    let gone =
        || "ファイルが見つかりません（外で消えたか、名前が変わったかもしれません）".to_string();
    let refused = || "ほかの探す場所の中のファイルではありません".to_string();
    let (real, root) = locate(place).ok_or_else(gone)?;
    let file = workspace::resolve(&root, relative).map_err(|error| match error {
        PathError::NotFound => gone(),
        _ => refused(),
    })?;
    match place.kind {
        // 場所がファイルなら、そのファイルだけ（同じフォルダのほかのファイルは読めない）
        PlaceKind::File if file != real => return Err(refused()),
        PlaceKind::File => {}
        PlaceKind::Folder => {
            // 途中のリンクと、読まないフォルダは、検索と同じく通らない
            let mut at = root.clone();
            let mut parts = Path::new(relative).components().peekable();
            while let Some(part) = parts.next() {
                at.push(part);
                let link = fs::symlink_metadata(&at)
                    .map_err(|_| gone())?
                    .file_type()
                    .is_symlink();
                if link || (parts.peek().is_some() && is_skipped(part.as_os_str())) {
                    return Err(refused());
                }
            }
        }
    }
    if !file.is_file() {
        return Err(refused());
    }
    let content = search::read_text(&file).ok_or_else(|| {
        "開けないファイルです（1 MB より大きい・文字のファイルでないなど）".to_string()
    })?;
    Ok(PlaceSource {
        content,
        location: sources::shown_location(&file, home),
    })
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
    fn place(id: u64, path: &Path) -> Place {
        let path = path.canonicalize().unwrap();
        Place {
            id,
            kind: kind_of(&path).unwrap(),
            path,
            enabled: true,
        }
    }

    fn regex(pattern: &str) -> Regex {
        search::build_regex(&search::SearchQuery {
            pattern: pattern.to_string(),
            case_sensitive: false,
            whole_word: false,
            regex: false,
        })
        .unwrap()
    }

    // 1 回の検索として、場所を順に探す
    fn search_all(places: &[Place], workspace: Option<&Path>, pattern: &str) -> Vec<PlaceResult> {
        let control = SearchControl::default();
        places
            .iter()
            .map(|place| {
                search_place(
                    place,
                    workspace,
                    &regex(pattern),
                    &control,
                    1,
                    &LIMITS,
                    &|| Duration::ZERO,
                )
            })
            .collect()
    }

    fn paths(result: &PlaceResult) -> Vec<&str> {
        result
            .files
            .iter()
            .map(|file| file.place_path.as_str())
            .collect()
    }

    // ソースコードだけの平らなフォルダ（a）・深いフォルダ（b）・アプリが作った形（c）を、探して開ける。
    // 足りないものを知らせず、何も作らない（AC44-02〜05・09）
    #[test]
    fn searches_and_opens_the_three_shapes() {
        let home = TempDir::new("shapes");
        home.file("flat/a.cpp", "int main() {\n  int needle;\n}\n");
        home.file("flat/b.txt", "needle\n");
        home.file("flat/c.md", "# needle\n");
        home.file("deep/abc001/x/y/a.cpp", "needle");
        home.file("deep/abc002/a.cpp", "needle");
        home.file("made/abc003_a/Cargo.toml", "# needle");
        home.file("made/abc003_a/src/main.rs", "// needle");
        home.file("made/abc003_a/target/debug/x.rs", "// needle");
        home.file("made/abc003_a/tests/examples/sample-1.in", "needle");
        home.file("made/abc003_a/tests/gen.rs", "// needle");
        let before = snapshot(&home.0);
        let places: Vec<Place> = ["flat", "deep", "made"]
            .iter()
            .zip(1..)
            .map(|(name, id)| place(id, &home.0.join(name)))
            .collect();
        let found = search_all(&places, None, "NEEDLE");
        assert_eq!(paths(&found[0]), ["a.cpp", "b.txt", "c.md"]);
        assert_eq!(paths(&found[1]), ["abc001/x/y/a.cpp", "abc002/a.cpp"]);
        assert_eq!(
            paths(&found[2]),
            [
                "abc003_a/Cargo.toml",
                "abc003_a/src/main.rs",
                "abc003_a/tests/examples/sample-1.in",
                "abc003_a/tests/gen.rs"
            ]
        );
        let first = &found[0].files[0].matches[0];
        assert_eq!((first.line, first.column), (2, 7));
        for (result, place) in found.iter().zip(&places) {
            assert_eq!(result.status, PlaceStatus::Searched);
            assert_eq!(result.skipped, 0);
            assert!(!result.truncated && !result.cancelled && result.stopped.is_none());
            assert!(!result.in_workspace && result.in_places.is_empty() && !result.all_covered);
            // 当たりは、どれも開ける
            for file in &result.files {
                assert_eq!(file.workspace_path, None);
                let read = read_place_file(place, &file.place_path, Some(&home.0)).unwrap();
                assert!(read.content.contains("needle"));
                assert!(
                    read.location.starts_with("~/") && read.location.ends_with(&file.place_path)
                );
            }
        }
        assert_eq!(snapshot(&home.0), before);
    }

    // 読まないものの決まりは、今の検索と同じ（AC44-06）
    #[test]
    fn follows_the_same_rules_as_the_search() {
        let home = TempDir::new("rules");
        home.file("lib/a.cpp", "let");
        for skipped in ["target", ".git", "node_modules"] {
            home.file(&format!("lib/{skipped}/x.cpp"), "let");
            home.file(&format!("lib/deep/{skipped}/x.cpp"), "let");
        }
        home.file("lib/bin.dat", "let\0");
        home.file("lib/big.txt", &"let ".repeat(300_000));
        fs::write(home.0.join("lib/latin1.txt"), b"let \xff").unwrap();
        let lib = place(1, &home.0.join("lib"));
        let found = &search_all(std::slice::from_ref(&lib), None, "let")[0];
        assert_eq!(paths(found), ["a.cpp"]);
        assert_eq!(found.skipped, 3);
        // 今の検索で同じフォルダを探した結果とも同じ
        let control = SearchControl::default();
        let generation = control.begin();
        let same = search::search(&lib.path, &regex("let"), &control, generation);
        assert_eq!((same.total, same.skipped), (found.total, found.skipped));
        // 開くときも同じ
        for refused in [
            "target/x.cpp",
            "deep/.git/x.cpp",
            "bin.dat",
            "big.txt",
            "latin1.txt",
        ] {
            assert!(read_place_file(&lib, refused, None).is_err(), "{refused}");
        }
    }

    // リンク（ジャンクション）は、探すときも開くときもたどらない（AC44-06・11）
    #[cfg(windows)]
    #[test]
    fn does_not_follow_junctions() {
        let home = TempDir::new("links");
        home.file("lib/a.cpp", "let");
        home.file("lib/inner/b.cpp", "let");
        home.file("outside/secret.cpp", "let");
        let _out = crate::win::TestJunction::new(&home.0.join("lib/out"), &home.0.join("outside"));
        let _in = crate::win::TestJunction::new(&home.0.join("lib/in"), &home.0.join("lib/inner"));
        let lib = place(1, &home.0.join("lib"));
        let found = &search_all(std::slice::from_ref(&lib), None, "let")[0];
        assert_eq!(paths(found), ["a.cpp", "inner/b.cpp"]);
        assert!(read_place_file(&lib, "out/secret.cpp", None).is_err());
        assert!(read_place_file(&lib, "in/b.cpp", None).is_err());
        assert!(read_place_file(&lib, "inner/b.cpp", None).is_ok());
    }

    // 場所の外は読めない。場所がファイルなら、そのファイルだけ（AC44-11）
    #[test]
    fn reads_nothing_outside_the_place() {
        let home = TempDir::new("outside");
        home.file("lib/a.cpp", "a");
        home.file("lib/sub/b.cpp", "b");
        let other = home.file("other.cpp", "secret");
        let single = home.file("one.cpp", "one");
        let lib = place(1, &home.0.join("lib"));
        for refused in [
            "../other.cpp",
            "sub/../../other.cpp",
            "/a.cpp",
            "sub//b.cpp",
            "",
            "sub",
            "none.cpp",
            &other.to_string_lossy(),
        ] {
            let error = read_place_file(&lib, refused, None).unwrap_err();
            // 断る文に、場所を出さない
            assert!(!error.contains("other"), "{error}");
        }
        assert_eq!(
            read_place_file(&lib, "sub/b.cpp", None).unwrap().content,
            "b"
        );
        let single = place(2, &single);
        assert_eq!(
            read_place_file(&single, "one.cpp", None).unwrap().content,
            "one"
        );
        assert!(read_place_file(&single, "other.cpp", None).is_err());
        assert!(read_place_file(&single, "lib/a.cpp", None).is_err());
        let found = &search_all(&[single], None, "e")[0];
        assert_eq!(paths(found), ["one.cpp"]);
    }

    // 名前に記号があるファイルも、そのままの名前で見つかり、開ける（足す条件 e）
    #[test]
    fn finds_and_opens_names_with_symbols() {
        let home = TempDir::new("symbols");
        let names = ["a b.cpp", "a#b.cpp", "a%20b.cpp", "日本語 100%.cpp"];
        for name in names {
            home.file(&format!("lib/{name}"), &format!("needle {name}"));
            home.file(&format!("lib/100% #1/{name}"), "x");
        }
        let lib = place(1, &home.0.join("lib"));
        let found = &search_all(std::slice::from_ref(&lib), None, "needle")[0];
        assert_eq!(paths(found), names);
        for name in names {
            let read = read_place_file(&lib, name, Some(&home.0)).unwrap();
            assert_eq!(read.content, format!("needle {name}"));
            assert_eq!(read.location, format!("~/lib/{name}"));
            let deep = format!("100% #1/{name}");
            assert_eq!(read_place_file(&lib, &deep, None).unwrap().content, "x");
        }
    }

    // 開いているフォルダと、場所どうしの重なりは 1 回だけ出し、どこに出ているかを返す（AC44-14・足す条件 d）
    #[test]
    fn shows_overlaps_once_and_tells_where() {
        let home = TempDir::new("overlap");
        home.file("all/ws/a.cpp", "let");
        home.file("all/ws/sub/b.cpp", "let");
        home.file("all/ws/target/gen.rs", "let");
        home.file("all/lib/c.cpp", "let");
        home.file("all/lib/in/d.cpp", "let");
        let workspace = home.0.join("all/ws");
        let at = |id, relative: &str| place(id, &home.0.join(relative));
        let found = search_all(
            &[
                // 1：開いているフォルダの中、2：開いているフォルダそのもの、3：その中のファイル
                at(1, "all/ws/sub"),
                at(2, "all/ws"),
                at(3, "all/ws/a.cpp"),
                // 4：開いているフォルダの検索が読まない所は、足せば探す
                at(4, "all/ws/target"),
                // 5：上の場所になる、6：5 と開いているフォルダを含む、7：全部が 5 に入っている
                at(5, "all/lib/in"),
                at(6, "all"),
                at(7, "all/lib/in/d.cpp"),
            ],
            Some(&workspace),
            "let",
        );
        for covered in &found[..3] {
            assert!(covered.files.is_empty());
            assert!(covered.in_workspace && covered.all_covered && covered.in_places.is_empty());
        }
        assert_eq!(paths(&found[3]), ["gen.rs"]);
        // 開いているフォルダの中のファイルなので、いつものタブで開ける
        assert_eq!(
            found[3].files[0].workspace_path.as_deref(),
            Some("target/gen.rs")
        );
        assert!(!found[3].in_workspace && !found[3].all_covered);
        assert_eq!(paths(&found[4]), ["d.cpp"]);
        assert_eq!(paths(&found[5]), ["lib/c.cpp"]);
        assert!(found[5].in_workspace && !found[5].all_covered);
        assert_eq!(found[5].in_places, [5]);
        assert!(found[6].files.is_empty() && found[6].all_covered);
        assert_eq!(found[6].in_places, [5]);
        // 中に何もない場所は、重なりとは言わない
        fs::create_dir_all(home.0.join("empty")).unwrap();
        let empty = &search_all(&[at(8, "empty")], Some(&workspace), "let")[0];
        assert!(!empty.all_covered && !empty.in_workspace);
    }

    // 大きすぎる場所は、数か時間で止めて、それまでの当たりを残す。見ていない所は、下の場所で見る（AC44-15・F34 の 10）
    #[test]
    fn stops_a_large_place_and_keeps_what_it_found() {
        let home = TempDir::new("limits");
        for n in 0..6 {
            home.file(&format!("lib/f{n}.cpp"), "let");
        }
        home.file("lib/z/last.cpp", "let");
        let lib = place(1, &home.0.join("lib"));
        let inner = place(2, &home.0.join("lib/z"));
        let control = SearchControl::default();
        // 場所そのものも 1 つと数える
        let few = Limits {
            entries: 4,
            time: Duration::from_secs(30),
        };
        let zero = || Duration::ZERO;
        let found = search_place(&lib, None, &regex("let"), &control, 1, &few, &zero);
        assert_eq!(paths(&found), ["f0.cpp", "f1.cpp", "f2.cpp"]);
        assert_eq!((found.stopped, found.truncated), (Some(4), false));
        let rest = search_place(&inner, None, &regex("let"), &control, 1, &few, &zero);
        assert_eq!(paths(&rest), ["last.cpp"]);
        assert!(rest.in_places.is_empty());
        // 時間（1 つ見るたびに 10 秒たつ偽の時計）
        let ticks = std::cell::Cell::new(0);
        let clock = || {
            ticks.set(ticks.get() + 1);
            Duration::from_secs(10 * (ticks.get() - 1))
        };
        let control = SearchControl::default();
        let found = search_place(&lib, None, &regex("let"), &control, 1, &LIMITS, &clock);
        assert_eq!(paths(&found), ["f0.cpp", "f1.cpp"]);
        assert_eq!(found.stopped, Some(3));
        // ちょうど上限の数なら、止めたことにしない
        let exact = Limits {
            entries: 9,
            time: Duration::from_secs(30),
        };
        let control = SearchControl::default();
        let found = search_place(&lib, None, &regex("let"), &control, 1, &exact, &zero);
        assert_eq!((found.total, found.stopped), (7, None));
    }

    // 当たりは全部で 2,000 件まで。達したあとの場所は、0 件でなく「探していない」（AC44-15・足す条件 b）
    #[test]
    fn tells_places_not_searched_after_the_limit() {
        let home = TempDir::new("total");
        home.file("a/x.txt", &"x\n".repeat(10));
        home.file("b/x.txt", "x\n");
        let places = [place(1, &home.0.join("a")), place(2, &home.0.join("b"))];
        let run = |used: usize| {
            let control = SearchControl::default();
            assert!(control.join(7));
            // 開いているフォルダで used 件見つけたあと
            control.progress(7).unwrap().total = used;
            places
                .iter()
                .map(|place| {
                    search_place(place, None, &regex("x"), &control, 7, &LIMITS, &|| {
                        Duration::ZERO
                    })
                })
                .collect::<Vec<_>>()
        };
        let found = run(MAX_MATCHES - 5);
        assert_eq!((found[0].total, found[0].truncated), (5, true));
        assert_eq!(found[0].status, PlaceStatus::Searched);
        assert_eq!(found[1].status, PlaceStatus::NotSearched);
        let found = run(MAX_MATCHES);
        assert!(
            found
                .iter()
                .all(|result| result.status == PlaceStatus::NotSearched)
        );
        let found = run(MAX_MATCHES - 11);
        assert_eq!((found[0].total, found[1].total), (10, 1));
        assert!(!found[1].truncated);
    }

    // 新しい検索が始まったら、古い検索の場所だけが止まる。古い検索の次の場所が届いても、新しい検索は止まらない（足す条件 a）
    #[test]
    fn only_the_old_search_stops() {
        let home = TempDir::new("stale");
        for name in ["a/1.cpp", "a/2.cpp", "a/3.cpp", "b/1.cpp"] {
            home.file(name, "let");
        }
        let (a, b) = (place(1, &home.0.join("a")), place(2, &home.0.join("b")));
        let control = SearchControl::default();
        let look = |place: &Place, run, clock: &dyn Fn() -> Duration| {
            search_place(place, None, &regex("let"), &control, run, &LIMITS, clock)
        };
        let zero = || Duration::ZERO;
        // 検索 20 が場所 a を探している途中で、検索 21 が始まる
        let ticks = std::cell::Cell::new(0);
        let interrupt = || {
            ticks.set(ticks.get() + 1);
            if ticks.get() == 3 {
                assert!(control.join(21));
                control.progress(21).unwrap().total = 1;
            }
            Duration::ZERO
        };
        assert!(look(&a, 20, &interrupt).cancelled);
        // 検索 21 の場所を探している途中で、検索 20 の「次の場所」が届く
        let ticks = std::cell::Cell::new(0);
        let late = || {
            ticks.set(ticks.get() + 1);
            if ticks.get() == 2 {
                assert!(look(&b, 20, &zero).cancelled);
            }
            Duration::ZERO
        };
        let found = look(&a, 21, &late);
        assert!(!found.cancelled);
        assert_eq!(found.total, 3);
        assert_eq!(look(&b, 21, &zero).total, 1);
        assert_eq!(control.progress(21).unwrap().total, 5);
    }

    // なくなった場所は「見つかりません」になり、ほかの場所は探し続ける（AC44-16）
    #[test]
    fn goes_on_after_a_missing_place() {
        let home = TempDir::new("gone");
        home.file("a/x.cpp", "let");
        home.file("b/x.cpp", "let");
        let places = [place(1, &home.0.join("a")), place(2, &home.0.join("b"))];
        fs::remove_dir_all(home.0.join("a")).unwrap();
        let found = search_all(&places, None, "let");
        assert_eq!(found[0].status, PlaceStatus::Missing);
        assert_eq!(found[1].total, 1);
        assert!(read_place_file(&places[0], "x.cpp", None).is_err());
        // フォルダだった場所が、同じ名前のファイルに変わったときも同じ
        home.file("a", "let");
        let found = search_all(&places, None, "let");
        assert_eq!(found[0].status, PlaceStatus::Missing);
        assert!(read_place_file(&places[0], "a", None).is_err());
    }

    // 番号から場所を引く。外した場所・一覧にない番号は断る（AC44-11・足す条件 c）
    #[test]
    fn finds_places_only_in_the_list() {
        let app = TempDir::new("get-app");
        let home = TempDir::new("get-home");
        home.file("a/x.cpp", "a");
        home.file("b/x.cpp", "b");
        let state = PlacesState::default();
        let view = state.add(&app.0, None, &[home.0.join("a")]).unwrap().view;
        let old = view.places[0].id;
        assert_eq!(state.get(&app.0, old).unwrap().path, home.0.join("a"));
        state.remove(&app.0, None, old).unwrap();
        state.add(&app.0, None, &[home.0.join("b")]).unwrap();
        // 前のタブの番号で、あとから足した場所のファイルを読まない
        assert!(state.get(&app.0, old).is_err());
        assert!(PlacesState::default().get(&app.0, old).is_err());
    }
}
