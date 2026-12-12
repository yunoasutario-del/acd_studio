// 自力 AC・解説 AC の記録（Phase 33。元の版の D-257。docs/windows-features-plan.md 16 章）
//
// 問題 ID ごとに「自力」「解説」を手で付け、アプリのフォルダの problem-marks.json に残す。
// 形：{ "version": 1, "problems": { "<問題 ID>": { "solved": "self" | "editorial" } } }
// 書き方・権限・読めないときの退避は、ほかの作業データと同じ（D-034〜D-036・D-039・D-041・D-173）。
// 1 件ずつの読めない項目（ID の形が違う・solved が知らない値）は捨てる（F19 の 4）。
// 読むだけ（marks）ではファイルを作らない。書くのは set_mark だけ（16 章の足す条件 b）

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::problem::valid_id;
use crate::storage::{self, Loaded, VERSION};

pub const MARKS_FILE: &str = "problem-marks.json";

// どう解いたか
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Solved {
    // 自力 AC
    #[serde(rename = "self")]
    Own,
    // 解説 AC
    #[serde(rename = "editorial")]
    Editorial,
}

// 問題 ID → 記録（記録のない問題は入らない）
pub type Marks = BTreeMap<String, Solved>;

// 読んでから書くまでを 1 つずつ行う
static LOCK: Mutex<()> = Mutex::new(());

// 読めなかったので退避した先（画面に知らせるまで覚える。history.rs と同じ形。足す条件 d）
static BROKEN: Mutex<Option<PathBuf>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// problems がオブジェクトでなければ None（ファイルごと退避する）。1 件ずつの読めない項目は捨てる
fn parse(value: Value) -> Option<Marks> {
    let problems = value.get("problems")?.as_object()?;
    Some(
        problems
            .iter()
            .filter(|(id, _)| valid_id(id))
            .filter_map(|(id, item)| {
                let solved = serde_json::from_value(item.get("solved")?.clone()).ok()?;
                Some((id.clone(), solved))
            })
            .collect(),
    )
}

fn to_json(marks: &Marks) -> Value {
    let problems: serde_json::Map<String, Value> = marks
        .iter()
        .map(|(id, solved)| (id.clone(), serde_json::json!({ "solved": solved })))
        .collect();
    serde_json::json!({ "version": VERSION, "problems": problems })
}

// ない、または読めない（退避した）ときは記録なし。退避したときは、知らせるために broken に覚える。
// ファイルを読めない（ない以外の失敗）ときはエラー
fn load(dir: &Path, broken: &Mutex<Option<PathBuf>>) -> Result<Marks, String> {
    match storage::load_json(&dir.join(MARKS_FILE), parse)? {
        Loaded::Ok(marks) => Ok(marks),
        Loaded::Missing => Ok(Marks::new()),
        Loaded::Broken(backup) => {
            *lock(broken) = Some(backup);
            Ok(Marks::new())
        }
    }
}

fn save(dir: &Path, marks: &Marks) -> Result<(), String> {
    let bytes = serde_json::to_vec(&to_json(marks))
        .map_err(|_| "自力・解説の記録を保存できません".to_string())?;
    storage::write_atomic(&dir.join(MARKS_FILE), &bytes)
}

fn marks_with(dir: &Path, broken: &Mutex<Option<PathBuf>>) -> Result<Marks, String> {
    let _guard = lock(&LOCK);
    load(dir, broken)
}

fn set_mark_with(
    dir: &Path,
    problem: &str,
    solved: Option<Solved>,
    broken: &Mutex<Option<PathBuf>>,
) -> Result<Marks, String> {
    if !valid_id(problem) {
        return Err("問題の ID が正しくありません".to_string());
    }
    let _guard = lock(&LOCK);
    let mut marks = load(dir, broken)?;
    let changed = match solved {
        Some(solved) => marks.insert(problem.to_string(), solved) != Some(solved),
        None => marks.remove(problem).is_some(),
    };
    // 変わらないときは書かない（記録のない問題を外しても、ファイルを作らない）
    if changed {
        save(dir, &marks)?;
    }
    Ok(marks)
}

