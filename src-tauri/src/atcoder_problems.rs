// AtCoder Problems（kenkoooo.com。AtCoder とは別の人が運営している非公式のサービス）のデータ
// （Phase 24。D-241・D-242・計画書 7 章の決めたこと F8）
//
// - 読むのは curl。Cookie・セッションは渡さない。リダイレクトはたどらない。圧縮して受け取る（--compressed）。
//   URL は標準入力の設定で渡す（AtCoder の ID の入った URL を、ほかのプロセスから見えるコマンドラインに出さない）
// - kenkoooo.com への読み取りどうしは 2 秒あける（AtCoder への待ち合わせ〔problem::wait_for_interval〕とは別）
// - データのファイルは、アプリのフォルダの atcoder-problems/ に保存し、保存から 24 時間は読み直さない（「更新」は別）
// - 形を確かめてから保存する。読めないときは、古い保存を使って理由を返す
// - AtCoder の ID は、エラーの文・ファイルの名前に入れない（F8 の 3・14・15）

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

// データのファイルの置き場所（kenkoooo.com の resources）
const RESOURCES: &str = "https://kenkoooo.com/atcoder/resources/";
// 読んでよい URL の頭（データのファイルと提出の API）
const ALLOWED_PREFIX: &str = "https://kenkoooo.com/atcoder/";
// 1 回の読み取りの大きさの上限（受け取り・展開したあと。D-241）
pub const MAX_BYTES: usize = 50_000_000;
// curl に渡す上限（MAX_BYTES と同じ値。テストで確かめる）
const MAX_BYTES_ARG: &str = "50000000";
// 1 回の読み取りの時間の上限（秒。D-241）
const TIMEOUT_SECS: &str = "30";
// kenkoooo.com への読み取りどうしの間隔（D-241）。API の文書（doc/api.md）の決まりは「アクセスの間は 1 秒より長くあける」
// （利用者がブラウザで読んで確かめた。計画書 7 章の「作業 0 の結果」）
pub const INTERVAL: Duration = Duration::from_secs(2);
// データのファイルを読み直すまでの時間（D-241）
pub const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
// アプリのフォルダの中の置き場所
pub const DIR: &str = "atcoder-problems";
// 1 回に問い合わせる問題の数の上限（画面から渡す ID の数）
const MAX_PROBLEMS: usize = 200;

// ---- 間隔（2 秒） ----

// 前回の読み取りが終わった時刻と、次に待つ時間
#[derive(Debug, Default)]
pub struct Pacer {
    last: Option<Instant>,
}

impl Pacer {
    pub const fn new() -> Self {
        Pacer { last: None }
    }

    // now に読み始めるなら、あとどれだけ待つか
    pub fn wait_time(&self, now: Instant) -> Duration {
        match self.last {
            Some(at) => INTERVAL.saturating_sub(now.saturating_duration_since(at)),
            None => Duration::ZERO,
        }
    }

    // 読み取りが終わった時刻を覚える
    pub fn mark(&mut self, at: Instant) {
        self.last = Some(at);
    }
}

// アプリ全体で 1 つ
static PACER: Mutex<Pacer> = Mutex::new(Pacer::new());

// 間隔をあけて読む。時計・待ち方・読み方は引数で渡す（テストでは偽のものを渡し、本当には待たない。F8 の 12）。
// 読んでいる間は pacer を持ったままにするので、同時に頼まれても 1 つずつ読む
pub struct Paced<'a> {
    pub pacer: &'a Mutex<Pacer>,
    pub now: &'a dyn Fn() -> Instant,
    pub sleep: &'a dyn Fn(Duration),
    pub get: &'a dyn Fn(&str) -> Result<String, String>,
}

impl Paced<'_> {
    pub fn fetch(&self, url: &str) -> Result<String, String> {
        let mut pacer = self.pacer.lock().unwrap_or_else(PoisonError::into_inner);
        let wait = pacer.wait_time((self.now)());
        if !wait.is_zero() {
            (self.sleep)(wait);
        }
        let result = (self.get)(url);
        pacer.mark((self.now)());
        result
    }
}

// アプリで使う読み方：2 秒の間隔をあけて、curl で読む
pub fn fetch(url: &str) -> Result<String, String> {
    Paced {
        pacer: &PACER,
        now: &Instant::now,
        sleep: &std::thread::sleep,
        get: &fetch_with_curl,
    }
    .fetch(url)
}

// ---- curl ----

// 起動する curl。macOS などは /usr/bin/curl。
// Windows は windows_curl_command（%SystemRoot%\System32\curl.exe・最初の引数が --disable・CREATE_NO_WINDOW）をそのまま使う
#[cfg(not(windows))]
fn curl_command() -> Result<std::process::Command, String> {
    Ok(std::process::Command::new("/usr/bin/curl"))
}

#[cfg(windows)]
fn curl_command() -> Result<std::process::Command, String> {
    crate::session::windows_curl_command()
}

// curl に渡す引数。Cookie・セッションは渡さない。リダイレクトはたどらない（--location を付けない）。
// URL は標準入力の設定（--config -）で渡す
fn curl_args() -> [&'static str; 12] {
    [
        "--silent",
        "--show-error",
        "--fail",
        "--proto",
        "=https",
        "--max-time",
        TIMEOUT_SECS,
        "--max-filesize",
        MAX_BYTES_ARG,
        "--compressed",
        "--config",
        "-",
    ]
}

// 標準入力で渡す設定（URL の 1 行だけ）
fn curl_config(url: &str) -> String {
    format!("url = {}\n", crate::session::quote_config(url))
}

// curl が失敗したときの文。curl の文（英語）は、詳しい情報としてかっこの中に残す。URL は入れない
pub(crate) fn curl_failure(code: Option<i32>, stderr: &str) -> String {
    let reason = match code {
        Some(6) => Some(
            "AtCoder Problems のサーバーの名前を引けません。ネットワークにつながっているか確かめてください",
        ),
        Some(7) => Some(
            "AtCoder Problems のサーバーにつながりません。ネットワークにつながっているか確かめてください",
        ),
        Some(22) => Some("AtCoder Problems がエラーを返しました"),
        Some(28) => Some(
            "時間内に応答がありませんでした。ネットワークの状態を確かめて、もう一度試してください",
        ),
        Some(35) => Some(
            "安全な接続（TLS）を始められませんでした。ネットワークの状態を確かめて、もう一度試してください",
        ),
        Some(63) => Some("応答が大きすぎるので、読むのをやめました"),
        _ => None,
    };
    let detail = stderr.trim();
    match reason {
        Some(reason) => format!("AtCoder Problems を読めません：{reason}（{detail}）"),
        None => format!("AtCoder Problems を読めません：{detail}"),
    }
}

// limit バイトまで読む。超えたら読むのをやめ、読んだものは捨てる
fn read_limited(reader: impl Read, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("AtCoder Problems を読めません：{error}"))?;
    if bytes.len() > limit {
        return Err("AtCoder Problems を読めません：応答が大きすぎるので使いません".to_string());
    }
    Ok(bytes)
}

// curl で 1 回読む（アプリで使うもの。テストでは偽の関数を渡すので、通信しない）
fn fetch_with_curl(url: &str) -> Result<String, String> {
    if !url.starts_with(ALLOWED_PREFIX) || url.contains(['\r', '\n']) {
        return Err("AtCoder Problems の URL の形が違います".to_string());
    }
    let mut child = curl_command()?
        .args(curl_args())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("curl を起動できません：{error}"))?;
    let written = child
        .stdin
        .take()
        .ok_or_else(|| "curl に渡せません".to_string())
        .and_then(|mut stdin| {
            stdin
                .write_all(curl_config(url).as_bytes())
                .map_err(|error| format!("curl に渡せません：{error}"))
        });
    let read = written.and_then(|()| {
        child
            .stdout
            .take()
            .ok_or_else(|| "curl の出力を読めません".to_string())
            .and_then(|stdout| read_limited(stdout, MAX_BYTES))
    });
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    let output = child
        .wait_with_output()
        .map_err(|error| format!("curl が終わりません：{error}"))?;
    if !output.status.success() {
        return Err(curl_failure(
            output.status.code(),
            &String::from_utf8_lossy(&output.stderr),
        ));
    }
    String::from_utf8(bytes)
        .map_err(|_| "AtCoder Problems のデータを読めません（UTF-8 ではない）".to_string())
}

// ---- データのファイル ----

// problem-models.json の 1 問分（使う項目だけ。ほかの項目は読み飛ばす）
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Model {
    #[serde(default)]
    pub difficulty: Option<f64>,
    #[serde(default)]
    pub is_experimental: Option<bool>,
}

pub type Models = HashMap<String, Model>;

// contests.json の 1 件（使う項目だけ）
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Contest {
    pub id: String,
    pub start_epoch_second: i64,
}

// contest-problem.json の 1 件
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ContestProblem {
    pub contest_id: String,
    pub problem_id: String,
    pub problem_index: String,
}

// 保存して使うデータのファイル
pub trait DataFile: DeserializeOwned {
    const NAME: &'static str;
    // 形を通ったものの中身の確かめ（空のデータで、前の保存を置き換えない）
    fn is_usable(&self) -> bool;
}

impl DataFile for Models {
    const NAME: &'static str = "problem-models.json";
    fn is_usable(&self) -> bool {
        !self.is_empty()
    }
}

impl DataFile for Vec<Contest> {
    const NAME: &'static str = "contests.json";
    fn is_usable(&self) -> bool {
        !self.is_empty()
    }
}

impl DataFile for Vec<ContestProblem> {
    const NAME: &'static str = "contest-problem.json";
    fn is_usable(&self) -> bool {
        !self.is_empty()
    }
}

// 読んだ結果。data がなければ、保存もない（または読めない）。error は今回読めなかった理由
#[derive(Debug)]
pub struct Loaded<T> {
    pub data: Option<T>,
    pub error: Option<String>,
}

fn parse<T: DataFile>(text: &str) -> Option<T> {
    serde_json::from_str::<T>(text)
        .ok()
        .filter(DataFile::is_usable)
}

fn data_path<T: DataFile>(dir: &Path) -> PathBuf {
    dir.join(DIR).join(T::NAME)
}

// 保存から MAX_AGE たっていなければ true（時刻が読めない・未来の時刻なら false にして読み直す）
fn is_fresh(path: &Path, now: SystemTime) -> bool {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| now.duration_since(modified).ok())
        .is_some_and(|age| age < MAX_AGE)
}

// 保存してあるものを読む。大きすぎる・形が違うものは使わない
fn read_saved<T: DataFile>(path: &Path) -> Option<T> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_BYTES as u64 {
        return None;
    }
    parse(&std::fs::read_to_string(path).ok()?)
}

// データのファイルを 1 つ用意する。保存から 24 時間たっていなければ（refresh でなければ）保存を使う。
// そうでなければ読み、形を確かめてから保存する。読めなければ、古い保存を使って理由を返す
pub fn load_data<T: DataFile>(
    dir: &Path,
    refresh: bool,
    now: SystemTime,
    fetch: &dyn Fn(&str) -> Result<String, String>,
) -> Loaded<T> {
    let path = data_path::<T>(dir);
    if !refresh
        && is_fresh(&path, now)
        && let Some(data) = read_saved::<T>(&path)
    {
        return Loaded {
            data: Some(data),
            error: None,
        };
    }
    let error = match fetch(&format!("{RESOURCES}{}", T::NAME)) {
        Ok(text) => match parse::<T>(&text) {
            Some(data) => {
                let error = crate::storage::write_atomic(&path, text.as_bytes())
                    .err()
                    .map(|error| format!("AtCoder Problems のデータを保存できません：{error}"));
                return Loaded {
                    data: Some(data),
                    error,
                };
            }
            None => format!(
                "AtCoder Problems のデータの形が違うので使いません（{}）",
                T::NAME
            ),
        },
        Err(error) => error,
    };
    Loaded {
        data: read_saved::<T>(&path),
        error: Some(error),
    }
}

