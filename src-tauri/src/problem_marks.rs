// 自力 AC・解説 AC の記録（Phase 33。元の版の D-257。docs/windows-features-plan.md 16 章）と、
// 解き直しの印（Phase 34。元の版の D-258。17 章）
//
// 問題 ID ごとに「自力」「解説」と「解き直す」を手で付け、アプリのフォルダの problem-marks.json に残す。
// 形：{ "version": 1, "problems": { "<問題 ID>": { "solved": "self" | "editorial", "solvedOn": "YYYY-MM-DD", "retry": "YYYY-MM-DD" } } }
// （solved・retry は、どちらもないこともある。両方なければ項目を入れない。solvedOn は「自力」「解説」を付けた日で、
// solved があるときだけ入る。Phase 37 で足した。F23）
// 書き方・権限・読めないときの退避は、ほかの作業データと同じ（D-034〜D-036・D-039・D-041・D-173）。
// 1 件ずつの読めない値（ID の形が違う・solved が知らない値・retry が日付の形でない）は捨てる（F19 の 4）。
// 読むだけ（marks）ではファイルを作らない。書くのは set_mark・set_retry だけ（16 章の足す条件 b）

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

// 問題ごとの入れ物（Phase 34 で retry を足した。F20 の 1。Phase 37 で solved_on を足した。F23）。
// solved も retry もなければ、項目を入れない
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Mark {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub solved: Option<Solved>,
    // 「自力」「解説」を付けた日（"YYYY-MM-DD"。手元の日付を画面が渡す。F23 の 1）。solved があるときだけ持つ。
    // Phase 36 までに付けた記録にはない
    #[serde(rename = "solvedOn", skip_serializing_if = "Option::is_none")]
    pub solved_on: Option<String>,
    // 解き直しの印を付けた日（"YYYY-MM-DD"。手元の日付を画面が渡す。F20 の 2）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry: Option<String>,
}

impl Mark {
    fn is_empty(&self) -> bool {
        self.solved.is_none() && self.retry.is_none()
    }
}

// 問題 ID → 記録（記録のない問題は入らない）
pub type Marks = BTreeMap<String, Mark>;

// 付けた日の形か："YYYY-MM-DD" のぴったりの形（ASCII の数字だけ・10 文字・5 文字目と 8 文字目が -）で、
// 月が 1〜12、日が 1〜31（17 章の足す条件 b）
pub fn valid_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let number = |range: std::ops::Range<usize>| ascii_number(&bytes[range]);
    match (number(0..4), number(5..7), number(8..10)) {
        (Some(_), Some(month), Some(day)) => (1..=12).contains(&month) && (1..=31).contains(&day),
        _ => false,
    }
}

// ASCII の数字だけの並びを数にする（ほかの文字があれば None）。scaffold.rs の日時の確かめでも使う
pub fn ascii_number(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() {
        return None;
    }
    bytes.iter().try_fold(0u32, |number, byte| {
        byte.is_ascii_digit()
            .then(|| number * 10 + u32::from(byte - b'0'))
    })
}

// 読んでから書くまでを 1 つずつ行う
static LOCK: Mutex<()> = Mutex::new(());

// 読めなかったので退避した先（画面に知らせるまで覚える。history.rs と同じ形。足す条件 d）
static BROKEN: Mutex<Option<PathBuf>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// 1 件の入れ物。オブジェクトでなければ None。solved は知っている値だけ、retry は日付の形だけを使い、
// 両方なければ None（項目を捨てる）
fn parse_mark(item: &Value) -> Option<Mark> {
    let item = item.as_object()?;
    let solved: Option<Solved> = item
        .get("solved")
        .and_then(|solved| serde_json::from_value(solved.clone()).ok());
    let mark = Mark {
        solved,
        // 付けた日は、solved があって日付の形のときだけ使う（F23 の 2）
        solved_on: solved
            .and(item.get("solvedOn"))
            .and_then(Value::as_str)
            .filter(|on| valid_date(on))
            .map(str::to_string),
        retry: item
            .get("retry")
            .and_then(Value::as_str)
            .filter(|on| valid_date(on))
            .map(str::to_string),
    };
    (!mark.is_empty()).then_some(mark)
}