// 全部の記録（読むだけ。ファイルがなくても作らない）
pub fn marks(dir: &Path) -> Result<Marks, String> {
    marks_with(dir, &BROKEN)
}

// problem の記録を solved にする（None なら記録を外し、項目を消す）。変えたあとの全部を返す。
// 読めない・書けないときはエラーを返し、ファイルは今のまま（空で上書きしない。足す条件 a）
pub fn set_mark(dir: &Path, problem: &str, solved: Option<Solved>) -> Result<Marks, String> {
    set_mark_with(dir, problem, solved, &BROKEN)
}

// 退避した先を 1 回だけ返す（commands.rs が知らせる）
pub fn take_broken() -> Option<PathBuf> {
    lock(&BROKEN).take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "atcoder-studio-problem-marks-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join(MARKS_FILE)
        }

        fn raw(&self) -> Value {
            serde_json::from_slice(&fs::read(self.file()).unwrap()).unwrap()
        }

        // 退避したファイルの名前
        fn backups(&self) -> Vec<String> {
            fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|name| name.starts_with("problem-marks.broken-"))
                .collect()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn note() -> Mutex<Option<PathBuf>> {
        Mutex::new(None)
    }

    // AC33-01・06：付けた記録を書いて読み直せる。2 つのコンテストにある問題も、問題 ID 1 つで持つ
    #[test]
    fn saves_and_reads_back_marks() {
        let dir = TempDir::new("saves");
        let broken = note();
        set_mark_with(&dir.0, "abc100_a", Some(Solved::Editorial), &broken).unwrap();
        let marks = set_mark_with(&dir.0, "arc058_a", Some(Solved::Own), &broken).unwrap();
        let expected = Marks::from([
            ("abc100_a".to_string(), Solved::Editorial),
            ("arc058_a".to_string(), Solved::Own),
        ]);
        assert_eq!(marks, expected);
        assert_eq!(marks_with(&dir.0, &broken).unwrap(), expected);
        assert_eq!(
            dir.raw(),
            serde_json::json!({
                "version": 1,
                "problems": {
                    "abc100_a": { "solved": "editorial" },
                    "arc058_a": { "solved": "self" }
                }
            })
        );
        // 付け直すと置き換わる
        let marks = set_mark_with(&dir.0, "abc100_a", Some(Solved::Own), &broken).unwrap();
        assert_eq!(marks.get("abc100_a"), Some(&Solved::Own));
        assert_eq!(*lock(&broken), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.file()).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    // AC33-03・足す条件 c：記録を外すと、problems からその項目が消える
    #[test]
    fn clearing_a_mark_removes_the_item() {
        let dir = TempDir::new("clears");
        let broken = note();
        set_mark_with(&dir.0, "abc100_a", Some(Solved::Editorial), &broken).unwrap();
        set_mark_with(&dir.0, "abc100_b", Some(Solved::Own), &broken).unwrap();
        let marks = set_mark_with(&dir.0, "abc100_a", None, &broken).unwrap();
        assert_eq!(marks, Marks::from([("abc100_b".to_string(), Solved::Own)]));
        assert_eq!(
            dir.raw(),
            serde_json::json!({ "version": 1, "problems": { "abc100_b": { "solved": "self" } } })
        );
    }

    // 足す条件 b：読むだけではファイルを作らない。記録のない問題を外しても作らない
    #[test]
    fn reading_does_not_create_the_file() {
        let dir = TempDir::new("missing");
        let broken = note();
        assert_eq!(marks_with(&dir.0, &broken).unwrap(), Marks::new());
        assert!(!dir.file().exists());
        assert_eq!(
            set_mark_with(&dir.0, "abc100_a", None, &broken).unwrap(),
            Marks::new()
        );
        assert!(!dir.file().exists());
    }

    // AC33-07・足す条件 d：JSON として読めない中身は退避し、記録なしで始める。退避先は 1 回だけ覚え、
    // そのあと付けた記録は保存される
    #[test]
    fn moves_a_broken_file_aside_and_notes_it_once() {
        let dir = TempDir::new("broken");
        let broken = note();
        fs::write(dir.file(), "{").unwrap();
        assert_eq!(marks_with(&dir.0, &broken).unwrap(), Marks::new());
        assert!(!dir.file().exists());
        assert_eq!(dir.backups().len(), 1);
        let noted = lock(&broken).take().expect("退避先を覚えるはず");
        assert!(noted.exists());
        let marks = set_mark_with(&dir.0, "abc100_a", Some(Solved::Editorial), &broken).unwrap();
        assert_eq!(marks.len(), 1);
        assert_eq!(dir.raw()["problems"]["abc100_a"]["solved"], "editorial");
        // 2 回目の退避は起きないので、知らせることも増えない
        assert_eq!(*lock(&broken), None);
        assert_eq!(dir.backups().len(), 1);

        // set_mark の中で読んだときに退避が起きても、同じ所に 1 回だけ覚える
        fs::write(dir.file(), r#"{"version": 2, "problems": {}}"#).unwrap();
        let marks = set_mark_with(&dir.0, "abc100_b", Some(Solved::Own), &broken).unwrap();
        assert_eq!(marks, Marks::from([("abc100_b".to_string(), Solved::Own)]));
        assert!(lock(&broken).take().is_some());
        assert_eq!(*lock(&broken), None);
        assert_eq!(dir.backups().len(), 2);
    }

    // problems がオブジェクトでないファイルも退避する
    #[test]
    fn moves_a_file_of_the_wrong_shape_aside() {
        for bad in [
            r#"{"version": 1}"#,
            r#"{"version": 1, "problems": []}"#,
            r#"[1, 2]"#,
        ] {
            let dir = TempDir::new("shape");
            let broken = note();
            fs::write(dir.file(), bad).unwrap();
            assert_eq!(marks_with(&dir.0, &broken).unwrap(), Marks::new(), "{bad}");
            assert_eq!(dir.backups().len(), 1, "{bad}");
            assert!(lock(&broken).is_some(), "{bad}");
        }
    }

    // F19 の 4：1 件ずつの読めない項目だけを捨て、ほかは使う（ファイルは退避しない）
    #[test]
    fn drops_only_unreadable_items() {
        let dir = TempDir::new("items");
        let broken = note();
        fs::write(
            dir.file(),
            r#"{"version": 1, "problems": {
                "abc100_a": { "solved": "editorial" },
                "ABC100_B": { "solved": "self" },
                "../x": { "solved": "self" },
                "abc100_c": { "solved": "maybe" },
                "abc100_d": {},
                "abc100_e": "self",
                "abc100_f": { "solved": "self", "other": 1 }
            }}"#,
        )
        .unwrap();
        let expected = Marks::from([
            ("abc100_a".to_string(), Solved::Editorial),
            ("abc100_f".to_string(), Solved::Own),
        ]);
        assert_eq!(marks_with(&dir.0, &broken).unwrap(), expected);
        assert!(dir.backups().is_empty());
        assert_eq!(*lock(&broken), None);
    }

    // 形の違う問題 ID は断り、ファイルを作らない
    #[test]
    fn rejects_bad_problem_ids() {
        let dir = TempDir::new("ids");
        let broken = note();
        for bad in ["", "../x", "ABC100_A", "abc100 a", &"a".repeat(65)] {
            assert!(
                set_mark_with(&dir.0, bad, Some(Solved::Own), &broken).is_err(),
                "{bad}"
            );
        }
        assert!(!dir.file().exists());
    }

    // 足す条件 a：ファイルを読めない（ない以外の失敗）ときは、エラーを返して書かない（空で上書きしない）
    #[test]
    fn does_not_overwrite_when_the_file_cannot_be_read() {
        let dir = TempDir::new("unreadable");
        let broken = note();
        // ファイルの所にフォルダがあると、読めない（ない、とは違う失敗になる）
        fs::create_dir(dir.file()).unwrap();
        fs::write(dir.file().join("keep.txt"), "x").unwrap();
        assert!(set_mark_with(&dir.0, "abc100_a", Some(Solved::Own), &broken).is_err());
        assert!(marks_with(&dir.0, &broken).is_err());
        assert!(dir.file().is_dir());
        assert!(dir.file().join("keep.txt").exists());
        assert!(dir.backups().is_empty());
        assert_eq!(*lock(&broken), None);
    }
}