// ---- 難易度（diff） ----

// 画面に出す難易度。value は 400 未満を直した整数。experimental は試験的な推定（画面で「?」を付ける）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Difficulty {
    pub value: i64,
    pub experimental: bool,
}

// 400 未満の難易度を、AtCoder Problems の画面と同じく直す（F8 の 4。記憶の式。AC24-01 で利用者がサイトと比べる）
pub fn clip_difficulty(raw: f64) -> i64 {
    let value = if raw >= 400.0 {
        raw
    } else {
        400.0 / ((400.0 - raw) / 400.0).exp()
    };
    value.round() as i64
}

pub fn difficulty_of(models: &Models, problem: &str) -> Option<Difficulty> {
    let model = models.get(problem)?;
    let raw = model.difficulty.filter(|raw| raw.is_finite())?;
    Some(Difficulty {
        value: clip_difficulty(raw),
        experimental: model.is_experimental.unwrap_or(false),
    })
}

// 問題 ID・コンテスト ID の形（AtCoder Problems のデータにある ID は、どれも英数字・_・- だけ。作業 0）
pub fn valid_problem_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DifficultiesView {
    // 難易度のある問題だけ
    pub values: BTreeMap<String, Difficulty>,
    // 読めなかった理由（保存してあるものを使ったときも出す）
    pub error: Option<String>,
}

// 問題の難易度を返す（問題文の欄の見出し・サイドバーの「コンテスト」。AC24-01〜04）。ID は送らない
pub fn problem_difficulties(
    dir: &Path,
    problems: &[String],
    now: SystemTime,
    fetch: &dyn Fn(&str) -> Result<String, String>,
) -> DifficultiesView {
    let wanted: Vec<&String> = problems
        .iter()
        .filter(|id| valid_problem_id(id))
        .take(MAX_PROBLEMS)
        .collect();
    if wanted.is_empty() {
        return DifficultiesView {
            values: BTreeMap::new(),
            error: None,
        };
    }
    let loaded = load_data::<Models>(dir, false, now, fetch);
    let values = loaded
        .data
        .map(|models| {
            wanted
                .iter()
                .filter_map(|id| difficulty_of(&models, id).map(|d| ((*id).clone(), d)))
                .collect()
        })
        .unwrap_or_default();
    DifficultiesView {
        values,
        error: loaded.error,
    }
}

// ---- AtCoder の ID と提出（Phase 24 作業 2。D-241・F8 の 3・14） ----

// 提出の API（D-241）。user と from_second を付けると、その時刻よりあとの提出を最大 500 件返す
// （API の文書〔doc/api.md〕のとおり。利用者がブラウザで読んで確かめた。計画書 7 章の「作業 0 の結果」）
const SUBMISSIONS: &str = "https://kenkoooo.com/atcoder/atcoder-api/v3/user/submissions";
// 1 回に返る提出の数の上限と、1 回の読み直しで読む回数の上限（D-241）
pub const PAGE_SIZE: usize = 500;
pub const MAX_PAGES: usize = 20;
// 提出の保存（ファイル名に ID を入れない。F8 の 3 の (c)）
pub const SUBMISSIONS_FILE: &str = "submissions.json";
// タブを開いたときは、前回から 1 分以上たっていれば読む（「更新」は毎回）
pub const RELOAD_AFTER: Duration = Duration::from_secs(60);

// AtCoder の ID の形：英数字と _ だけ、1〜16 文字（F8 の 14）。これを通ったものだけを URL と curl の設定に入れる
pub fn valid_user(user: &str) -> bool {
    (1..=16).contains(&user.len())
        && user
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

// 提出の API の URL。ID の形が違えば作らない
pub fn submissions_url(user: &str, from_second: i64) -> Option<String> {
    valid_user(user).then(|| format!("{SUBMISSIONS}?user={user}&from_second={from_second}"))
}

// 文から ID を消す（エラーの文に ID を入れない。F8 の 15）
fn hide_user(text: &str, user: &str) -> String {
    if user.is_empty() {
        text.to_string()
    } else {
        text.replace(user, "（ID）")
    }
}

// 提出の API の 1 件（使う項目だけ）
#[derive(Debug, Deserialize)]
struct Submission {
    epoch_second: i64,
    problem_id: String,
    result: String,
}

// 問題ごとの AC 状況。AC は緑、AC していない提出があれば黄（D-242）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ac,
    Tried,
}

// submissions.json の中身。保存するのは ID・続きの時刻・読んだ時刻・問題ごとの AC 状況だけ（提出そのものは保存しない）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSubmissions {
    pub user: String,
    // 次に読み始める時刻（秒）
    pub from_second: i64,
    // 最後に読み終えた時刻（秒。読めなかったときは変えない）
    pub read_at: u64,
    pub problems: BTreeMap<String, Status>,
}

#[derive(Debug)]
pub struct SubmissionsResult {
    pub saved: SavedSubmissions,
    pub error: Option<String>,
    // 20 回で読み切れなかった（続きは次の「更新」で読む）
    pub truncated: bool,
}

fn unix_seconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read_saved_submissions(path: &Path) -> Option<SavedSubmissions> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_BYTES as u64 {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

// 提出を前回の続きから読み、AC 状況を更新して保存する（AC24-05・08・12）。
// ID が前回と違えば、保存を捨てて初めから読む。refresh でなければ、前回から 1 分たつまでは読まない
pub fn update_submissions(
    dir: &Path,
    user: &str,
    refresh: bool,
    now: SystemTime,
    fetch: &dyn Fn(&str) -> Result<String, String>,
) -> SubmissionsResult {
    let path = dir.join(DIR).join(SUBMISSIONS_FILE);
    let mut saved = read_saved_submissions(&path)
        .filter(|saved| saved.user == user)
        .unwrap_or_else(|| SavedSubmissions {
            user: user.to_string(),
            ..SavedSubmissions::default()
        });
    let now_seconds = unix_seconds(now);
    if !refresh
        && saved.read_at != 0
        && now_seconds >= saved.read_at
        && now_seconds - saved.read_at < RELOAD_AFTER.as_secs()
    {
        return SubmissionsResult {
            saved,
            error: None,
            truncated: false,
        };
    }
    let mut error = None;
    let mut truncated = false;
    let mut changed = false;
    for page in 0..MAX_PAGES {
        let Some(url) = submissions_url(user, saved.from_second) else {
            error = Some("AtCoder の ID の形が違うので、AC 状況を読みません".to_string());
            break;
        };
        let text = match fetch(&url) {
            Ok(text) => text,
            Err(failure) => {
                error = Some(hide_user(&failure, user));
                break;
            }
        };
        let Ok(list) = serde_json::from_str::<Vec<Submission>>(&text) else {
            error = Some("AtCoder Problems の提出の形が違うので使いません".to_string());
            break;
        };
        let mut last = saved.from_second;
        for submission in &list {
            if !valid_problem_id(&submission.problem_id) {
                continue;
            }
            let status = saved
                .problems
                .entry(submission.problem_id.clone())
                .or_insert(Status::Tried);
            if submission.result == "AC" {
                *status = Status::Ac;
            }
            last = last.max(submission.epoch_second);
            changed = true;
        }
        // 次は最後の提出の時刻から読む（同じ時刻の提出を読み落とさないように。読み直した分は同じ結果になる）。
        // 500 件がすべて同じ時刻なら、1 秒進める（同じところを読み続けないように）
        let next = if last > saved.from_second {
            last
        } else if list.len() >= PAGE_SIZE {
            saved.from_second + 1
        } else {
            saved.from_second
        };
        if next != saved.from_second {
            saved.from_second = next;
            changed = true;
        }
        if list.len() < PAGE_SIZE {
            break;
        }
        if page + 1 == MAX_PAGES {
            truncated = true;
        }
    }
    if error.is_none() {
        saved.read_at = now_seconds;
    }
    if changed || error.is_none() {
        let written = serde_json::to_vec(&saved)
            .map_err(|_| "AC 状況を保存できません".to_string())
            .and_then(|bytes| crate::storage::write_atomic(&path, &bytes));
        if let Err(failure) = written {
            error.get_or_insert(hide_user(&failure, user));
        }
    }
    SubmissionsResult {
        saved,
        error,
        truncated,
    }
}

// AC 状況に使う ID の出どころ（画面には ID を出さず、これだけを出す。F8 の 3 の (d)）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UserSource {
    Settings,
    Login,
    None,
}

#[derive(Debug, PartialEq)]
pub struct UserChoice {
    pub user: Option<String>,
    pub source: UserSource,
    pub error: Option<String>,
}

// AC 状況に使う ID を決める（D-241）。設定の ID があればそれ（ログインの ID は見ない）。
// 空なら、ログインしているアカウントの ID（login を呼ぶ）。どちらもなければ AC 状況は出さない
pub fn choose_user(
    settings_user: &str,
    login: impl FnOnce() -> Result<Option<String>, String>,
) -> UserChoice {
    if !settings_user.is_empty() {
        return if valid_user(settings_user) {
            UserChoice {
                user: Some(settings_user.to_string()),
                source: UserSource::Settings,
                error: None,
            }
        } else {
            UserChoice {
                user: None,
                source: UserSource::None,
                error: Some("設定の AtCoder の ID の形が違うので、AC 状況は出しません（英数字と _ で、16 文字まで）".to_string()),
            }
        };
    }
    match login() {
        Ok(Some(user)) if valid_user(&user) => UserChoice {
            user: Some(user),
            source: UserSource::Login,
            error: None,
        },
        Ok(_) => UserChoice {
            user: None,
            source: UserSource::None,
            error: None,
        },
        Err(failure) => UserChoice {
            user: None,
            source: UserSource::None,
            error: Some(format!(
                "ログインしているアカウントの ID を読めません：{failure}"
            )),
        },
    }
}

// ---- 過去問の表（Phase 24 作業 2。D-242・F8 の 6・7） ----

// 表の種類（ABC・ARC・AGC と、Phase 36 の JOI。小さな作業 2 の件 6 で AWC〔元の版の D-255〕を足した。F28）
pub const CATEGORIES: [&str; 5] = ["abc", "arc", "agc", "awc", "joi"];

// コンテスト ID の種類。種類の一覧にある 3 文字と数字 3 桁以上のもの（F8 の 6。小さな作業 2 の件 6 で、元の版の D-255 と同じく
// 「数字 3 桁」から「3 桁以上」に広げた。AWC は awc と数字 4 桁）と、JOI の小分けに当たるもの（joi で始まるもの。Phase 36）。
// 一覧にない 3 文字（ahc など）は、数字の桁によらず種類なし
pub fn category_of(contest: &str) -> Option<&'static str> {
    if joi_kind(contest).is_some() {
        return Some("joi");
    }
    if contest.len() < 6 || !contest.is_ascii() {
        return None;
    }
    let (prefix, digits) = contest.split_at(3);
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    CATEGORIES
        .iter()
        .find(|category| **category == prefix)
        .copied()
}

// 列の並べ方：A・B・…・H、Ex は H のすぐあと、F2 は F のすぐあと
fn label_key(label: &str) -> (String, u8, String) {
    if label == "Ex" {
        return ("H".to_string(), 1, String::new());
    }
    let mut chars = label.chars();
    let first = chars.next().map(String::from).unwrap_or_default();
    (first, 0, chars.collect())
}

// ---- JOI の過去問の表（Phase 36。元の版の D-260。docs/windows-features-plan.md 19 章） ----