// problems がオブジェクトでなければ None（ファイルごと退避する）。1 件ずつの読めない項目は捨てる
fn parse(value: Value) -> Option<Marks> {
    let problems = value.get("problems")?.as_object()?;
    Some(
        problems
            .iter()
            .filter(|(id, _)| valid_id(id))
            .filter_map(|(id, item)| Some((id.clone(), parse_mark(item)?)))
            .collect(),
    )
}

fn to_json(marks: &Marks) -> Value {
    let problems: serde_json::Map<String, Value> = marks
        .iter()
        .map(|(id, mark)| {
            let mut item = serde_json::Map::new();
            if let Some(solved) = mark.solved {
                item.insert("solved".to_string(), serde_json::json!(solved));
                if let Some(on) = &mark.solved_on {
                    item.insert("solvedOn".to_string(), serde_json::json!(on));
                }
            }
            if let Some(retry) = &mark.retry {
                item.insert("retry".to_string(), serde_json::json!(retry));
            }
            (id.clone(), Value::Object(item))
        })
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

// problem の入れ物を change で変えて保存し、変えたあとの全部を返す。入れ物が空になったら項目を消す
// （16 章の足す条件 c を、Phase 34 で「入れ物が空になったら消す」に広げた）
fn update_with(
    dir: &Path,
    problem: &str,
    broken: &Mutex<Option<PathBuf>>,
    change: impl FnOnce(&mut Mark),
) -> Result<Marks, String> {
    if !valid_id(problem) {
        return Err("問題の ID が正しくありません".to_string());
    }
    let _guard = lock(&LOCK);
    let mut marks = load(dir, broken)?;
    let before = marks.get(problem).cloned().unwrap_or_default();
    let mut after = before.clone();
    change(&mut after);
    // 変わらないときは書かない（記録のない問題を外しても、ファイルを作らない）
    if after == before {
        return Ok(marks);
    }
    if after.is_empty() {
        marks.remove(problem);
    } else {
        marks.insert(problem.to_string(), after);
    }
    save(dir, &marks)?;
    Ok(marks)
}

// solved だけを変える（retry は残す）。solved が変わったら、付けた日を on にする（外したら消す）。
// 同じ値を付け直したときは、日付を変えない（F23 の 5）。付けるときは、on の形を確かめてから使う（F23 の 1）
fn set_mark_with(
    dir: &Path,
    problem: &str,
    solved: Option<Solved>,
    on: Option<&str>,
    broken: &Mutex<Option<PathBuf>>,
) -> Result<Marks, String> {
    let on = match solved {
        Some(_) => match on {
            Some(on) if valid_date(on) => Some(on),
            _ => return Err("付けた日の形が正しくありません".to_string()),
        },
        None => None,
    };
    update_with(dir, problem, broken, |mark| {
        if mark.solved != solved {
            mark.solved = solved;
            mark.solved_on = on.map(str::to_string);
        }
    })
}

// retry だけを変える（solved は残す）。付ける日は、形を確かめてから使う（17 章の足す条件 b）
fn set_retry_with(
    dir: &Path,
    problem: &str,
    on: Option<&str>,
    broken: &Mutex<Option<PathBuf>>,
) -> Result<Marks, String> {
    if on.is_some_and(|on| !valid_date(on)) {
        return Err("付けた日の形が正しくありません".to_string());
    }
    update_with(dir, problem, broken, |mark| {
        mark.retry = on.map(str::to_string)
    })
}

// 全部の記録（読むだけ。ファイルがなくても作らない）
pub fn marks(dir: &Path) -> Result<Marks, String> {
    marks_with(dir, &BROKEN)
}

// problem の記録を solved にする（None なら記録を外し、項目を消す）。on は付けた日（"YYYY-MM-DD"。solved があるとき要る）。
// 変えたあとの全部を返す。日の形が違う・読めない・書けないときはエラーを返し、ファイルは今のまま（空で上書きしない。足す条件 a）
pub fn set_mark(
    dir: &Path,
    problem: &str,
    solved: Option<Solved>,
    on: Option<&str>,
) -> Result<Marks, String> {
    set_mark_with(dir, problem, solved, on, &BROKEN)
}

// problem の解き直しの印を、on の日（"YYYY-MM-DD"）にする（None なら外す。solved がなければ項目を消す）。
// 変えたあとの全部を返す。日の形が違う・読めない・書けないときはエラー（ファイルは今のまま）
pub fn set_retry(dir: &Path, problem: &str, on: Option<&str>) -> Result<Marks, String> {
    set_retry_with(dir, problem, on, &BROKEN)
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

    // solved だけの入れ物（Phase 34 で記録の型を入れ物にした。F20 の 1）
    fn solved(solved: Solved) -> Mark {
        Mark {
            solved: Some(solved),
            solved_on: None,
            retry: None,
        }
    }

    // retry だけの入れ物
    fn retry(on: &str) -> Mark {
        Mark {
            solved: None,
            solved_on: None,
            retry: Some(on.to_string()),
        }
    }

    // solved と付けた日の入れ物（Phase 37。F23）
    fn dated(solved: Solved, on: &str) -> Mark {
        Mark {
            solved: Some(solved),
            solved_on: Some(on.to_string()),
            retry: None,
        }
    }

    // テストで付ける日
    const DAY: &str = "2026-11-12";
    const NEXT_DAY: &str = "2026-11-13";

    // AC33-01・06：付けた記録を書いて読み直せる。2 つのコンテストにある問題も、問題 ID 1 つで持つ
    #[test]
    fn saves_and_reads_back_marks() {
        let dir = TempDir::new("saves");
        let broken = note();
        set_mark_with(
            &dir.0,
            "abc100_a",
            Some(Solved::Editorial),
            Some(DAY),
            &broken,
        )
        .unwrap();
        let marks =
            set_mark_with(&dir.0, "arc058_a", Some(Solved::Own), Some(DAY), &broken).unwrap();
        let expected = Marks::from([
            ("abc100_a".to_string(), dated(Solved::Editorial, DAY)),
            ("arc058_a".to_string(), dated(Solved::Own, DAY)),
        ]);
        assert_eq!(marks, expected);
        assert_eq!(marks_with(&dir.0, &broken).unwrap(), expected);
        assert_eq!(
            dir.raw(),
            serde_json::json!({
                "version": 1,
                "problems": {
                    "abc100_a": { "solved": "editorial", "solvedOn": DAY },
                    "arc058_a": { "solved": "self", "solvedOn": DAY }
                }
            })
        );
        // 付け直すと置き換わる
        let marks = set_mark_with(
            &dir.0,
            "abc100_a",
            Some(Solved::Own),
            Some(NEXT_DAY),
            &broken,
        )
        .unwrap();
        assert_eq!(marks.get("abc100_a"), Some(&dated(Solved::Own, NEXT_DAY)));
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
        set_mark_with(
            &dir.0,
            "abc100_a",
            Some(Solved::Editorial),
            Some(DAY),
            &broken,
        )
        .unwrap();
        set_mark_with(&dir.0, "abc100_b", Some(Solved::Own), Some(DAY), &broken).unwrap();
        let marks = set_mark_with(&dir.0, "abc100_a", None, None, &broken).unwrap();
        assert_eq!(
            marks,
            Marks::from([("abc100_b".to_string(), dated(Solved::Own, DAY))])
        );
        assert_eq!(
            dir.raw(),
            serde_json::json!({ "version": 1, "problems": { "abc100_b": { "solved": "self", "solvedOn": DAY } } })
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
            set_mark_with(&dir.0, "abc100_a", None, None, &broken).unwrap(),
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
        let marks = set_mark_with(
            &dir.0,
            "abc100_a",
            Some(Solved::Editorial),
            Some(DAY),
            &broken,
        )
        .unwrap();
        assert_eq!(marks.len(), 1);
        assert_eq!(dir.raw()["problems"]["abc100_a"]["solved"], "editorial");
        // 2 回目の退避は起きないので、知らせることも増えない
        assert_eq!(*lock(&broken), None);
        assert_eq!(dir.backups().len(), 1);

        // set_mark の中で読んだときに退避が起きても、同じ所に 1 回だけ覚える
        fs::write(dir.file(), r#"{"version": 2, "problems": {}}"#).unwrap();
        let marks =
            set_mark_with(&dir.0, "abc100_b", Some(Solved::Own), Some(DAY), &broken).unwrap();
        assert_eq!(
            marks,
            Marks::from([("abc100_b".to_string(), dated(Solved::Own, DAY))])
        );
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
            ("abc100_a".to_string(), solved(Solved::Editorial)),
            ("abc100_f".to_string(), solved(Solved::Own)),
        ]);
        assert_eq!(marks_with(&dir.0, &broken).unwrap(), expected);
        assert!(dir.backups().is_empty());
        assert_eq!(*lock(&broken), None);
    }

    // AC34-01・04：解き直しの印は、自力・解説の記録と別に付け外しできる。入れ物が空になったら項目を消す
    #[test]
    fn keeps_retry_and_solved_apart() {
        let dir = TempDir::new("retry");
        let broken = note();
        let marks = set_retry_with(&dir.0, "abc100_a", Some("2026-11-12"), &broken).unwrap();
        assert_eq!(
            marks,
            Marks::from([("abc100_a".to_string(), retry("2026-11-12"))])
        );
        assert_eq!(
            dir.raw(),
            serde_json::json!({ "version": 1, "problems": { "abc100_a": { "retry": "2026-11-12" } } })
        );
        // 「解説」を付けても、印は残る（連動させない）
        set_mark_with(
            &dir.0,
            "abc100_a",
            Some(Solved::Editorial),
            Some(DAY),
            &broken,
        )
        .unwrap();
        assert_eq!(
            marks_with(&dir.0, &broken).unwrap()["abc100_a"],
            Mark {
                solved: Some(Solved::Editorial),
                solved_on: Some(DAY.to_string()),
                retry: Some("2026-11-12".to_string()),
            }
        );
        // 印を外しても、記録は残る
        let marks = set_retry_with(&dir.0, "abc100_a", None, &broken).unwrap();
        assert_eq!(marks["abc100_a"], dated(Solved::Editorial, DAY));
        assert_eq!(
            dir.raw(),
            serde_json::json!({ "version": 1, "problems": { "abc100_a": { "solved": "editorial", "solvedOn": DAY } } })
        );
        // 印だけの項目で記録を外しても、印は残る。印も外すと項目が消える
        set_retry_with(&dir.0, "abc100_b", Some("2026-11-13"), &broken).unwrap();
        let marks = set_mark_with(&dir.0, "abc100_b", None, None, &broken).unwrap();
        assert_eq!(marks["abc100_b"], retry("2026-11-13"));
        let marks = set_retry_with(&dir.0, "abc100_b", None, &broken).unwrap();
        assert!(!marks.contains_key("abc100_b"));
        assert_eq!(
            dir.raw(),
            serde_json::json!({ "version": 1, "problems": { "abc100_a": { "solved": "editorial", "solvedOn": DAY } } })
        );
        assert_eq!(*lock(&broken), None);
    }

    // 印だけの項目も読む。retry が日付の形でなければ、その値だけを捨てる（solved が知らない値でも、印は残す）
    #[test]
    fn reads_items_with_only_a_retry_mark() {
        let dir = TempDir::new("retry-items");
        let broken = note();
        fs::write(
            dir.file(),
            r#"{"version": 1, "problems": {
                "abc100_a": { "retry": "2026-11-12" },
                "abc100_b": { "solved": "maybe", "retry": "2026-11-13" },
                "abc100_c": { "retry": "2026/11/12" },
                "abc100_d": { "solved": "self", "retry": "x" },
                "abc100_e": { "retry": 20261112 }
            }}"#,
        )
        .unwrap();
        let expected = Marks::from([
            ("abc100_a".to_string(), retry("2026-11-12")),
            ("abc100_b".to_string(), retry("2026-11-13")),
            ("abc100_d".to_string(), solved(Solved::Own)),
        ]);
        assert_eq!(marks_with(&dir.0, &broken).unwrap(), expected);
        assert!(dir.backups().is_empty());
    }

    // 17 章の足す条件 b：付けた日は "YYYY-MM-DD" のぴったりの形と範囲だけを通す。違えば断り、ファイルを作らない
    #[test]
    fn accepts_only_exact_dates() {
        for good in ["2026-11-12", "2026-01-01", "2026-12-31", "1999-02-31"] {
            assert!(valid_date(good), "{good}");
        }
        for bad in [
            "",
            "2026-1-12",
            "2026-11-1",
            "2026/11/12",
            "2026\\11\\12",
            "2026-11-12 ",
            " 2026-11-12",
            "2026 11 12",
            "2026-11-12T00",
            "20261112",
            "2026-00-12",
            "2026-13-12",
            "2026-11-00",
            "2026-11-32",
            "２０２６-11-12",
            "2026-１1-12",
            "..-11-12",
            "2026-11-..",
            "+026-11-12",
            "2026--1-12",
        ] {
            assert!(!valid_date(bad), "{bad:?}");
        }
        let dir = TempDir::new("dates");
        let broken = note();
        for bad in ["2026/11/12", "２０２６-11-12", "../x", ""] {
            assert!(
                set_retry_with(&dir.0, "abc100_a", Some(bad), &broken).is_err(),
                "{bad:?}"
            );
        }
        assert!(set_retry_with(&dir.0, "../x", Some("2026-11-12"), &broken).is_err());
        assert!(!dir.file().exists());
    }

    // 形の違う問題 ID は断り、ファイルを作らない
    #[test]
    fn rejects_bad_problem_ids() {
        let dir = TempDir::new("ids");
        let broken = note();
        for bad in ["", "../x", "ABC100_A", "abc100 a", &"a".repeat(65)] {
            assert!(
                set_mark_with(&dir.0, bad, Some(Solved::Own), Some(DAY), &broken).is_err(),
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
        assert!(set_mark_with(&dir.0, "abc100_a", Some(Solved::Own), Some(DAY), &broken).is_err());
        assert!(marks_with(&dir.0, &broken).is_err());
        assert!(dir.file().is_dir());
        assert!(dir.file().join("keep.txt").exists());
        assert!(dir.backups().is_empty());
        assert_eq!(*lock(&broken), None);
    }

    // AC37-02・03・F23 の 5：付けたとき・切り替えたときに付けた日を付け直し、同じ値を付け直したときは変えず、外したら消す
    #[test]
    fn records_the_day_when_marking_and_switching() {
        let dir = TempDir::new("solved-on");
        let broken = note();
        let marks = set_mark_with(
            &dir.0,
            "abc100_a",
            Some(Solved::Editorial),
            Some(DAY),
            &broken,
        )
        .unwrap();
        assert_eq!(marks["abc100_a"], dated(Solved::Editorial, DAY));
        // 同じ値を付け直しても、日付は変えない（ファイルも書かない）
        let marks = set_mark_with(
            &dir.0,
            "abc100_a",
            Some(Solved::Editorial),
            Some(NEXT_DAY),
            &broken,
        )
        .unwrap();
        assert_eq!(marks["abc100_a"], dated(Solved::Editorial, DAY));
        // 「自力」に切り替えると、その日に付け直す。「解説」に戻しても同じ
        let marks = set_mark_with(
            &dir.0,
            "abc100_a",
            Some(Solved::Own),
            Some(NEXT_DAY),
            &broken,
        )
        .unwrap();
        assert_eq!(marks["abc100_a"], dated(Solved::Own, NEXT_DAY));
        let marks = set_mark_with(
            &dir.0,
            "abc100_a",
            Some(Solved::Editorial),
            Some("2026-11-14"),
            &broken,
        )
        .unwrap();
        assert_eq!(marks["abc100_a"], dated(Solved::Editorial, "2026-11-14"));
        // 印があるまま外すと、付けた日も消え、印だけが残る
        set_retry_with(&dir.0, "abc100_a", Some(DAY), &broken).unwrap();
        let marks = set_mark_with(&dir.0, "abc100_a", None, None, &broken).unwrap();
        assert_eq!(marks["abc100_a"], retry(DAY));
        assert_eq!(
            dir.raw(),
            serde_json::json!({ "version": 1, "problems": { "abc100_a": { "retry": DAY } } })
        );
        // 画面に渡す形も solvedOn
        let marks =
            set_mark_with(&dir.0, "abc100_b", Some(Solved::Own), Some(DAY), &broken).unwrap();
        assert_eq!(
            serde_json::to_value(&marks["abc100_b"]).unwrap(),
            serde_json::json!({ "solved": "self", "solvedOn": DAY })
        );
        assert_eq!(*lock(&broken), None);
    }

    // F23 の 2：前の版のファイル（solvedOn なし）は日付なしで読む。solvedOn の形が違うとき・solved がないときは、その値だけ捨てる
    #[test]
    fn reads_files_with_and_without_solved_on() {
        let dir = TempDir::new("solved-on-items");
        let broken = note();
        fs::write(
            dir.file(),
            r#"{"version": 1, "problems": {
                "abc100_a": { "solved": "editorial" },
                "abc100_b": { "solved": "editorial", "solvedOn": "2026-11-12" },
                "abc100_c": { "solved": "self", "solvedOn": "2026/11/12" },
                "abc100_d": { "solved": "maybe", "solvedOn": "2026-11-12", "retry": "2026-11-13" },
                "abc100_e": { "solvedOn": "2026-11-12" },
                "abc100_f": { "solved": "self", "solvedOn": 20261112 }
            }}"#,
        )
        .unwrap();
        let expected = Marks::from([
            ("abc100_a".to_string(), solved(Solved::Editorial)),
            ("abc100_b".to_string(), dated(Solved::Editorial, DAY)),
            ("abc100_c".to_string(), solved(Solved::Own)),
            ("abc100_d".to_string(), retry(NEXT_DAY)),
            ("abc100_f".to_string(), solved(Solved::Own)),
        ]);
        assert_eq!(marks_with(&dir.0, &broken).unwrap(), expected);
        assert!(dir.backups().is_empty());
        assert_eq!(*lock(&broken), None);
    }

    // F23 の 1：付けるときは日付が要り、"YYYY-MM-DD" のぴったりの形だけを通す。違えば断り、ファイルを作らない。外すときは日付を見ない
    #[test]
    fn needs_an_exact_day_to_mark() {
        let dir = TempDir::new("solved-on-dates");
        let broken = note();
        for bad in [
            None,
            Some(""),
            Some("2026/11/12"),
            Some("２０２６-11-12"),
            Some("../x"),
        ] {
            assert!(
                set_mark_with(&dir.0, "abc100_a", Some(Solved::Editorial), bad, &broken).is_err(),
                "{bad:?}"
            );
        }
        assert!(!dir.file().exists());
        assert_eq!(
            set_mark_with(&dir.0, "abc100_a", None, Some("x"), &broken).unwrap(),
            Marks::new()
        );
        assert!(!dir.file().exists());
    }
}