// JOI の小分け（F22 の 2）。画面と state.json の pastJoi には、この名前（yo1 など）で渡す
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JoiKind {
    // 一次予選（joiNNNNyo1a〜c）
    Yo1,
    // 予選・二次予選（joiNNNNyo・joiNNNNyo2）
    Yo,
    // 本選（joiNNNNho・sf・final）
    Ho,
    // 春合宿（joiscNNNN・joiscNNNN-dayN・joispNNNN）
    Sc,
    // JOI Open（joiopenNNNN と、後ろに 1 文字付く形）
    Open,
    // JOIG（joig で始まるもの）
    Joig,
    // どれにも当たらない joi… のコンテスト
    Other,
}

impl JoiKind {
    // 画面から渡された名前を読む（知らない名前は None）
    pub fn parse(name: &str) -> Option<JoiKind> {
        Some(match name {
            "yo1" => JoiKind::Yo1,
            "yo" => JoiKind::Yo,
            "ho" => JoiKind::Ho,
            "sc" => JoiKind::Sc,
            "open" => JoiKind::Open,
            "joig" => JoiKind::Joig,
            "other" => JoiKind::Other,
            _ => return None,
        })
    }
}

// 頭の数字 4 桁と、その後ろ（数字 4 桁で始まらなければ None）
fn split_year(text: &str) -> Option<(&str, &str)> {
    let year = text.get(..4)?;
    year.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| (year, &text[4..]))
}

// コンテスト ID の JOI の小分け（F22 の 2）。joi で始まらないもの・ID の形でないもの（大文字を含むものも）は None
pub fn joi_kind(contest: &str) -> Option<JoiKind> {
    if !valid_problem_id(contest) || contest.bytes().any(|byte| byte.is_ascii_uppercase()) {
        return None;
    }
    let rest = contest.strip_prefix("joi")?;
    if rest.starts_with('g') {
        return Some(JoiKind::Joig);
    }
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let kind = if let Some(sc) = rest.strip_prefix("sc") {
        split_year(sc)
            .filter(|(_, tail)| tail.is_empty() || tail.strip_prefix("-day").is_some_and(digits))
            .map(|_| JoiKind::Sc)
    } else if let Some(sp) = rest.strip_prefix("sp") {
        split_year(sp)
            .filter(|(_, tail)| tail.is_empty())
            .map(|_| JoiKind::Sc)
    } else if let Some(open) = rest.strip_prefix("open") {
        split_year(open)
            .filter(|(_, tail)| {
                tail.len() <= 1
                    && tail
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            })
            .map(|_| JoiKind::Open)
    } else {
        split_year(rest).and_then(|(_, tail)| match tail {
            "yo1a" | "yo1b" | "yo1c" => Some(JoiKind::Yo1),
            "yo" | "yo2" => Some(JoiKind::Yo),
            "ho" | "sf" | "final" => Some(JoiKind::Ho),
            _ => None,
        })
    };
    Some(kind.unwrap_or(JoiKind::Other))
}

// JOI の記号の長さの上限（ABC などの表は 8 文字。F22 の 3）
const JOI_INDEX_MAX: usize = 32;

// 記号の上限の長さ（JOI のコンテストだけ長い）
fn index_max(contest: &str) -> usize {
    if joi_kind(contest).is_some() {
        JOI_INDEX_MAX
    } else {
        8
    }
}

// 回の中の記号の並べ方：数字の部分は数として比べる（K2 は K10 より前、2 は 10 より前。F22 の 2）
fn natural_key(label: &str) -> Vec<(u8, u64, String)> {
    let mut key = Vec::new();
    let mut chars = label.chars().peekable();
    while let Some(&first) = chars.peek() {
        let is_digit = first.is_ascii_digit();
        let mut part = String::new();
        while let Some(&c) = chars.peek() {
            if c.is_ascii_digit() != is_digit {
                break;
            }
            part.push(c);
            chars.next();
        }
        if is_digit {
            key.push((0, part.parse::<u64>().unwrap_or(u64::MAX), part));
        } else {
            key.push((1, 0, part));
        }
    }
    key
}

// JOI の表を作る（AC36-02〜04）。選んだ小分けのコンテストを新しい順に、列は「1・2・3 …」（その回の何問目か）、ますに記号
pub fn build_joi_table(
    kind: JoiKind,
    contests: &[Contest],
    pairs: &[ContestProblem],
    models: Option<&Models>,
    statuses: Option<&BTreeMap<String, Status>>,
) -> PastTable {
    let mut chosen: Vec<&Contest> = contests
        .iter()
        .filter(|contest| joi_kind(&contest.id) == Some(kind))
        .collect();
    chosen.sort_by(|a, b| {
        b.start_epoch_second
            .cmp(&a.start_epoch_second)
            .then_with(|| b.id.cmp(&a.id))
    });
    let mut by_contest: HashMap<&str, BTreeMap<&str, &str>> = HashMap::new();
    for pair in pairs {
        if joi_kind(&pair.contest_id) == Some(kind)
            && valid_problem_id(&pair.problem_id)
            && !pair.problem_index.is_empty()
            && pair.problem_index.len() <= JOI_INDEX_MAX
        {
            by_contest
                .entry(pair.contest_id.as_str())
                .or_default()
                .insert(pair.problem_index.as_str(), pair.problem_id.as_str());
        }
    }
    let rows: Vec<(&Contest, Vec<(&str, &str)>)> = chosen
        .into_iter()
        .filter_map(|contest| {
            let labels = by_contest.get(contest.id.as_str())?;
            let mut list: Vec<(&str, &str)> = labels
                .iter()
                .map(|(label, problem)| (*label, *problem))
                .collect();
            list.sort_by_key(|(label, _)| natural_key(label));
            Some((contest, list))
        })
        .collect();
    let width = rows.iter().map(|(_, list)| list.len()).max().unwrap_or(0);
    let mut table = PastTable {
        columns: (1..=width).map(|n| n.to_string()).collect(),
        ..PastTable::default()
    };
    for (contest, list) in rows {
        let mut cells: Vec<Option<PastCell>> = list
            .into_iter()
            .map(|(label, problem)| {
                Some(PastCell {
                    problem: problem.to_string(),
                    difficulty: models.and_then(|models| difficulty_of(models, problem)),
                    status: statuses.and_then(|statuses| statuses.get(problem).copied()),
                    index: label.to_string(),
                })
            })
            .collect();
        cells.resize(width, None);
        table.problem_count += cells.iter().flatten().count();
        table.ac_count += cells
            .iter()
            .flatten()
            .filter(|cell| cell.status == Some(Status::Ac))
            .count();
        table.rows.push(PastRow {
            contest: contest.id.clone(),
            cells,
        });
    }
    table
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PastCell {
    pub problem: String,
    pub difficulty: Option<Difficulty>,
    // AC 状況（ID がない・提出がない問題は None）
    pub status: Option<Status>,
    // 問題の記号（A・Ex・K1・anagram など。JOI の表のますに出す。Phase 36）
    pub index: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PastRow {
    pub contest: String,
    // columns と同じ並び。その記号の問題がなければ None
    pub cells: Vec<Option<PastCell>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PastTable {
    pub columns: Vec<String>,
    // コンテストの開始の新しい順
    pub rows: Vec<PastRow>,
    pub ac_count: usize,
    pub problem_count: usize,
}

// 表を作る。ABC と ARC の共通の問題は、contest-problem.json のとおり両方の表に出る（F8 の 7）
pub fn build_table(
    category: &str,
    contests: &[Contest],
    pairs: &[ContestProblem],
    models: Option<&Models>,
    statuses: Option<&BTreeMap<String, Status>>,
) -> PastTable {
    let mut chosen: Vec<&Contest> = contests
        .iter()
        .filter(|contest| category_of(&contest.id) == Some(category))
        .collect();
    chosen.sort_by(|a, b| {
        b.start_epoch_second
            .cmp(&a.start_epoch_second)
            .then_with(|| b.id.cmp(&a.id))
    });
    let mut by_contest: HashMap<&str, BTreeMap<&str, &str>> = HashMap::new();
    for pair in pairs {
        if category_of(&pair.contest_id) == Some(category)
            && valid_problem_id(&pair.problem_id)
            && !pair.problem_index.is_empty()
            && pair.problem_index.len() <= 8
        {
            by_contest
                .entry(pair.contest_id.as_str())
                .or_default()
                .insert(pair.problem_index.as_str(), pair.problem_id.as_str());
        }
    }
    let mut columns: Vec<String> = chosen
        .iter()
        .filter_map(|contest| by_contest.get(contest.id.as_str()))
        .flat_map(|labels| labels.keys().map(|label| label.to_string()))
        .collect::<std::collections::BTreeSet<String>>()
        .into_iter()
        .collect();
    columns.sort_by_key(|label| label_key(label));
    let mut table = PastTable {
        columns,
        ..PastTable::default()
    };
    for contest in chosen {
        let Some(labels) = by_contest.get(contest.id.as_str()) else {
            continue;
        };
        let cells = table
            .columns
            .iter()
            .map(|label| {
                labels.get(label.as_str()).map(|problem| PastCell {
                    problem: problem.to_string(),
                    difficulty: models.and_then(|models| difficulty_of(models, problem)),
                    status: statuses.and_then(|statuses| statuses.get(*problem).copied()),
                    index: label.clone(),
                })
            })
            .collect::<Vec<_>>();
        table.problem_count += cells.iter().flatten().count();
        table.ac_count += cells
            .iter()
            .flatten()
            .filter(|cell| cell.status == Some(Status::Ac))
            .count();
        table.rows.push(PastRow {
            contest: contest.id.clone(),
            cells,
        });
    }
    table
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PastView {
    pub category: String,
    #[serde(flatten)]
    pub table: PastTable,
    // AC 状況に使った ID の出どころ（ID そのものは入れない）
    pub user_source: UserSource,
    // 読めなかった理由（保存してあるもので表を出したときも入る）
    pub errors: Vec<String>,
    // 提出を 20 回で読み切れなかった
    pub truncated: bool,
    // JOI の表のとき、作った小分け（JOI でなければ None。Phase 36）
    pub joi_kind: Option<JoiKind>,
    // JOI の表のとき、「その他」の回があるか（Phase 36）
    pub joi_other: bool,
}

// 過去問の表を返す（AC24-05〜10）。データのファイルは 24 時間（refresh なら読み直す）、提出は続きだけ。
// joi は JOI の表の小分けの名前（JOI のときだけ使う。Phase 36）
pub fn past_view(
    dir: &Path,
    category: &str,
    joi: Option<&str>,
    choice: UserChoice,
    refresh: bool,
    now: SystemTime,
    fetch: &dyn Fn(&str) -> Result<String, String>,
) -> PastView {
    let mut errors: Vec<String> = Vec::new();
    // 同じ理由は 1 回だけ出す
    let mut push = |error: &Option<String>| {
        if let Some(error) = error
            && !errors.contains(error)
        {
            errors.push(error.clone());
        }
    };
    let Some(category) = CATEGORIES.iter().find(|c| **c == category).copied() else {
        return PastView {
            category: String::new(),
            table: PastTable::default(),
            user_source: UserSource::None,
            errors: vec!["表の種類が違います".to_string()],
            truncated: false,
            joi_kind: None,
            joi_other: false,
        };
    };
    let contests = load_data::<Vec<Contest>>(dir, refresh, now, fetch);
    let pairs = load_data::<Vec<ContestProblem>>(dir, refresh, now, fetch);
    let models = load_data::<Models>(dir, refresh, now, fetch);
    push(&contests.error);
    push(&pairs.error);
    push(&models.error);
    push(&choice.error);
    let submissions = choice
        .user
        .as_deref()
        .map(|user| update_submissions(dir, user, refresh, now, fetch));
    let mut truncated = false;
    if let Some(result) = &submissions {
        push(&result.error);
        truncated = result.truncated;
    }
    // JOI の表：「その他」の回があるか。小分けがない・知らない名前、「その他」の回がないのに「その他」のときは一次予選（F22 の 2・6）
    let joi_other = category == "joi"
        && contests.data.as_ref().is_some_and(|contests| {
            contests
                .iter()
                .any(|contest| joi_kind(&contest.id) == Some(JoiKind::Other))
        });
    let joi_kind = (category == "joi").then(|| match joi.and_then(JoiKind::parse) {
        Some(JoiKind::Other) if !joi_other => JoiKind::Yo1,
        Some(kind) => kind,
        None => JoiKind::Yo1,
    });
    let table = match (&contests.data, &pairs.data) {
        (Some(contests), Some(pairs)) => match joi_kind {
            Some(kind) => build_joi_table(
                kind,
                contests,
                pairs,
                models.data.as_ref(),
                submissions.as_ref().map(|result| &result.saved.problems),
            ),
            None => build_table(
                category,
                contests,
                pairs,
                models.data.as_ref(),
                submissions.as_ref().map(|result| &result.saved.problems),
            ),
        },
        _ => PastTable::default(),
    };
    PastView {
        category: category.to_string(),
        table,
        user_source: if choice.user.is_some() {
            choice.source
        } else {
            UserSource::None
        },
        errors,
        truncated,
        joi_kind,
        joi_other,
    }
}

// ---- 解き直しの一覧（Phase 34。元の版の D-258 と D-263 の追記。docs/windows-features-plan.md 17 章） ----

// 一度に調べる問題の数の上限
const MAX_RETRY_PROBLEMS: usize = 2000;

// 問題の場所（コンテストと、その中の記号）
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryPlace {
    pub contest: String,
    pub index: String,
}

// 解き直しの一覧の 1 問の情報（付けた日・自力／解説は、画面が problem-marks.json の記録から出す）
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryInfo {
    pub problem: String,
    pub places: Vec<RetryPlace>,
    pub difficulty: Option<Difficulty>,
    // AC 状況（保存がない・提出がない問題は None）
    pub status: Option<Status>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryView {
    // 問題 ID の順
    pub problems: Vec<RetryInfo>,
    // contest-problem.json の保存があるか（ないときは場所を出せない。過去問の表を一度開くと読む）
    pub has_places: bool,
    // AC 状況の保存（submissions.json）があるか
    pub has_status: bool,
}

// 問題の場所。過去問の表の種類（ABC・ARC・AGC・JOI）のコンテストだけを、コンテスト ID の順に返す。
// 表の種類のコンテストになければ、ID の順で最初の 1 つ（D-263 の追記。F20 の 5。JOI は Phase 36。記号は JOI だけ 32 文字まで〔F22 の 3〕）
fn retry_places(pairs: &[ContestProblem], problem: &str) -> Vec<RetryPlace> {
    let mut all: Vec<&ContestProblem> = pairs
        .iter()
        .filter(|pair| {
            pair.problem_id == problem
                && valid_problem_id(&pair.contest_id)
                && !pair.problem_index.is_empty()
                && pair.problem_index.len() <= index_max(&pair.contest_id)
        })
        .collect();
    all.sort_by(|a, b| a.contest_id.cmp(&b.contest_id));
    all.dedup_by(|a, b| a.contest_id == b.contest_id);
    let (tables, others): (Vec<_>, Vec<_>) = all
        .into_iter()
        .partition(|pair| category_of(&pair.contest_id).is_some());
    let chosen = if tables.is_empty() {
        others.into_iter().take(1).collect()
    } else {
        tables
    };
    chosen
        .into_iter()
        .map(|pair| RetryPlace {
            contest: pair.contest_id.clone(),
            index: pair.problem_index.clone(),
        })
        .collect()
}

// 解き直しの一覧の情報を、保存してある AtCoder Problems のデータ（contest-problem.json・problem-models.json）と
// AC 状況（submissions.json。最後に過去問の表を出したときの ID のもの）だけで作る。読みに行かない（F20 の 6・足す条件 g）
pub fn retry_view(dir: &Path, problems: &[String]) -> RetryView {
    let wanted: std::collections::BTreeSet<&String> = problems
        .iter()
        .filter(|id| valid_problem_id(id))
        .take(MAX_RETRY_PROBLEMS)
        .collect();
    let pairs = read_saved::<Vec<ContestProblem>>(&data_path::<Vec<ContestProblem>>(dir));
    let models = read_saved::<Models>(&data_path::<Models>(dir));
    let statuses =
        read_saved_submissions(&dir.join(DIR).join(SUBMISSIONS_FILE)).map(|saved| saved.problems);
    RetryView {
        problems: wanted
            .into_iter()
            .map(|problem| RetryInfo {
                problem: problem.clone(),
                places: pairs
                    .as_deref()
                    .map(|pairs| retry_places(pairs, problem))
                    .unwrap_or_default(),
                difficulty: models
                    .as_ref()
                    .and_then(|models| difficulty_of(models, problem)),
                status: statuses
                    .as_ref()
                    .and_then(|statuses| statuses.get(problem).copied()),
            })
            .collect(),
        has_places: pairs.is_some(),
        has_status: statuses.is_some(),
    }
}

// データのファイルを読み書きする処理を、1 つずつにする（同時に古いと見て、2 回読まないように）
static DATA_LOCK: Mutex<()> = Mutex::new(());

// アプリで使う：問題の難易度
pub fn difficulties(dir: &Path, problems: &[String]) -> DifficultiesView {
    let _guard = DATA_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    problem_difficulties(dir, problems, SystemTime::now(), &fetch)
}

// アプリで使う：過去問の表
pub fn past(
    dir: &Path,
    category: &str,
    joi: Option<&str>,
    choice: UserChoice,
    refresh: bool,
) -> PastView {
    let _guard = DATA_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    past_view(
        dir,
        category,
        joi,
        choice,
        refresh,
        SystemTime::now(),
        &fetch,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("atcoder-studio-ap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // 形をまねた小さな偽のデータ（作業 0 で見た形。値は偽のもの）
    const MODELS: &str = r#"{
        "abc999_a": {"slope": -0.001, "intercept": 7.5, "variance": 0.1, "difficulty": -867, "discrimination": 0.004, "irt_loglikelihood": -1.0, "irt_users": 100, "is_experimental": false},
        "abc999_d": {"difficulty": 581, "is_experimental": false},
        "abc999_g": {"difficulty": 2400, "is_experimental": true},
        "ahc999_a": {"is_experimental": false},
        "abc999_x": {"difficulty": 1000}
    }"#;
    const MODELS_NEW: &str = r#"{"abc999_d": {"difficulty": 600, "is_experimental": false}}"#;

    fn modified(path: &Path) -> SystemTime {
        std::fs::metadata(path).unwrap().modified().unwrap()
    }

    // AC24-12：2 秒の間隔（偽の時計・偽の待ち方。本当には待たない。F8 の 12）
    #[test]
    fn waits_two_seconds_between_reads() {
        let start = Instant::now();
        let clock = Cell::new(start);
        let sleeps = RefCell::new(Vec::new());
        let starts = RefCell::new(Vec::new());
        let pacer = Mutex::new(Pacer::new());
        let now = || clock.get();
        let sleep = |d: Duration| {
            sleeps.borrow_mut().push(d);
            clock.set(clock.get() + d);
        };
        // 1 回の読み取りに 0.5 秒かかる
        let get = |_: &str| {
            starts.borrow_mut().push(clock.get());
            clock.set(clock.get() + Duration::from_millis(500));
            Ok(String::new())
        };
        let paced = Paced {
            pacer: &pacer,
            now: &now,
            sleep: &sleep,
            get: &get,
        };
        paced.fetch("u1").unwrap();
        paced.fetch("u2").unwrap();
        // 前の読み取りから 5 秒たっていれば待たない
        clock.set(clock.get() + Duration::from_secs(5));
        paced.fetch("u3").unwrap();
        // 前の読み取りが終わってから 1 秒なら、残りの 1 秒だけ待つ
        clock.set(clock.get() + Duration::from_secs(1));
        paced.fetch("u4").unwrap();
        assert_eq!(
            *sleeps.borrow(),
            vec![Duration::from_secs(2), Duration::from_secs(1)]
        );
        let starts = starts.borrow();
        assert_eq!(starts[0], start);
        assert_eq!(starts[1], start + Duration::from_millis(2500));
        // どの読み始めも、前の読み取りの終わりから 2 秒以上あいている
        for pair in starts.windows(2) {
            assert!(pair[1] - pair[0] >= INTERVAL + Duration::from_millis(500));
        }
    }

    #[test]
    fn the_first_read_does_not_wait() {
        let pacer = Pacer::new();
        assert_eq!(pacer.wait_time(Instant::now()), Duration::ZERO);
    }

    // AC24-04・AC24-12：24 時間たつまでは読み直さない（偽の時計）。「更新」なら読み直す
    #[test]
    fn reads_again_only_after_24_hours() {
        let dir = temp_dir("fresh");
        let calls = RefCell::new(Vec::new());
        let fetch = |url: &str| {
            calls.borrow_mut().push(url.to_string());
            Ok(MODELS.to_string())
        };
        let first = load_data::<Models>(&dir, false, SystemTime::now(), &fetch);
        assert!(first.error.is_none());
        assert_eq!(first.data.unwrap().len(), 5);
        assert_eq!(
            *calls.borrow(),
            vec!["https://kenkoooo.com/atcoder/resources/problem-models.json".to_string()]
        );
        let saved = dir.join("atcoder-problems").join("problem-models.json");
        let at = modified(&saved);
        // 23 時間 59 分後は読まない
        let within =
            load_data::<Models>(&dir, false, at + MAX_AGE - Duration::from_secs(60), &fetch);
        assert!(within.data.is_some() && within.error.is_none());
        assert_eq!(calls.borrow().len(), 1);
        // 24 時間たったら読む
        let after = load_data::<Models>(&dir, false, at + MAX_AGE, &fetch);
        assert!(after.data.is_some());
        assert_eq!(calls.borrow().len(), 2);
        // 「更新」は 24 時間たっていなくても読む
        let at = modified(&saved);
        load_data::<Models>(&dir, true, at, &fetch);
        assert_eq!(calls.borrow().len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // AC24-10：読めないときは、古い保存を使って理由を返す。保存は変えない
    #[test]
    fn keeps_the_old_data_when_reading_fails() {
        let dir = temp_dir("offline");
        let ok = |_: &str| Ok(MODELS.to_string());
        load_data::<Models>(&dir, false, SystemTime::now(), &ok);
        let saved = dir.join("atcoder-problems").join("problem-models.json");
        let before = std::fs::read(&saved).unwrap();
        let fail = |_: &str| {
            Err(curl_failure(
                Some(6),
                "curl: (6) Could not resolve host: kenkoooo.com",
            ))
        };
        let loaded = load_data::<Models>(&dir, true, SystemTime::now(), &fail);
        assert_eq!(loaded.data.unwrap().len(), 5);
        let error = loaded.error.unwrap();
        assert!(
            error.starts_with(
                "AtCoder Problems を読めません：AtCoder Problems のサーバーの名前を引けません"
            ),
            "{error}"
        );
        assert_eq!(std::fs::read(&saved).unwrap(), before);
        // 保存がなければ、データなしで理由だけ
        let empty = temp_dir("offline-empty");
        let loaded = load_data::<Models>(&empty, false, SystemTime::now(), &fail);
        assert!(loaded.data.is_none() && loaded.error.is_some());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&empty);
    }

    // AC24-12：形が違うもの・空のものは使わず、保存もしない（前の保存は残す）
    #[test]
    fn refuses_data_of_a_different_shape() {
        let dir = temp_dir("shape");
        for bad in [
            "",
            "<html>maintenance</html>",
            "{}",
            "[]",
            r#"{"abc999_a": 1}"#,
            r#"{"abc999_a": {"difficulty": "hard"}}"#,
        ] {
            let fetch = |_: &str| Ok(bad.to_string());
            let loaded = load_data::<Models>(&dir, false, SystemTime::now(), &fetch);
            assert!(loaded.data.is_none(), "{bad}");
            assert_eq!(
                loaded.error.as_deref(),
                Some("AtCoder Problems のデータの形が違うので使いません（problem-models.json）")
            );
            assert!(
                !dir.join("atcoder-problems")
                    .join("problem-models.json")
                    .exists()
            );
        }
        // 前の保存は、形の違う応答で置き換えない
        let ok = |_: &str| Ok(MODELS.to_string());
        load_data::<Models>(&dir, false, SystemTime::now(), &ok);
        let bad = |_: &str| Ok("[]".to_string());
        let loaded = load_data::<Models>(&dir, true, SystemTime::now(), &bad);
        assert_eq!(loaded.data.unwrap().len(), 5);
        let ok_new = |_: &str| Ok(MODELS_NEW.to_string());
        let loaded = load_data::<Models>(&dir, true, SystemTime::now(), &ok_new);
        assert_eq!(loaded.data.unwrap().len(), 1);
        // contests.json・contest-problem.json も、形の違うもの・空のものは使わない
        for bad in [
            "[]",
            "{}",
            r#"[{"id": 1}]"#,
            r#"[{"contest_id": "abc999"}]"#,
        ] {
            let fetch = |_: &str| Ok(bad.to_string());
            let contests = load_data::<Vec<Contest>>(&dir, true, SystemTime::now(), &fetch);
            assert!(contests.data.is_none(), "{bad}");
            assert_eq!(
                contests.error.as_deref(),
                Some("AtCoder Problems のデータの形が違うので使いません（contests.json）")
            );
            let pairs = load_data::<Vec<ContestProblem>>(&dir, true, SystemTime::now(), &fetch);
            assert!(pairs.data.is_none(), "{bad}");
            assert_eq!(
                pairs.error.as_deref(),
                Some("AtCoder Problems のデータの形が違うので使いません（contest-problem.json）")
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    // contests.json と contest-problem.json を、決まった URL から読んで保存する
    #[test]
    fn reads_the_other_data_files() {
        let dir = temp_dir("others");
        let urls = RefCell::new(Vec::new());
        let fetch = |url: &str| {
            urls.borrow_mut().push(url.to_string());
            Ok(if url.ends_with("contests.json") {
                CONTESTS.to_string()
            } else {
                PAIRS.to_string()
            })
        };
        let contests = load_data::<Vec<Contest>>(&dir, false, SystemTime::now(), &fetch);
        let pairs = load_data::<Vec<ContestProblem>>(&dir, false, SystemTime::now(), &fetch);
        assert_eq!(
            *urls.borrow(),
            vec![
                "https://kenkoooo.com/atcoder/resources/contests.json".to_string(),
                "https://kenkoooo.com/atcoder/resources/contest-problem.json".to_string()
            ]
        );
        assert_eq!(contests.data.unwrap().len(), 4);
        assert_eq!(
            pairs.data.unwrap()[0],
            ContestProblem {
                contest_id: "abc998".to_string(),
                problem_id: "abc998_a".to_string(),
                problem_index: "A".to_string()
            }
        );
        assert!(dir.join(DIR).join("contests.json").exists());
        assert!(dir.join(DIR).join("contest-problem.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // AC24-12：400 未満の直し方（F8 の 4）
    #[test]
    fn clips_difficulties_below_400() {
        assert_eq!(clip_difficulty(581.0), 581);
        assert_eq!(clip_difficulty(4383.0), 4383);
        assert_eq!(clip_difficulty(400.0), 400);
        assert_eq!(clip_difficulty(322.0), 329);
        assert_eq!(clip_difficulty(0.0), 147);
        assert_eq!(clip_difficulty(-867.0), 17);
        assert_eq!(clip_difficulty(-10000.0), 0);
    }

    // AC24-01・03：難易度のない問題は出さない。試験的な推定には印
    #[test]
    fn returns_difficulties_of_the_problems() {
        let dir = temp_dir("difficulties");
        let calls = Cell::new(0);
        let fetch = |_: &str| {
            calls.set(calls.get() + 1);
            Ok(MODELS.to_string())
        };
        let ids: Vec<String> = [
            "abc999_a", "abc999_d", "abc999_g", "ahc999_a", "abc999_x", "abc999_z", "bad id",
            "../x",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let view = problem_difficulties(&dir, &ids, SystemTime::now(), &fetch);
        assert_eq!(view.error, None);
        let got: Vec<(&str, i64, bool)> = view
            .values
            .iter()
            .map(|(id, d)| (id.as_str(), d.value, d.experimental))
            .collect();
        assert_eq!(
            got,
            vec![
                ("abc999_a", 17, false),
                ("abc999_d", 581, false),
                ("abc999_g", 2400, true),
                ("abc999_x", 1000, false)
            ]
        );
        // 形の合う ID がなければ、読まない
        let view = problem_difficulties(&dir, &["bad id".to_string()], SystemTime::now(), &fetch);
        assert!(view.values.is_empty());
        assert_eq!(calls.get(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // curl の引数：https だけ・圧縮・大きさと時間の上限・リダイレクトをたどらない・Cookie を渡さない・URL は標準入力
    #[test]
    fn curl_reads_without_cookies_or_redirects() {
        let args = curl_args();
        let after = |name: &str| args[args.iter().position(|a| *a == name).unwrap() + 1];
        assert_eq!(after("--proto"), "=https");
        assert_eq!(after("--max-filesize"), MAX_BYTES.to_string());
        assert_eq!(after("--max-time"), "30");
        assert_eq!(after("--config"), "-");
        assert!(args.contains(&"--compressed"));
        assert!(args.contains(&"--fail"));
        for refused in [
            "--location",
            "-L",
            "-b",
            "-c",
            "--cookie",
            "--cookie-jar",
            "--include",
        ] {
            assert!(!args.contains(&refused), "{refused}");
        }
        assert!(args.iter().all(|a| !a.contains("kenkoooo")));
        assert_eq!(
            curl_config("https://kenkoooo.com/atcoder/resources/contests.json"),
            "url = \"https://kenkoooo.com/atcoder/resources/contests.json\"\n"
        );
    }

    #[test]
    fn refuses_other_urls_without_starting_curl() {
        for url in [
            "https://atcoder.jp/home",
            "http://kenkoooo.com/atcoder/resources/contests.json",
            "https://kenkoooo.com.example/atcoder/",
            "https://kenkoooo.com/atcoder/x\nurl = \"https://example.com/\"",
        ] {
            assert_eq!(
                fetch_with_curl(url),
                Err("AtCoder Problems の URL の形が違います".to_string()),
                "{url}"
            );
        }
    }

    #[test]
    fn stops_reading_too_large_responses() {
        assert_eq!(read_limited(&b"12345"[..], 5).unwrap(), b"12345");
        assert_eq!(
            read_limited(&b"123456"[..], 5),
            Err("AtCoder Problems を読めません：応答が大きすぎるので使いません".to_string())
        );
        // 保存してあるものも、大きすぎれば読まない
        let dir = temp_dir("large");
        let path = dir.join("problem-models.json");
        std::fs::write(&path, MODELS).unwrap();
        assert!(read_saved::<Models>(&path).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- T4：ID・提出・表（偽の ID・偽のデータ。通信しない） ----

    const FAKE_USER: &str = "fake_user";

    fn submissions_json(items: &[(i64, &str, &str)]) -> String {
        let list: Vec<String> = items
            .iter()
            .map(|(second, problem, result)| {
                format!(
                    r#"{{"id": 1, "epoch_second": {second}, "problem_id": "{problem}", "contest_id": "x", "user_id": "fake_user", "language": "Rust", "point": 0.0, "length": 1, "result": "{result}", "execution_time": 1}}"#
                )
            })
            .collect();
        format!("[{}]", list.join(","))
    }

    // F8 の 14：ID の形を確かめてから URL に入れる。改行・"・\・& などの入った ID は断る
    #[test]
    fn refuses_user_ids_of_a_different_shape() {
        assert!(valid_user("fake_user"));
        assert!(valid_user("A1_b2"));
        assert!(valid_user("x"));
        assert!(valid_user("abcdefghijklmnop"));
        for bad in [
            "",
            "abcdefghijklmnopq",
            "fake\nuser",
            "fake\r\nuser",
            "fake\"user",
            "fake\\user",
            "fake&from_second=0",
            "fake user",
            "fake-user",
            "fake/user",
            "fake?user",
            "fake#user",
            "fake%0auser",
            "ｆａｋｅ",
            "fake\u{0}",
        ] {
            assert!(!valid_user(bad), "{bad:?}");
            assert_eq!(submissions_url(bad, 0), None, "{bad:?}");
        }
        assert_eq!(
            submissions_url(FAKE_USER, 1_700_000_000).as_deref(),
            Some(
                "https://kenkoooo.com/atcoder/atcoder-api/v3/user/submissions?user=fake_user&from_second=1700000000"
            )
        );
        // 形の違う ID では、提出を読まない
        let dir = temp_dir("bad-user");
        let calls = Cell::new(0);
        let fetch = |_: &str| {
            calls.set(calls.get() + 1);
            Ok("[]".to_string())
        };
        let result = update_submissions(&dir, "fake\nuser", true, SystemTime::now(), &fetch);
        assert_eq!(calls.get(), 0);
        assert!(result.error.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // AC24-05・08・12：続きから読む。AC は AC のまま。保存のファイル名に ID を入れない
    #[test]
    fn reads_submissions_from_where_it_stopped() {
        let dir = temp_dir("submissions");
        let urls = RefCell::new(Vec::new());
        let reply = RefCell::new(submissions_json(&[
            (100, "abc999_a", "AC"),
            (110, "abc999_b", "WA"),
            (120, "abc999_a", "WA"),
        ]));
        let fetch = |url: &str| {
            urls.borrow_mut().push(url.to_string());
            Ok(reply.borrow().clone())
        };
        let start = SystemTime::now();
        let first = update_submissions(&dir, FAKE_USER, false, start, &fetch);
        assert_eq!(first.error, None);
        assert!(!first.truncated);
        assert_eq!(first.saved.problems.get("abc999_a"), Some(&Status::Ac));
        assert_eq!(first.saved.problems.get("abc999_b"), Some(&Status::Tried));
        assert_eq!(first.saved.from_second, 120);
        assert!(urls.borrow()[0].ends_with("user=fake_user&from_second=0"));
        // 保存のファイル名は submissions.json だけ
        let names: Vec<String> = std::fs::read_dir(dir.join(DIR))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["submissions.json".to_string()]);
        // 1 分たつまでは（タブを開いただけなら）読まない
        let again = update_submissions(
            &dir,
            FAKE_USER,
            false,
            start + Duration::from_secs(59),
            &fetch,
        );
        assert_eq!(urls.borrow().len(), 1);
        assert_eq!(again.saved, first.saved);
        // 「更新」なら読む。続き（最後の提出の時刻）から読む
        *reply.borrow_mut() = submissions_json(&[(120, "abc999_a", "WA"), (130, "abc999_b", "AC")]);
        let next = update_submissions(
            &dir,
            FAKE_USER,
            true,
            start + Duration::from_secs(59),
            &fetch,
        );
        assert!(urls.borrow()[1].ends_with("from_second=120"));
        assert_eq!(next.saved.problems.get("abc999_b"), Some(&Status::Ac));
        assert_eq!(next.saved.from_second, 130);
        // 1 分たてば、タブを開いたときも読む
        update_submissions(
            &dir,
            FAKE_USER,
            false,
            start + Duration::from_secs(120),
            &fetch,
        );
        assert_eq!(urls.borrow().len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // AC24-12：1 回の読み直しは 20 回まで。続きは次の「更新」で
    #[test]
    fn reads_at_most_20_pages_at_a_time() {
        let dir = temp_dir("pages");
        let calls = Cell::new(0i64);
        let fetch = |_: &str| {
            let page = calls.get();
            calls.set(page + 1);
            // どの回も 500 件（時刻は回ごとに進む）
            let items: Vec<(i64, String)> = (0..PAGE_SIZE as i64)
                .map(|i| (page * 1000 + i, format!("abc{:03}_a", i % 100)))
                .collect();
            let refs: Vec<(i64, &str, &str)> = items
                .iter()
                .map(|(second, problem)| (*second, problem.as_str(), "WA"))
                .collect();
            Ok(submissions_json(&refs))
        };
        let result = update_submissions(&dir, FAKE_USER, true, SystemTime::now(), &fetch);
        assert_eq!(calls.get(), MAX_PAGES as i64);
        assert!(result.truncated);
        assert_eq!(result.error, None);
        assert_eq!(result.saved.from_second, 19 * 1000 + 499);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 500 件がすべて同じ時刻でも、同じところを読み続けない
    #[test]
    fn moves_on_when_a_full_page_has_one_second() {
        let dir = temp_dir("same-second");
        let urls = RefCell::new(Vec::new());
        let fetch = |url: &str| {
            urls.borrow_mut().push(url.to_string());
            if urls.borrow().len() == 1 {
                let items: Vec<(i64, &str, &str)> =
                    (0..PAGE_SIZE).map(|_| (0, "abc999_a", "WA")).collect();
                Ok(submissions_json(&items))
            } else {
                Ok("[]".to_string())
            }
        };
        update_submissions(&dir, FAKE_USER, true, SystemTime::now(), &fetch);
        assert_eq!(urls.borrow().len(), 2);
        assert!(urls.borrow()[1].ends_with("from_second=1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // F8 の 3 の (c)：ID が変わったら、保存を捨てて初めから読む
    #[test]
    fn starts_over_when_the_user_changes() {
        let dir = temp_dir("user-change");
        let first = |_: &str| Ok(submissions_json(&[(100, "abc999_a", "AC")]));
        update_submissions(&dir, FAKE_USER, true, SystemTime::now(), &first);
        let urls = RefCell::new(Vec::new());
        let second = |url: &str| {
            urls.borrow_mut().push(url.to_string());
            Ok(submissions_json(&[(50, "abc999_b", "WA")]))
        };
        let result = update_submissions(&dir, "other_user", false, SystemTime::now(), &second);
        assert!(urls.borrow()[0].ends_with("user=other_user&from_second=0"));
        assert_eq!(result.saved.problems.get("abc999_a"), None);
        assert_eq!(result.saved.problems.get("abc999_b"), Some(&Status::Tried));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // AC24-10・F8 の 15：読めないときは保存してある AC 状況を使い、理由に ID を入れない
    #[test]
    fn keeps_statuses_and_hides_the_user_when_reading_fails() {
        let dir = temp_dir("submissions-offline");
        let ok = |_: &str| Ok(submissions_json(&[(100, "abc999_a", "AC")]));
        update_submissions(&dir, FAKE_USER, true, SystemTime::now(), &ok);
        let fail = |url: &str| Err(format!("AtCoder Problems を読めません：{url} に届きません"));
        let result = update_submissions(&dir, FAKE_USER, true, SystemTime::now(), &fail);
        let error = result.error.unwrap();
        assert!(!error.contains(FAKE_USER), "{error}");
        assert!(error.contains("（ID）"), "{error}");
        assert_eq!(result.saved.problems.get("abc999_a"), Some(&Status::Ac));
        // 形の違う応答は使わない
        let bad = |_: &str| Ok("{\"error\": 1}".to_string());
        let result = update_submissions(&dir, FAKE_USER, true, SystemTime::now(), &bad);
        assert_eq!(
            result.error.as_deref(),
            Some("AtCoder Problems の提出の形が違うので使いません")
        );
        assert_eq!(result.saved.problems.get("abc999_a"), Some(&Status::Ac));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // D-241：設定の ID があればそれ。空ならログインの ID。どちらもなければ AC 状況なし（AC24-09・13）
    #[test]
    fn chooses_the_user_from_settings_or_login() {
        let not_called =
            || -> Result<Option<String>, String> { panic!("ログインの ID を読まない") };
        assert_eq!(
            choose_user(FAKE_USER, not_called),
            UserChoice {
                user: Some(FAKE_USER.to_string()),
                source: UserSource::Settings,
                error: None
            }
        );
        let bad = choose_user("bad id", not_called);
        assert_eq!((bad.user, bad.source), (None, UserSource::None));
        assert!(bad.error.is_some());
        assert_eq!(
            choose_user("", || Ok(Some("login_user".to_string()))),
            UserChoice {
                user: Some("login_user".to_string()),
                source: UserSource::Login,
                error: None
            }
        );
        assert_eq!(
            choose_user("", || Ok(None)),
            UserChoice {
                user: None,
                source: UserSource::None,
                error: None
            }
        );
        // ログインの ID の形が違えば使わない
        assert_eq!(choose_user("", || Ok(Some("a&b".to_string()))).user, None);
        assert!(choose_user("", || Err("x".to_string())).error.is_some());
    }

    #[test]
    fn tells_the_category_of_a_contest() {
        assert_eq!(category_of("abc481"), Some("abc"));
        assert_eq!(category_of("arc180"), Some("arc"));
        assert_eq!(category_of("agc068"), Some("agc"));
        // 小さな作業 2 の件 6（元の版の D-255。F28）：種類の 3 文字と数字 3 桁以上。
        // 前は 6 文字だけを拾っていたので "abc1000"・"awc0001" は種類なしだった（前からあるテストの期待する値を変えた）
        assert_eq!(category_of("abc1000"), Some("abc"));
        assert_eq!(category_of("awc0001"), Some("awc"));
        assert_eq!(category_of("awc0191"), Some("awc"));
        // 種類の一覧にない 3 文字の ID は、数字の桁によらず種類なし（足す条件 a）
        for other in [
            "ahc040",
            "ahc1000",
            "abc48",
            "awc01",
            "awc",
            "abc48a",
            "awc0001a",
            "abc12a3",
            "abs",
            "ABC481",
            "AWC0001",
            "practice2",
        ] {
            assert_eq!(category_of(other), None, "{other}");
        }
    }

    // 小さな作業 2 の件 6（元の版の D-255。F28。S2-06）：AWC の表。新しい順、列は出す回にある記号すべて（O まで）、
    // diff はなく、AC 状況はほかの表と同じ。ほかの種類の回は入らない
    #[test]
    fn builds_the_awc_table() {
        assert!(CATEGORIES.contains(&"awc"));
        let contests = vec![
            Contest {
                id: "awc9998".to_string(),
                start_epoch_second: 100,
            },
            Contest {
                id: "awc9999".to_string(),
                start_epoch_second: 200,
            },
            Contest {
                id: "abc999".to_string(),
                start_epoch_second: 300,
            },
        ];
        let pair = |contest: &str, index: char| ContestProblem {
            contest_id: contest.to_string(),
            problem_id: format!("{contest}_{}", index.to_ascii_lowercase()),
            problem_index: index.to_string(),
        };
        let mut pairs: Vec<ContestProblem> = ('A'..='E').map(|c| pair("awc9998", c)).collect();
        pairs.extend(('A'..='O').map(|c| pair("awc9999", c)));
        pairs.push(pair("abc999", 'A'));
        let models: Models = serde_json::from_str(MODELS).unwrap();
        let statuses: BTreeMap<String, Status> = [
            ("awc9999_o".to_string(), Status::Ac),
            ("awc9998_a".to_string(), Status::Tried),
        ]
        .into_iter()
        .collect();
        let table = build_table("awc", &contests, &pairs, Some(&models), Some(&statuses));
        let columns: Vec<String> = ('A'..='O').map(|c| c.to_string()).collect();
        assert_eq!(table.columns, columns);
        let rows: Vec<&str> = table.rows.iter().map(|row| row.contest.as_str()).collect();
        assert_eq!(rows, vec!["awc9999", "awc9998"]);
        assert_eq!(table.rows[1].cells[5], None);
        assert!(
            table
                .rows
                .iter()
                .flat_map(|row| row.cells.iter().flatten())
                .all(|cell| cell.difficulty.is_none())
        );
        assert_eq!(
            table.rows[0].cells[14].as_ref().unwrap().problem,
            "awc9999_o"
        );
        assert_eq!(table.problem_count, 20);
        assert_eq!(table.ac_count, 1);
        // ABC の表には AWC の回は入らない
        let abc = build_table("abc", &contests, &pairs, Some(&models), Some(&statuses));
        assert_eq!(abc.rows.len(), 1);
    }

    // AC36-02 と F22 の 2：コンテスト ID の形から JOI の小分けを決める（ID は形をまねたもの）
    #[test]
    fn tells_the_joi_kind_of_a_contest() {
        use JoiKind::*;
        for (id, kind) in [
            ("joi2020yo1a", Yo1),
            ("joi2027yo1b", Yo1),
            ("joi2021yo1c", Yo1),
            ("joi2006yo", Yo),
            ("joi2020yo2", Yo),
            ("joi2025ho", Ho),
            ("joi2026sf", Ho),
            ("joi2026final", Ho),
            ("joisc2007", Sc),
            ("joisc2013-day1", Sc),
            ("joisc2012-day12", Sc),
            ("joisp2025", Sc),
            ("joiopen2025", Open),
            ("joiopen2016x", Open),
            ("joiopen20169", Open),
            ("joig2025-open", Joig),
            ("joigsp2025", Joig),
            ("joig2026final", Joig),
            // どれにも当たらない joi… は「その他」
            ("joi2020yo1d", Other),
            ("joi2020yo1", Other),
            ("joi2020yo3", Other),
            ("joi202yo", Other),
            ("joisc2013-day", Other),
            ("joisc2013-dayx", Other),
            ("joisp2025-day1", Other),
            ("joiopen2016ab", Other),
            ("joiopen", Other),
            ("joi-practice", Other),
            ("joi", Other),
        ] {
            assert_eq!(joi_kind(id), Some(kind), "{id}");
            assert_eq!(category_of(id), Some("joi"), "{id}");
        }
        // joi で始まらないもの・大文字・ID の形でないものは JOI ではない
        for other in [
            "abc481",
            "jo2024ho",
            "JOI2024HO",
            "Joi2024ho",
            "joi2024ho/x",
            "",
            "xjoi2024ho",
        ] {
            assert_eq!(joi_kind(other), None, "{other}");
            assert_ne!(category_of(other), Some("joi"), "{other}");
        }
        // 名前の読み書き
        for kind in [Yo1, Yo, Ho, Sc, Open, Joig, Other] {
            let name = serde_json::to_value(kind).unwrap();
            assert_eq!(JoiKind::parse(name.as_str().unwrap()), Some(kind));
        }
        assert_eq!(serde_json::to_value(Yo1).unwrap(), "yo1");
        assert_eq!(serde_json::to_value(Joig).unwrap(), "joig");
        for bad in ["", "YO1", "abc", "yo1 ", "others"] {
            assert_eq!(JoiKind::parse(bad), None, "{bad}");
        }
    }

    const JOI_CONTESTS: &str = r#"[
        {"id": "joi2025ho", "start_epoch_second": 300, "duration_second": 1, "title": "x", "rate_change": "-"},
        {"id": "joi2026sf", "start_epoch_second": 400, "duration_second": 1, "title": "x", "rate_change": "-"},
        {"id": "joi2024ho", "start_epoch_second": 200, "duration_second": 1, "title": "x", "rate_change": "-"},
        {"id": "joi2023ho", "start_epoch_second": 100, "duration_second": 1, "title": "x", "rate_change": "-"},
        {"id": "joisc2007", "start_epoch_second": 50, "duration_second": 1, "title": "x", "rate_change": "-"},
        {"id": "joi2020yo1a", "start_epoch_second": 60, "duration_second": 1, "title": "x", "rate_change": "-"},
        {"id": "joi2099zz", "start_epoch_second": 70, "duration_second": 1, "title": "x", "rate_change": "-"},
        {"id": "abc999", "start_epoch_second": 500, "duration_second": 1, "title": "x", "rate_change": "-"}
    ]"#;
    const JOI_PAIRS: &str = r#"[
        {"contest_id": "joi2025ho", "problem_id": "joi2025ho_b", "problem_index": "B"},
        {"contest_id": "joi2025ho", "problem_id": "joi2025ho_a", "problem_index": "A"},
        {"contest_id": "joi2025ho", "problem_id": "joi2025ho_c", "problem_index": "C"},
        {"contest_id": "joi2026sf", "problem_id": "joi2026sf_k10", "problem_index": "K10"},
        {"contest_id": "joi2026sf", "problem_id": "joi2026sf_k2", "problem_index": "K2"},
        {"contest_id": "joi2026sf", "problem_id": "joi2026sf_k1", "problem_index": "K1"},
        {"contest_id": "joi2026sf", "problem_id": "joi2026sf_10", "problem_index": "10"},
        {"contest_id": "joi2026sf", "problem_id": "joi2026sf_2", "problem_index": "2"},
        {"contest_id": "joi2024ho", "problem_id": "joi2024ho_a", "problem_index": "A"},
        {"contest_id": "joi2024ho", "problem_id": "joi2024ho_long", "problem_index": "abcdefghijklmnopqrstuvwxyzabcdef"},
        {"contest_id": "joi2024ho", "problem_id": "joi2024ho_toolong", "problem_index": "abcdefghijklmnopqrstuvwxyzabcdefg"},
        {"contest_id": "joi2024ho", "problem_id": "../x", "problem_index": "B"},
        {"contest_id": "joisc2007", "problem_id": "joisc2007_anagra", "problem_index": "anagram"},
        {"contest_id": "joisc2007", "problem_id": "joisc2007_buildi", "problem_index": "building"},
        {"contest_id": "joi2020yo1a", "problem_id": "joi2020yo1a_a", "problem_index": "A"},
        {"contest_id": "joi2099zz", "problem_id": "joi2099zz_a", "problem_index": "A"},
        {"contest_id": "abc999", "problem_id": "abc999_a", "problem_index": "A"}
    ]"#;

    // AC36-02〜04：JOI の表。選んだ小分けのコンテストを新しい順に、列は「1・2・3 …」、回の中は記号の順（数字の部分は数として比べる）。
    // ますに記号。記号は 32 文字まで（F22 の 3）。AC 数と問題数。問題がない回は出さない
    #[test]
    fn builds_the_joi_table() {
        let contests: Vec<Contest> = serde_json::from_str(JOI_CONTESTS).unwrap();
        let pairs: Vec<ContestProblem> = serde_json::from_str(JOI_PAIRS).unwrap();
        let statuses: BTreeMap<String, Status> = [
            ("joi2025ho_a".to_string(), Status::Ac),
            ("joi2026sf_k2".to_string(), Status::Tried),
            ("joi2026sf_k10".to_string(), Status::Ac),
            ("abc999_a".to_string(), Status::Ac),
        ]
        .into_iter()
        .collect();
        let table = build_joi_table(JoiKind::Ho, &contests, &pairs, None, Some(&statuses));
        assert_eq!(table.columns, vec!["1", "2", "3", "4", "5"]);
        let rows: Vec<&str> = table.rows.iter().map(|row| row.contest.as_str()).collect();
        assert_eq!(rows, vec!["joi2026sf", "joi2025ho", "joi2024ho"]);
        let labels = |row: usize| -> Vec<Option<String>> {
            table.rows[row]
                .cells
                .iter()
                .map(|cell| cell.as_ref().map(|cell| cell.index.clone()))
                .collect()
        };
        let some = |label: &str| Some(label.to_string());
        assert_eq!(
            labels(0),
            vec![some("2"), some("10"), some("K1"), some("K2"), some("K10")]
        );
        assert_eq!(labels(1), vec![some("A"), some("B"), some("C"), None, None]);
        assert_eq!(
            labels(2),
            vec![
                some("A"),
                some("abcdefghijklmnopqrstuvwxyzabcdef"),
                None,
                None,
                None
            ]
        );
        let sf = &table.rows[0].cells;
        assert_eq!(sf[3].as_ref().unwrap().problem, "joi2026sf_k2");
        assert_eq!(sf[3].as_ref().unwrap().status, Some(Status::Tried));
        assert_eq!(sf[4].as_ref().unwrap().status, Some(Status::Ac));
        assert_eq!(sf[0].as_ref().unwrap().difficulty, None);
        assert_eq!(table.problem_count, 10);
        assert_eq!(table.ac_count, 2);

        // 春合宿：英単語の記号
        let sc = build_joi_table(JoiKind::Sc, &contests, &pairs, None, None);
        assert_eq!(sc.columns, vec!["1", "2"]);
        assert_eq!(sc.rows.len(), 1);
        let cell = sc.rows[0].cells[0].as_ref().unwrap();
        assert_eq!(
            (cell.problem.as_str(), cell.index.as_str()),
            ("joisc2007_anagra", "anagram")
        );
        assert_eq!(sc.rows[0].cells[1].as_ref().unwrap().index, "building");
        assert_eq!(sc.ac_count, 0);
        // 「その他」と、回のない小分け
        let other = build_joi_table(JoiKind::Other, &contests, &pairs, None, None);
        assert_eq!(other.rows.len(), 1);
        assert_eq!(other.rows[0].contest, "joi2099zz");
        let open = build_joi_table(JoiKind::Open, &contests, &pairs, None, None);
        assert!(open.rows.is_empty());
        assert!(open.columns.is_empty());
        assert_eq!(open.problem_count, 0);
    }

    // AC36-07：ABC などの表は今までと同じ（記号の上限も 8 文字のまま）。ますには記号も入る
    #[test]
    fn abc_tables_keep_their_shape_and_carry_the_index() {
        let contests: Vec<Contest> = serde_json::from_str(CONTESTS).unwrap();
        let mut pairs: Vec<ContestProblem> = serde_json::from_str(PAIRS).unwrap();
        pairs.push(ContestProblem {
            contest_id: "abc999".to_string(),
            problem_id: "abc999_z".to_string(),
            problem_index: "ABCDEFGHI".to_string(),
        });
        let table = build_table("abc", &contests, &pairs, None, None);
        assert_eq!(table.columns, vec!["A", "D", "F", "H", "Ex"]);
        let labels: Vec<Option<&str>> = table.rows[0]
            .cells
            .iter()
            .map(|cell| cell.as_ref().map(|cell| cell.index.as_str()))
            .collect();
        assert_eq!(
            labels,
            vec![Some("A"), Some("D"), Some("F"), Some("H"), None]
        );
        assert_eq!(table.rows[1].cells[4].as_ref().unwrap().index, "Ex");
        // JOI のコンテストは ABC の表に入らない
        let joi_contests: Vec<Contest> = serde_json::from_str(JOI_CONTESTS).unwrap();
        let joi_pairs: Vec<ContestProblem> = serde_json::from_str(JOI_PAIRS).unwrap();
        let abc = build_table("abc", &joi_contests, &joi_pairs, None, None);
        assert_eq!(abc.rows.len(), 1);
        assert_eq!(abc.rows[0].contest, "abc999");
    }

    // AC36-01・02 と F22 の 2・6：JOI の表を返す。小分けがない・知らない名前は一次予選。
    // 「その他」は、あるときだけ作り、ないときは一次予選。ABC などの表には JOI の欄が入らない
    #[test]
    fn returns_the_joi_view() {
        let dir = temp_dir("past-joi");
        let fetch = |url: &str| {
            Ok(if url.ends_with("contests.json") {
                JOI_CONTESTS.to_string()
            } else if url.ends_with("contest-problem.json") {
                JOI_PAIRS.to_string()
            } else if url.ends_with("problem-models.json") {
                MODELS.to_string()
            } else {
                submissions_json(&[(100, "joi2025ho_a", "AC")])
            })
        };
        let choice = || UserChoice {
            user: Some(FAKE_USER.to_string()),
            source: UserSource::Settings,
            error: None,
        };
        let view = |joi: Option<&str>| {
            past_view(&dir, "joi", joi, choice(), false, SystemTime::now(), &fetch)
        };
        let ho = view(Some("ho"));
        assert_eq!(ho.errors, Vec::<String>::new());
        assert_eq!(ho.category, "joi");
        assert_eq!(ho.joi_kind, Some(JoiKind::Ho));
        assert!(ho.joi_other);
        assert_eq!(ho.table.rows.len(), 3);
        assert_eq!(ho.table.ac_count, 1);
        let json = serde_json::to_string(&ho).unwrap();
        assert!(json.contains("\"joiKind\":\"ho\""), "{json}");
        assert!(json.contains("\"joiOther\":true"), "{json}");
        assert!(json.contains("\"index\":\"K10\""), "{json}");
        assert!(!json.contains(FAKE_USER), "{json}");
        for joi in [None, Some("abc"), Some(""), Some("HO")] {
            let first = view(joi);
            assert_eq!(first.joi_kind, Some(JoiKind::Yo1), "{joi:?}");
            assert_eq!(first.table.rows.len(), 1, "{joi:?}");
            assert_eq!(first.table.rows[0].contest, "joi2020yo1a");
        }
        let other = view(Some("other"));
        assert_eq!(other.joi_kind, Some(JoiKind::Other));
        assert_eq!(other.table.rows[0].contest, "joi2099zz");
        // ABC の表：JOI の欄は入らない
        let abc = past_view(
            &dir,
            "abc",
            Some("ho"),
            choice(),
            false,
            SystemTime::now(),
            &fetch,
        );
        assert_eq!(abc.joi_kind, None);
        assert!(!abc.joi_other);
        assert_eq!(abc.table.rows.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);

        // 「その他」の回がないときは、「その他」を頼まれても一次予選
        let dir = temp_dir("past-joi-no-other");
        let contests = JOI_CONTESTS.replace("joi2099zz", "joi2019yo");
        let pairs = JOI_PAIRS.replace("joi2099zz", "joi2019yo");
        let fetch = |url: &str| {
            Ok(if url.ends_with("contests.json") {
                contests.clone()
            } else if url.ends_with("contest-problem.json") {
                pairs.clone()
            } else if url.ends_with("problem-models.json") {
                MODELS.to_string()
            } else {
                submissions_json(&[])
            })
        };
        let view = past_view(
            &dir,
            "joi",
            Some("other"),
            choice(),
            false,
            SystemTime::now(),
            &fetch,
        );
        assert!(!view.joi_other);
        assert_eq!(view.joi_kind, Some(JoiKind::Yo1));
        assert_eq!(view.table.rows[0].contest, "joi2020yo1a");
        let yo = past_view(
            &dir,
            "joi",
            Some("yo"),
            choice(),
            false,
            SystemTime::now(),
            &fetch,
        );
        assert_eq!(yo.table.rows[0].contest, "joi2019yo");
        let _ = std::fs::remove_dir_all(&dir);
    }

    const CONTESTS: &str = r#"[
        {"id": "abc998", "start_epoch_second": 100, "duration_second": 1, "title": "x", "rate_change": "-"},
        {"id": "abc999", "start_epoch_second": 200, "duration_second": 1, "title": "x", "rate_change": "-"},
        {"id": "arc999", "start_epoch_second": 150, "duration_second": 1, "title": "x", "rate_change": "-"},
        {"id": "ahc999", "start_epoch_second": 300, "duration_second": 1, "title": "x", "rate_change": "-"}
    ]"#;
    const PAIRS: &str = r#"[
        {"contest_id": "abc998", "problem_id": "abc998_a", "problem_index": "A"},
        {"contest_id": "abc998", "problem_id": "abc998_h", "problem_index": "Ex"},
        {"contest_id": "abc999", "problem_id": "abc999_a", "problem_index": "A"},
        {"contest_id": "abc999", "problem_id": "abc999_d", "problem_index": "D"},
        {"contest_id": "abc999", "problem_id": "abc999_h", "problem_index": "H"},
        {"contest_id": "abc999", "problem_id": "arc999_a", "problem_index": "F"},
        {"contest_id": "arc999", "problem_id": "arc999_a", "problem_index": "C"},
        {"contest_id": "arc999", "problem_id": "arc999_f2", "problem_index": "F2"},
        {"contest_id": "arc999", "problem_id": "arc999_f", "problem_index": "F"},
        {"contest_id": "ahc999", "problem_id": "ahc999_a", "problem_index": "A"}
    ]"#;

    // AC24-05・06：行は新しい順、列は記号の順。AC 数と問題数。共通の問題は両方の表に出る
    #[test]
    fn builds_the_table_for_a_category() {
        let contests: Vec<Contest> = serde_json::from_str(CONTESTS).unwrap();
        let pairs: Vec<ContestProblem> = serde_json::from_str(PAIRS).unwrap();
        let models: Models = serde_json::from_str(MODELS).unwrap();
        let statuses: BTreeMap<String, Status> = [
            ("abc999_a".to_string(), Status::Ac),
            ("abc999_d".to_string(), Status::Tried),
            ("arc999_a".to_string(), Status::Ac),
        ]
        .into_iter()
        .collect();
        let table = build_table("abc", &contests, &pairs, Some(&models), Some(&statuses));
        assert_eq!(table.columns, vec!["A", "D", "F", "H", "Ex"]);
        let rows: Vec<&str> = table.rows.iter().map(|row| row.contest.as_str()).collect();
        assert_eq!(rows, vec!["abc999", "abc998"]);
        let first = &table.rows[0].cells;
        assert_eq!(first[0].as_ref().unwrap().problem, "abc999_a");
        assert_eq!(first[0].as_ref().unwrap().status, Some(Status::Ac));
        assert_eq!(
            first[1].as_ref().unwrap().difficulty,
            Some(Difficulty {
                value: 581,
                experimental: false
            })
        );
        assert_eq!(first[1].as_ref().unwrap().status, Some(Status::Tried));
        assert_eq!(first[2].as_ref().unwrap().problem, "arc999_a");
        assert_eq!(first[4], None);
        assert_eq!(table.rows[1].cells[1], None);
        assert_eq!(table.problem_count, 6);
        assert_eq!(table.ac_count, 2);
        let arc = build_table("arc", &contests, &pairs, Some(&models), Some(&statuses));
        assert_eq!(arc.columns, vec!["C", "F", "F2"]);
        assert_eq!(arc.ac_count, 1);
        assert!(
            build_table("agc", &contests, &pairs, None, None)
                .rows
                .is_empty()
        );
        // ID がなければ（AC24-09）、AC 状況は出ず diff だけ
        let plain = build_table("abc", &contests, &pairs, Some(&models), None);
        assert!(
            plain
                .rows
                .iter()
                .flat_map(|row| row.cells.iter().flatten())
                .all(|cell| cell.status.is_none())
        );
        assert_eq!(plain.ac_count, 0);
    }

    // AC24-05・09・10：表を返す。ID そのものは返すものに入らない。読めなければ保存してあるもので表を出し、理由を返す
    #[test]
    fn returns_the_past_view() {
        let dir = temp_dir("past");
        let fetch = |url: &str| {
            Ok(if url.ends_with("contests.json") {
                CONTESTS.to_string()
            } else if url.ends_with("contest-problem.json") {
                PAIRS.to_string()
            } else if url.ends_with("problem-models.json") {
                MODELS.to_string()
            } else {
                submissions_json(&[(100, "abc999_a", "AC")])
            })
        };
        let choice = || UserChoice {
            user: Some(FAKE_USER.to_string()),
            source: UserSource::Settings,
            error: None,
        };
        let view = past_view(
            &dir,
            "abc",
            None,
            choice(),
            false,
            SystemTime::now(),
            &fetch,
        );
        assert_eq!(view.errors, Vec::<String>::new());
        assert_eq!(view.user_source, UserSource::Settings);
        assert_eq!(view.table.ac_count, 1);
        let json = serde_json::to_string(&view).unwrap();
        assert!(!json.contains(FAKE_USER), "{json}");
        assert!(json.contains("\"userSource\":\"settings\""));
        assert!(json.contains("\"acCount\":1"));
        // ID がなければ diff だけ
        let none = UserChoice {
            user: None,
            source: UserSource::None,
            error: None,
        };
        let view = past_view(&dir, "abc", None, none, false, SystemTime::now(), &fetch);
        assert_eq!(view.user_source, UserSource::None);
        assert_eq!(view.table.ac_count, 0);
        // 読めなくても、保存してあるもので表を出す
        let fail = |_: &str| {
            Err(curl_failure(
                Some(6),
                "curl: (6) Could not resolve host: kenkoooo.com",
            ))
        };
        let view = past_view(&dir, "abc", None, choice(), true, SystemTime::now(), &fail);
        assert_eq!(view.table.rows.len(), 2);
        assert_eq!(view.table.ac_count, 1);
        assert_eq!(view.errors.len(), 1, "{:?}", view.errors);
        assert!(view.errors[0].contains("名前を引けません"));
        // 知らない種類は断る
        assert_eq!(
            past_view(
                &dir,
                "ahc",
                None,
                choice(),
                false,
                SystemTime::now(),
                &fetch
            )
            .errors,
            vec!["表の種類が違います".to_string()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn curl_failures_name_the_reason() {
        assert_eq!(
            curl_failure(Some(22), "curl: (22) The requested URL returned error: 404"),
            "AtCoder Problems を読めません：AtCoder Problems がエラーを返しました（curl: (22) The requested URL returned error: 404）"
        );
        assert_eq!(
            curl_failure(Some(99), "x"),
            "AtCoder Problems を読めません：x"
        );
    }

    // AC34-03・05 と F20 の 5・6・足す条件 g・h：解き直しの一覧の情報は、保存してあるデータだけで作る（読みに行く手段を持たない）。
    // 場所は表の種類のコンテストだけ（2 つのコンテストにある問題は両方）。表の種類になければ最初の 1 つ。
    // ID・データはどれも偽のもの
    // AC36-06 と D-263 の追記：解き直しの一覧の場所に、JOI のコンテストも表の種類として出る（表の種類でないコンテストは出さない）
    #[test]
    fn retry_places_include_joi_contests() {
        let pairs: Vec<ContestProblem> = serde_json::from_str(
            r#"[
                {"contest_id": "joi2024ho", "problem_id": "joi2024ho_a", "problem_index": "A"},
                {"contest_id": "fakedt_99", "problem_id": "joi2024ho_a", "problem_index": "C"},
                {"contest_id": "joisc2007", "problem_id": "joisc2007_anagra", "problem_index": "anagram"},
                {"contest_id": "joisc2008", "problem_id": "joisc2008_buildi", "problem_index": "buildings"}
            ]"#,
        )
        .unwrap();
        // JOI の記号は、表と同じく 32 文字まで（F22 の 3）
        assert_eq!(
            retry_places(&pairs, "joisc2008_buildi"),
            vec![RetryPlace {
                contest: "joisc2008".to_string(),
                index: "buildings".to_string(),
            }]
        );
        assert_eq!(
            retry_places(&pairs, "joi2024ho_a"),
            vec![RetryPlace {
                contest: "joi2024ho".to_string(),
                index: "A".to_string(),
            }]
        );
        assert_eq!(
            retry_places(&pairs, "joisc2007_anagra"),
            vec![RetryPlace {
                contest: "joisc2007".to_string(),
                index: "anagram".to_string(),
            }]
        );
    }

    #[test]
    fn builds_retry_info_from_saved_data_only() {
        let dir = temp_dir("retry");
        // 保存がないときは、場所・diff・AC 状況なしで、問題 ID だけを返す。ファイルは作らない
        let view = retry_view(&dir, &["abc990_b".to_string()]);
        assert_eq!(
            view,
            RetryView {
                problems: vec![RetryInfo {
                    problem: "abc990_b".to_string(),
                    places: vec![],
                    difficulty: None,
                    status: None,
                }],
                has_places: false,
                has_status: false,
            }
        );
        assert!(!dir.join(DIR).exists());

        let data = dir.join(DIR);
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(
            data.join("contest-problem.json"),
            r#"[
                {"contest_id": "arc980", "problem_id": "arc980_a", "problem_index": "C"},
                {"contest_id": "abc990", "problem_id": "arc980_a", "problem_index": "C"},
                {"contest_id": "fakedt_99", "problem_id": "arc980_a", "problem_index": "A"},
                {"contest_id": "abc990", "problem_id": "abc990_b", "problem_index": "B"},
                {"contest_id": "fakeyo_2", "problem_id": "fakeyo_1_a", "problem_index": "A"},
                {"contest_id": "fakeyo_1", "problem_id": "fakeyo_1_a", "problem_index": "A"}
            ]"#,
        )
        .unwrap();
        std::fs::write(
            data.join("problem-models.json"),
            r#"{"abc990_b": {"difficulty": 1234, "is_experimental": true}}"#,
        )
        .unwrap();
        std::fs::write(
            data.join(SUBMISSIONS_FILE),
            r#"{"user": "fake_user", "fromSecond": 0, "readAt": 0, "problems": {"arc980_a": "ac", "abc990_b": "tried"}}"#,
        )
        .unwrap();
        let place = |contest: &str, index: &str| RetryPlace {
            contest: contest.to_string(),
            index: index.to_string(),
        };
        let view = retry_view(
            &dir,
            &[
                "arc980_a".to_string(),
                "fakeyo_1_a".to_string(),
                "abc990_b".to_string(),
                "../x".to_string(),
                "abc990_b".to_string(),
                "abc989_z".to_string(),
            ],
        );
        assert!(view.has_places);
        assert!(view.has_status);
        assert_eq!(
            view.problems,
            vec![
                RetryInfo {
                    problem: "abc989_z".to_string(),
                    places: vec![],
                    difficulty: None,
                    status: None,
                },
                RetryInfo {
                    problem: "abc990_b".to_string(),
                    places: vec![place("abc990", "B")],
                    difficulty: Some(Difficulty {
                        value: 1234,
                        experimental: true,
                    }),
                    status: Some(Status::Tried),
                },
                RetryInfo {
                    problem: "arc980_a".to_string(),
                    places: vec![place("abc990", "C"), place("arc980", "C")],
                    difficulty: None,
                    status: Some(Status::Ac),
                },
                RetryInfo {
                    problem: "fakeyo_1_a".to_string(),
                    places: vec![place("fakeyo_1", "A")],
                    difficulty: None,
                    status: None,
                },
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
