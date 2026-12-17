// 問題ページの取得・読み取り・保存（Phase 3a 作業 1。D-110〜D-112）
//
// - 公開されている問題ページ（ログインなし）を、macOS の curl コマンドで取得する（P3a-02。依存を増やさない）。
//   開催中のコンテストの問題は、ログインしていないと 404 になるので、そのときだけ、ログインしていればセッションを付けて読み直す（D-149）
// - 取得は利用者の操作のときだけ。続けて取得するときは 1 秒以上あける（D-111）
// - 取得したものはアプリのフォルダに保存し、2 回目からは保存したものを使う（D-111・D-112）
// - 問題名・制限・問題文（日本語）・サンプルを、ページの作り（docs/phase3a/01-pre-start-research.md §2）から読み取る。
//   読み取れなければ理由を返し、画面は公式ページを開く手段を示す（D-110）
//
// 問題文の HTML の無害化は作業 2（D-113）で行う。ここでは取り出すだけ

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
#[cfg(any(not(windows), test))]
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use dom_query::{Document, NodeRef, Selection};
use serde::{Deserialize, Serialize};

use crate::session::Client;
use crate::session::NOT_LOGGED_IN;
use crate::storage;

// 続けて取得するときの間隔（D-111）
const MIN_INTERVAL: Duration = Duration::from_secs(1);
// 1 回の取得の時間の上限と、大きさの上限（問題ページは数十 KB ほど。推測）
const FETCH_TIMEOUT_SECS: &str = "20";
const MAX_PAGE_BYTES: &str = "5000000";

// 問題の ID（例：コンテスト abc430、問題 abc430_a）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemId {
    pub contest: String,
    pub task: String,
}

// コンテスト・問題の ID の形。URL やファイル名に使うので、英小文字・数字・`_`・`-` だけを許す（64 字まで）。
// 自力・解説の記録の問題 ID の確かめにも使う（Phase 33。F19 の 3）
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

impl ProblemId {
    // URL やファイル名に使うので、英小文字・数字・`_`・`-` だけを許す（valid_id）
    pub fn new(contest: &str, task: &str) -> Result<Self, String> {
        if !valid_id(contest) || !valid_id(task) {
            return Err("コンテスト・問題の ID が正しくありません".to_string());
        }
        Ok(ProblemId {
            contest: contest.to_string(),
            task: task.to_string(),
        })
    }

    // 公式の問題ページ（取得できないときに、利用者が開く先でもある）
    pub fn url(&self) -> String {
        format!(
            "https://atcoder.jp/contests/{}/tasks/{}",
            self.contest, self.task
        )
    }

    // その問題の解説の一覧のページ（Phase 25 作業 2。D-244）
    pub fn editorial_url(&self) -> String {
        format!("{}/editorial?lang=ja", self.url())
    }
}

// 読み取った問題
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub title: String,
    // 例：「2 sec」「1024 MiB」（ページの表記のまま）
    pub time_limit: String,
    pub memory_limit: String,
    // 問題文（日本語）の HTML。無害化の前（作業 2 で無害化する）
    pub statement_html: String,
    // サンプル（入力・期待出力）
    pub samples: Vec<Sample>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub input: String,
    pub output: String,
}

// 前回の取得の時刻（アプリ全体で 1 つ）
static LAST_FETCH: Mutex<Option<Instant>> = Mutex::new(None);

// 前回の取得から MIN_INTERVAL たつまで待つ（Phase 23：問題文の画像の取得〔images.rs〕も、この待ち合わせを使う）
pub(crate) fn wait_for_interval() {
    let mut last = LAST_FETCH
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(at) = *last {
        let since = at.elapsed();
        if since < MIN_INTERVAL {
            std::thread::sleep(MIN_INTERVAL - since);
        }
    }
    *last = Some(Instant::now());
}

// ログインなしで読んだときの失敗
#[derive(Debug, PartialEq, Eq)]
enum FetchError {
    // 404（開催中のコンテストの問題は、ログインしていないとこうなる。2026-10-24 に ABC481 の開催中に確かめた）
    NotFound,
    Other(String),
}

// curl の --fail の失敗のうち、404 か。macOS の curl は、このとき終了コード 56 で
// 「curl: (56) The requested URL returned error: 404」を出す（2026-10-24 に確かめた）ので、終了コードではなく文で見る
fn is_not_found(stderr: &str) -> bool {
    stderr.contains("returned error: 404")
}

const NOT_FOUND_LOGGED_OUT: &str = "ページが見つかりません（404）。開催中のコンテストの問題は、AtCoder にログインしていないと読めません。「提出結果」タブの「ログイン」からログインしてください";

// 公開されているページを取得する。ログインなしで 404 なら、ログインしているときだけセッションを付けてもう 1 回読む（D-149）
fn fetch(url: &str) -> Result<String, String> {
    with_session_fallback(url, fetch_public(url), &Client::app())
}

fn with_session_fallback(
    url: &str,
    first: Result<String, FetchError>,
    client: &Client,
) -> Result<String, String> {
    match first {
        Ok(body) => Ok(body),
        Err(FetchError::Other(error)) => Err(error),
        Err(FetchError::NotFound) => {
            if !client.keychain().exists()? {
                return Err(NOT_FOUND_LOGGED_OUT.to_string());
            }
            wait_for_interval();
            let reply = client.request(url, &[]).map_err(|error| {
                if error == NOT_LOGGED_IN {
                    // ログインが切れていた（Keychain の値は消えている）
                    NOT_FOUND_LOGGED_OUT.to_string()
                } else {
                    format!("ページを取得できません：{error}")
                }
            })?;
            if reply.status == 200 {
                Ok(reply.body)
            } else {
                Err(format!(
                    "ページを取得できません（ログインして読んでも HTTP {}）",
                    reply.status
                ))
            }
        }
    }
}

// 公開されているページを、ログインなしで curl で取得する。https だけを許し、リダイレクトの先も https に限る
fn fetch_public(url: &str) -> Result<String, FetchError> {
    wait_for_interval();
    #[cfg(not(windows))]
    let mut curl = Command::new("/usr/bin/curl");
    // Windows（段階 2 S11）：%SystemRoot%\System32\curl.exe（PATH は探さない）。CREATE_NO_WINDOW を付ける（process::command）。
    // 段階 3 T10：手元の .curlrc を読まないように、最初の引数に --disable が付いた Command を使う
    #[cfg(windows)]
    let mut curl = crate::session::windows_curl_command().map_err(FetchError::Other)?;
    let output = curl
        .args([
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            FETCH_TIMEOUT_SECS,
            "--max-filesize",
            MAX_PAGE_BYTES,
            url,
        ])
        .output()
        .map_err(|error| FetchError::Other(format!("curl を起動できません：{error}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if is_not_found(&stderr) {
            return Err(FetchError::NotFound);
        }
        // 問題の一覧のページにも使うので、「問題ページ」とは書かない
        return Err(FetchError::Other(crate::session::curl_failure(
            "AtCoder のページを取得できません",
            output.status.code(),
            &stderr,
        )));
    }
    String::from_utf8(output.stdout)
        .map_err(|_| FetchError::Other("問題ページを読めません（UTF-8 ではない）".to_string()))
}

// 空白をまとめて前後を切る
fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// 問題文の区画（Phase 32。D-256・F17 の 2）。root の中の h3 ごとに、親から上へたどり、その h3 だけを含む、
// いちばん近い祖先の要素を区画とする。root そのものまでは上がらず、見つからない h3（h3 が 2 つ以上入った要素に
// 先に当たったもの）は使わない。見出しは h3 の文字の空白をまとめたもの。並びは文書の順。
// 古い ABC（ABC001〜041 など）の 3 通りの作り（div.part > h3＋section・div.part > section > h3・section > h3）と、
// 今の作り（div.part > section > h3）を同じに扱う。画面の src/panels/sections.ts も同じ決め方
pub(crate) fn sections<'a>(root: &NodeRef<'a>) -> Vec<(String, NodeRef<'a>)> {
    let headings = |node: &NodeRef| node.descendants_it().filter(|n| n.has_name("h3")).count();
    let mut found = Vec::new();
    for heading in root.descendants_it().filter(|n| n.has_name("h3")) {
        let mut current = heading.parent();
        while let Some(node) = current {
            if node.id == root.id || headings(&node) != 1 {
                break;
            }
            if node.is_element() {
                found.push((squash(heading.text().as_ref()), node));
                break;
            }
            current = node.parent();
        }
    }
    found
}

// 読み直した問題文の断片（body の中）の区画
pub(crate) fn fragment_sections(document: &Document) -> Vec<(String, NodeRef<'_>)> {
    match document.select("body").nodes().first() {
        Some(body) => sections(body),
        None => Vec::new(),
    }
}

// 問題ページの HTML から問題を読み取る（ページの作りは 01 §2）
pub fn parse_problem(html: &str) -> Result<Problem, String> {
    let document = Document::from(html);
    parse_in(&Selection::from(document.root()))
}

// root の中（子孫）だけから問題を読み取る（Phase 38。D-262。parse_problem から分けた）。
// 印刷用のページには、問題名・制限の行・#task-statement が問題の数だけあるので、文書全体を探さず、
// 渡された区画の中だけを探す（F24 の足す条件 a）。問題ページでは root に文書全体を渡す
fn parse_in(root: &Selection) -> Result<Problem, String> {
    // 問題名：span.h2 の、リンク（「解説」）を除いた文字
    let heading = root.select("span.h2");
    if !heading.exists() {
        return Err("問題名が見つかりません（ページの作りが変わった可能性があります）".to_string());
    }
    let link_text = heading.select("a").text().to_string();
    let title = squash(heading.text().as_ref().replacen(&link_text, "", 1).as_str());

    // 制限：「実行時間制限: 2 sec / メモリ制限: 1024 MiB」の 1 行。
    // 英語の画面では「Time Limit: 2 sec / Memory Limit: 1024 MiB」になる
    let limits = root
        .select("p")
        .iter()
        .map(|p| squash(p.text().as_ref()))
        .find(|text| text.starts_with("実行時間制限:") || text.starts_with("Time Limit:"))
        .ok_or_else(|| {
            "実行時間制限が見つかりません（ページの作りが変わった可能性があります）".to_string()
        })?;
    let (time_part, memory_part) = limits
        .split_once(" / ")
        .ok_or_else(|| "制限の行を読めません".to_string())?;
    let value = |part: &str| {
        part.split_once(':')
            .map(|(_, value)| value.trim().to_string())
            .unwrap_or_default()
    };
    let time_limit = value(time_part);
    let memory_limit = value(memory_part);

    // 問題文（日本語）。lang-ja がなければ（古い ABC など。Phase 32。D-256）、最初の #task-statement
    // （入れ子のときは外側。内側はその中に入るので、問題文は 1 回だけになる）
    let lang_ja = root.select("#task-statement .lang-ja");
    let statement = if lang_ja.exists() {
        lang_ja
    } else {
        root.select("#task-statement").first()
    };
    if !statement.exists() {
        return Err(
            "問題文（日本語）が見つかりません（ページの作りが変わった可能性があります）"
                .to_string(),
        );
    }
    let statement_html = statement.inner_html().to_string();

    // サンプル：見出し（h3）が「入力例 N」「出力例 N」の区画の、最初の pre。番号で入力と出力を組にする。
    // 取得したページの pre には id がない（ブラウザで開いたあとの pre-sample0… の id は、ページのスクリプトが付けたものと推測。
    // 2026-10-25 に、保存した問題で確かめた）ので、id では探さない
    let mut inputs: BTreeMap<u32, String> = BTreeMap::new();
    let mut outputs: BTreeMap<u32, String> = BTreeMap::new();
    // 区画は sections で見分ける（Phase 32。D-256）
    let regions = statement.nodes().iter().flat_map(sections);
    for (heading, section) in regions {
        let section = Selection::from(section);
        let (found, rest) = if let Some(rest) = heading.strip_prefix("入力例") {
            (&mut inputs, rest)
        } else if let Some(rest) = heading.strip_prefix("出力例") {
            (&mut outputs, rest)
        } else {
            continue;
        };
        let Ok(number) = rest.trim().parse::<u32>() else {
            continue;
        };
        let pre = section.select("pre").first();
        if !pre.exists() {
            return Err(format!("「{heading}」の中身が見つかりません"));
        }
        found
            .entry(number)
            .or_insert_with(|| pre.text().to_string());
    }
    if !inputs.keys().eq(outputs.keys()) {
        return Err("サンプルの入力と出力の数が合いません".to_string());
    }
    let with_newline = |text: &str| {
        let mut text = text.replace("\r\n", "\n");
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text
    };
    let samples = inputs
        .values()
        .zip(outputs.values())
        .map(|(input, output)| Sample {
            input: with_newline(input),
            output: with_newline(output),
        })
        .collect();

    Ok(Problem {
        title,
        time_limit,
        memory_limit,
        statement_html,
        samples,
    })
}

// 出力の誤差の範囲（Phase 9 作業 1。D-161）。abs・rel は、問題文が絶対誤差・相対誤差のどちらを書いているか
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tolerance {
    pub abs: bool,
    pub rel: bool,
    // 10^{-k} の k
    pub exponent: u32,
}

// 問題文（日本語）の「出力」の区画に「誤差」と 10^{-k} があれば、その範囲。読めなければ None。
// 「絶対誤差」「相対誤差」のどちらも書いていなければ、両方とする【推測】
pub fn output_tolerance(statement_html: &str) -> Option<Tolerance> {
    let document = Document::from(statement_html);
    // 区画は sections で見分ける（Phase 32。D-256）
    let (_, section) = fragment_sections(&document)
        .into_iter()
        .find(|(heading, _)| heading == "出力")?;
    let text = squash(section.text().as_ref());
    if !text.contains("誤差") {
        return None;
    }
    let exponent = power_of_ten(&text)?;
    let (abs, rel) = (text.contains("絶対誤差"), text.contains("相対誤差"));
    let (abs, rel) = if abs || rel { (abs, rel) } else { (true, true) };
    Some(Tolerance { abs, rel, exponent })
}

// 答えが複数ありうる問題か（Phase 10 作業 5。D-168）。問題文（日本語）に「どれを出力しても」「いずれか 1 つを出力」
// 「出力しても正解（正答）」などの書き方があれば true。空白を除いてから探す【推測】書き方が違う問題は読めない
pub fn multiple_answers(statement_html: &str) -> bool {
    const PHRASES: [&str; 6] = [
        "どれを出力しても",
        "いずれを出力しても",
        "いずれか1つを出力",
        "いずれか一つを出力",
        "出力しても正解",
        "出力しても正答",
    ];
    let text: String = Document::from(statement_html)
        .select("body")
        .text()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    PHRASES.iter().any(|phrase| text.contains(phrase))
}

// 「10^{-6}」「10^{−6}」（U+2212）「10^-6」の 6。最初に読めたもの
fn power_of_ten(text: &str) -> Option<u32> {
    let mut rest = text;
    while let Some(index) = rest.find("10^") {
        rest = &rest[index + 3..];
        let after = rest.strip_prefix('{').unwrap_or(rest).trim_start();
        let Some(after) = after
            .strip_prefix('-')
            .or_else(|| after.strip_prefix('−'))
            .map(str::trim_start)
        else {
            continue;
        };
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(exponent) = digits.parse::<u32>()
            && (1..=18).contains(&exponent)
        {
            return Some(exponent);
        }
    }
    None
}

// 保存先：アプリのフォルダの problems/<コンテスト>/<問題>.json（D-112）
fn cache_path(app_dir: &Path, id: &ProblemId) -> PathBuf {
    app_dir
        .join("problems")
        .join(&id.contest)
        .join(format!("{}.json", id.task))
}

// 問題を返す。保存してあればそれを使い、refresh が true（「再取得」）か保存がなければ取得する（D-111）
pub fn load_problem(app_dir: &Path, id: &ProblemId, refresh: bool) -> Result<Problem, String> {
    let path = cache_path(app_dir, id);
    if !refresh
        && let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(problem) = serde_json::from_str::<Problem>(&text)
    {
        return Ok(problem);
    }
    // 画面の言語を日本語にして取得する（指定しないと英語の画面になり、制限の行が「Time Limit:」になる。推測）
    let problem = parse_problem(&fetch(&format!("{}?lang=ja", id.url()))?)?;
    save_problem(app_dir, id, &problem)?;
    Ok(problem)
}

// 問題を保存する（D-112。「コンテストを作る」で印刷用のページから読んだものも同じ形で保存する。Phase 38）
fn save_problem(app_dir: &Path, id: &ProblemId, problem: &Problem) -> Result<(), String> {
    let json =
        serde_json::to_vec_pretty(problem).map_err(|_| "問題を保存できません".to_string())?;
    storage::write_atomic(&cache_path(app_dir, id), &json)
}

// 保存してあるか。load_problem と同じく、保存のファイルが読めて、問題として読めるもの（F24 の 8。
// 壊れた保存は「保存していない」とする）
fn is_saved(app_dir: &Path, id: &ProblemId) -> bool {
    std::fs::read_to_string(cache_path(app_dir, id))
        .ok()
        .is_some_and(|text| serde_json::from_str::<Problem>(&text).is_ok())
}

// 保存してある問題だけを返す（取得しない。Phase 15 の input! を作るときに使う。D-194）
pub fn load_saved(app_dir: &Path, id: &ProblemId) -> Result<Problem, String> {
    let text = std::fs::read_to_string(cache_path(app_dir, id)).map_err(|_| {
        "問題がまだ読み込まれていません。問題文を表示してから作ってください".to_string()
    })?;
    serde_json::from_str(&text)
        .map_err(|_| "保存してある問題を読めません。「再取得」を押してください".to_string())
}

// サンプルを保存した結果（D-112）
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct SavedSamples {
    // 新しく書いたファイル
    pub written: Vec<String>,
    // すでに同じ内容だったファイル
    pub unchanged: Vec<String>,
    // 内容が違うので書かなかったファイル（上書きしない）
    pub skipped: Vec<String>,
    // 問題のサンプルの数より大きい番号の sample-N（「再取得」でサンプルが減ったときなど）。消さずに知らせる
    // （Phase 10 作業 12。利用者が中身を変えているかもしれないので）
    pub leftover: Vec<String>,
}

// サンプルをフォルダに sample-N.in・sample-N.out として書く（N は 1 から）。
// すでにあるファイルは上書きしない。同じ内容なら unchanged、違えば skipped に入れる
pub fn save_samples(folder: &Path, samples: &[Sample]) -> Result<SavedSamples, String> {
    std::fs::create_dir_all(folder)
        .map_err(|_| "テストケースのフォルダを作れません".to_string())?;
    let mut saved = SavedSamples::default();
    for (index, sample) in samples.iter().enumerate() {
        for (extension, content) in [("in", &sample.input), ("out", &sample.output)] {
            let name = format!("sample-{}.{extension}", index + 1);
            let path = folder.join(&name);
            match std::fs::read(&path) {
                Ok(existing) if existing == content.as_bytes() => saved.unchanged.push(name),
                Ok(_) => saved.skipped.push(name),
                Err(_) => {
                    // 「なければ作る」を 1 回の操作で行う（確かめてから書くまでの間に作られても上書きしない）
                    let mut file = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&path)
                        .map_err(|_| format!("{name} を書けません"))?;
                    std::io::Write::write_all(&mut file, content.as_bytes())
                        .map_err(|_| format!("{name} を書けません"))?;
                    saved.written.push(name);
                }
            }
        }
    }
    let mut leftover: Vec<(usize, String)> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let stem = name
                        .strip_suffix(".in")
                        .or_else(|| name.strip_suffix(".out"))?;
                    let number: usize = stem.strip_prefix("sample-")?.parse().ok()?;
                    (number > samples.len()).then_some((number, name))
                })
                .collect()
        })
        .unwrap_or_default();
    leftover.sort();
    saved.leftover = leftover.into_iter().map(|(_, name)| name).collect();
    Ok(saved)
}

// 貼り付けて足すテストケースの、1 つの欄の大きさの上限（改行を直す前の UTF-8 のバイト数。Phase 25 作業 1。D-243）
pub const CASE_TEXT_LIMIT: usize = 4 * 1024 * 1024;

// テストケースを足した結果（D-243）
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddedCase {
    // 足したケースの名前（sample-N）
    pub name: String,
    // 期待出力（.out）を作ったか。期待出力が空なら作らない（目視確認のケース）
    pub has_expected: bool,
}

// 貼り付けた入力と期待出力を、フォルダに sample-N.in・sample-N.out として足す（D-243）。
// N は、フォルダの sample-N.in・sample-N.out のいちばん大きい番号の次（間は詰めない。random-N などは数えない）。
// フォルダがなければ作る。入力は空にできない。期待出力が空なら .out は作らない（目視確認のケース）。
// 1 つの欄は、改行を直す前のバイト数で CASE_TEXT_LIMIT まで。すでにあるファイルは上書きしない。足しただけでは実行しない
pub fn add_case(folder: &Path, input: &str, expected: &str) -> Result<AddedCase, String> {
    if input.is_empty() {
        return Err("入力が空です。入力を貼り付けてください".to_string());
    }
    for (label, text) in [("入力", input), ("期待出力", expected)] {
        if text.len() > CASE_TEXT_LIMIT {
            return Err(format!("{label}が 4 MiB（4,194,304 バイト）を超えています"));
        }
    }
    std::fs::create_dir_all(folder)
        .map_err(|_| "テストケースのフォルダを作れません".to_string())?;
    let name = format!("sample-{}", next_sample_number(folder)?);
    let input_path = folder.join(format!("{name}.in"));
    write_new_case_file(&input_path, &case_text(input))?;
    let has_expected = !expected.is_empty();
    if has_expected
        && let Err(error) =
            write_new_case_file(&folder.join(format!("{name}.out")), &case_text(expected))
    {
        // 期待出力を書けなければ、いま書いた入力も残さない（半分だけのケースを残さないため）
        let _ = std::fs::remove_file(&input_path);
        return Err(error);
    }
    Ok(AddedCase { name, has_expected })
}

// 貼り付けた文を、ファイルに書く形にする。\r\n だけを \n にし（\r だけのものは残す。決めたこと F3 の 2）、
// 最後に改行がなければ 1 つ足す。OS に依らない（compare::crlf_to_lf は Windows だけなので使わない）
fn case_text(text: &str) -> String {
    let mut text = text.replace("\r\n", "\n");
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

// 次に足す sample-N の N（.in と .out の両方を数える。決めたこと F3 の 1）
fn next_sample_number(folder: &Path) -> Result<usize, String> {
    let largest = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let stem = name
                        .strip_suffix(".in")
                        .or_else(|| name.strip_suffix(".out"))?;
                    let digits = stem.strip_prefix("sample-")?;
                    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    digits.parse::<usize>().ok()
                })
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    largest
        .checked_add(1)
        .ok_or_else(|| "足すケースの番号を決められません".to_string())
}

// 新しいファイルとして書く。「なければ作る」を 1 回の操作で行い、すでにあれば書かない（上書きしない）
fn write_new_case_file(path: &Path, content: &str) -> Result<(), String> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                format!("{name} がすでにあるので書きません（上書きしません）")
            } else {
                format!("{name} を書けません")
            }
        })?;
    std::io::Write::write_all(&mut file, content.as_bytes())
        .map_err(|_| format!("{name} を書けません"))
}

// コンテストの問題の一覧の 1 行（選択欄に出す。D-117）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskEntry {
    // 問題 ID（例：abc475_a）
    pub task: String,
    // 例：「A」
    pub label: String,
    // 例：「mnclr」
    pub title: String,
}

// コンテストの問題の一覧のページ（`/contests/<ID>/tasks`）から、問題を読み取る。
// 表の各行の 1 列目のリンク（`/contests/<ID>/tasks/<問題 ID>`）と 2 列目の問題名を使う
pub fn parse_task_list(html: &str, contest: &str) -> Result<Vec<TaskEntry>, String> {
    let document = Document::from(html);
    let prefix = format!("/contests/{contest}/tasks/");
    let tasks: Vec<TaskEntry> = document
        .select("table tbody tr")
        .iter()
        .filter_map(|row| {
            let cells = row.select("td");
            let first = cells.first();
            let href = first.select("a").attr("href")?;
            let task = href.strip_prefix(prefix.as_str())?.to_string();
            ProblemId::new(contest, &task).ok()?;
            let title = row.select("td:nth-child(2)").text();
            Some(TaskEntry {
                task,
                label: squash(first.text().as_ref()),
                title: squash(title.as_ref()),
            })
        })
        .collect();
    if tasks.is_empty() {
        return Err(
            "問題の一覧が見つかりません（コンテスト ID を確かめてください。ページの作りが変わった可能性もあります）"
                .to_string(),
        );
    }
    Ok(tasks)
}

// 保存した問題の一覧の場所（contest は形を確かめてから渡す）
fn task_list_path(app_dir: &Path, contest: &str) -> PathBuf {
    app_dir.join("task-lists").join(format!("{contest}.json"))
}

// 実行の対象のパッケージ（作業領域のルートからの相対パス。例：joi2027yo1b/joi2027_yo1b_a）から問題を決める（D-155）。
// フォルダ名を問題 ID とし、コンテスト ID は次の順で決める。決まらなければ None（選択欄で選ぶ。D-117）
// 1. 親のフォルダ名のコンテストの、保存した問題の一覧に、その問題 ID があれば親のフォルダ名
//    （「コンテストを作る」「この問題を作る」で作ったもの。JOI の joi2027yo1b/joi2027_yo1b_a、ABC042 の abc042/arc058_a など）
// 2. 最後の `_` より前と親のフォルダ名を、`_`・`-` を除いて比べて同じなら親のフォルダ名（一覧を消したとき）
// 3. 最後の `_` より前（今までの決まり。problems/abc001_a → abc001）
pub fn package_problem(app_dir: &Path, package: &str) -> Option<ProblemId> {
    let mut parts = package.rsplit('/');
    let name = parts.next()?;
    let index = name.rfind('_');
    if let Some(parent) = parts.next()
        && let Ok(id) = ProblemId::new(parent, name)
    {
        let listed = std::fs::read_to_string(task_list_path(app_dir, parent))
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<TaskEntry>>(&text).ok())
            .is_some_and(|tasks| tasks.iter().any(|entry| entry.task == name));
        let squash = |text: &str| text.replace(['_', '-'], "");
        let same_name =
            index.is_some_and(|index| index > 0 && squash(&name[..index]) == squash(parent));
        if listed || same_name {
            return Some(id);
        }
    }
    let index = index.filter(|&index| index > 0 && index + 1 < name.len())?;
    ProblemId::new(&name[..index], name).ok()
}

// コンテストの問題の一覧を返す。保存してあればそれを使い、refresh のときか保存がなければ取得する（D-111・D-117）。
// 保存先はアプリのフォルダの task-lists/<コンテスト>.json
pub fn load_task_list(
    app_dir: &Path,
    contest: &str,
    refresh: bool,
) -> Result<Vec<TaskEntry>, String> {
    // ID の形を確かめる（問題 ID の部分は仮のもの）
    ProblemId::new(contest, "x")?;
    let path = task_list_path(app_dir, contest);
    if !refresh
        && let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(tasks) = serde_json::from_str::<Vec<TaskEntry>>(&text)
    {
        return Ok(tasks);
    }
    let url = format!("https://atcoder.jp/contests/{contest}/tasks?lang=ja");
    let tasks = parse_task_list(&fetch(&url)?, contest)?;
    let json =
        serde_json::to_vec_pretty(&tasks).map_err(|_| "問題の一覧を保存できません".to_string())?;
    storage::write_atomic(&path, &json)?;
    Ok(tasks)
}

// ---- 印刷用のページでまとめて読む（Phase 38。元の版の D-262。docs/windows-features-plan.md 21 章・F24） ----
//
// 「コンテストを作る」で、保存していない問題が PREFETCH_MIN 問以上あれば、印刷用のページ（全問題が 1 ページに入ったもの）を
// 1 回読み、問題ごとの区画を問題ページと同じ読み取り（parse_in）で読んで、保存していない問題だけを保存する。
// 取り出せなかった問題は、このあと今までどおり 1 問ずつ問題ページを読む。取得の間隔（MIN_INTERVAL）・上限は変えない

// 印刷用のページで読むのは、保存していない問題がこの数以上のとき（1 問なら問題ページを読むのと回数が同じ）
const PREFETCH_MIN: usize = 2;

// 印刷用のページの URL（contest は形を確かめてから渡す）
fn print_url(contest: &str) -> String {
    format!("https://atcoder.jp/contests/{contest}/tasks_print?lang=ja")
}

// 印刷用のページから、記号（例：「A」）ごとの問題を読み取る。使えるものだけを返す。
// 区画は span.h2 の親（D-262）。その中を parse_in で読む（区画の外は探さない）。次のものは使わない：
// 見出しの頭が「<記号> - 」でないもの・読めない区画・span.h2 が 2 つ以上入る区画（F24 の 6）・ページに同じ記号が 2 つ以上あるもの
pub fn parse_print_page(html: &str) -> BTreeMap<String, Problem> {
    let document = Document::from(html);
    // 記号ごとの結果（使えないものは None）
    let mut found: BTreeMap<String, Option<Problem>> = BTreeMap::new();
    for heading in document.select("span.h2").nodes() {
        let text = squash(heading.text().as_ref());
        let Some((label, _)) = text.split_once(" - ") else {
            continue;
        };
        let label = label.trim();
        if label.is_empty() {
            continue;
        }
        let problem = heading
            .parent()
            .filter(|region| region.is_element())
            .map(Selection::from)
            .filter(|region| region.select("span.h2").length() == 1)
            .and_then(|region| parse_in(&region).ok());
        found
            .entry(label.to_string())
            // 同じ記号の 2 つ目からは、どちらも使わない
            .and_modify(|first| *first = None)
            .or_insert(problem);
    }
    found
        .into_iter()
        .filter_map(|(label, problem)| problem.map(|problem| (label, problem)))
        .collect()
}

// 保存していない問題が PREFETCH_MIN 問以上あれば、印刷用のページを 1 回読んで保存する。保存した問題の数を返す。
// 読めなくてもエラーにしない（その問題は 1 問ずつ読む）
pub fn prefetch_contest(app_dir: &Path, contest: &str, tasks: &[TaskEntry]) -> usize {
    prefetch_with(app_dir, contest, tasks, &fetch)
}

// prefetch_contest の中身。テストでは取得を差し替える
fn prefetch_with(
    app_dir: &Path,
    contest: &str,
    tasks: &[TaskEntry],
    fetch: &dyn Fn(&str) -> Result<String, String>,
) -> usize {
    // ID の形を確かめる（問題 ID の部分は仮のもの）。URL に使うので、違えば読まない
    if ProblemId::new(contest, "x").is_err() {
        return 0;
    }
    // 保存していない問題（ID の形が違うものは除く）
    let unsaved: Vec<(&TaskEntry, ProblemId)> = tasks
        .iter()
        .filter_map(|entry| {
            ProblemId::new(contest, &entry.task)
                .ok()
                .map(|id| (entry, id))
        })
        .filter(|(_, id)| !is_saved(app_dir, id))
        .collect();
    if unsaved.len() < PREFETCH_MIN {
        return 0;
    }
    // 読めなければ何もしない（1 問ずつ読む）。ログインなしで 404 なら、ログインしていればセッションで読み直す（fetch）
    let Ok(html) = fetch(&print_url(contest)) else {
        return 0;
    };
    let found = parse_print_page(&html);
    // 一覧に同じ記号が 2 つ以上ある問題は使わない
    let mut labels: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in tasks {
        *labels.entry(entry.label.as_str()).or_default() += 1;
    }
    unsaved
        .iter()
        .filter(|(entry, _)| labels.get(entry.label.as_str()) == Some(&1))
        .filter_map(|(entry, id)| found.get(&entry.label).map(|problem| (id, problem)))
        .filter(|(id, problem)| save_problem(app_dir, id, problem).is_ok())
        .count()
}

// 公式の問題ページを既定のブラウザで開く（D-110 の代替手段）。
// URL は ID を確かめてから IDE が組み立てたもの
pub fn open_in_browser(id: &ProblemId) -> Result<(), String> {
    crate::open::url(&id.url())
}

// その問題の解説の一覧を既定のブラウザで開く（Phase 25 作業 2。D-244）。IDE は解説を読まない。
// URL は ID を確かめてから IDE が組み立てたもの（画面からは受け取らない）
pub fn open_editorial(id: &ProblemId) -> Result<(), String> {
    crate::open::url(&id.editorial_url())
}

// パッケージごとに選んだ問題（D-117）。アプリのフォルダの problem-choices.json。
// キーはパッケージのディレクトリの絶対パス
fn choices_path(app_dir: &Path) -> PathBuf {
    app_dir.join("problem-choices.json")
}

fn read_choices(app_dir: &Path) -> BTreeMap<String, ProblemId> {
    std::fs::read_to_string(choices_path(app_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn choice_for(app_dir: &Path, package_dir: &Path) -> Option<ProblemId> {
    read_choices(app_dir).remove(package_dir.to_string_lossy().as_ref())
}

pub fn set_choice(app_dir: &Path, package_dir: &Path, id: ProblemId) -> Result<(), String> {
    let mut choices = read_choices(app_dir);
    choices.insert(package_dir.to_string_lossy().into_owned(), id);
    let json = serde_json::to_vec_pretty(&choices)
        .map_err(|_| "選んだ問題を保存できません".to_string())?;
    storage::write_atomic(&choices_path(app_dir), &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{TestKeychain, serve_once};

    #[test]
    fn recognizes_curl_not_found() {
        assert!(is_not_found(
            "curl: (56) The requested URL returned error: 404"
        ));
        assert!(is_not_found(
            "curl: (22) The requested URL returned error: 404"
        ));
        assert!(!is_not_found(
            "curl: (56) The requested URL returned error: 403"
        ));
        assert!(!is_not_found(
            "curl: (6) Could not resolve host: atcoder.jp"
        ));
    }

    // 段階 2 S11：Windows の curl.exe（%SystemRoot%\System32\curl.exe）。テストの中で、本番とは別に場所を決める
    #[cfg(windows)]
    fn system_curl() -> std::path::PathBuf {
        std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\curl.exe")
    }

    #[cfg(windows)]
    #[test]
    fn fetches_with_windows_curl() {
        // 段階 2 S11：Windows でも curl を起動できる（今までは /usr/bin/curl を探して起動できなかった）。
        // つながらない場所（127.0.0.1 の 9 番）では、curl の「つながらない」（終了コード 7）の文になる
        let started = Instant::now();
        let refused = fetch_public("https://127.0.0.1:9/");
        eprintln!(
            "https://127.0.0.1:9/ の失敗まで {} ms（前の取得から 1 秒あける待ちを含みうる）",
            started.elapsed().as_millis()
        );
        let Err(FetchError::Other(message)) = refused else {
            panic!("{refused:?}");
        };
        assert!(!message.contains("起動できません"), "{message}");
        assert!(message.contains("つながりません"), "{message}");
        // http は使わない（--proto =https が curl.exe でも効く）
        let http = fetch_public("http://127.0.0.1:9/");
        let Err(FetchError::Other(message)) = http else {
            panic!("{http:?}");
        };
        assert!(!message.contains("起動できません"), "{message}");
        assert!(message.contains("http"), "{message}");
    }

    #[cfg(windows)]
    #[test]
    fn windows_curl_reports_404_in_the_same_words() {
        // 段階 2 S11（前提の確かめ）：curl.exe も、--fail で 404 のとき「returned error: 404」を出す（is_not_found で見分けられる）。
        // fetch_public は https だけなので、ここは curl.exe を直接、127.0.0.1 の小さなサーバーに向けて動かす。
        // あわせて、つながらない場所で curl.exe が失敗するまでの時間を測る
        let (url, server) =
            serve_once("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let output = Command::new(system_curl())
            .args(["--silent", "--show-error", "--fail", &url])
            .output()
            .unwrap();
        let _ = server.join();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert!(is_not_found(&stderr), "{stderr}");
        let started = Instant::now();
        let refused = Command::new(system_curl())
            .args(["--silent", "--show-error", "https://127.0.0.1:9/"])
            .output()
            .unwrap();
        eprintln!(
            "curl.exe が https://127.0.0.1:9/ で失敗するまで {} ms（終了コード {:?}）",
            started.elapsed().as_millis(),
            refused.status.code()
        );
        assert_eq!(refused.status.code(), Some(7));
    }

    // 段階 3 T7：Windows の 404 の文に「Keychain」を出さない。ログインしていないときも、切れていたときも、ログインを勧める同じ文にする
    #[cfg(windows)]
    #[test]
    fn tells_to_log_in_without_keychain_on_windows() {
        let keychain = TestKeychain::new("not-found-text");
        let client = keychain.client();
        // ログインしていない：送らない（127.0.0.1 の 9 番にも届かない）
        let result =
            with_session_fallback("http://127.0.0.1:9/", Err(FetchError::NotFound), &client);
        let Err(message) = result else {
            panic!("{result:?}");
        };
        assert!(message.contains("404"), "{message}");
        assert!(
            message.contains("「提出結果」タブの「ログイン」"),
            "{message}"
        );
        assert!(!message.contains("Keychain"), "{message}");
        assert!(!message.contains("まだログインできません"), "{message}");
        // ログインが切れていた：同じ文にして、切れた値を残さない
        keychain.0.save("expired-session").unwrap();
        let (url, server) = serve_once(
            "HTTP/1.1 302 Found\r\nLocation: /login\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(
            with_session_fallback(&url, Err(FetchError::NotFound), &client),
            Err(NOT_FOUND_LOGGED_OUT.to_string())
        );
        // 期待する文は接続しなくても同じになるので、接続がなければ止まらずに落ちるようにする
        let started = Instant::now();
        while !server.is_finished() {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "サーバーに接続がありませんでした"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        server.join().unwrap();
        assert!(!keychain.0.exists().unwrap());
    }

    #[test]
    fn reads_with_the_session_only_after_a_404_when_logged_in() {
        let keychain = TestKeychain::new("problem-fallback");
        let client = keychain.client();
        // 読めたもの・404 以外の失敗は、そのまま（セッションを使わない）
        assert_eq!(
            with_session_fallback("http://127.0.0.1:9/", Ok("page".to_string()), &client),
            Ok("page".to_string())
        );
        assert_eq!(
            with_session_fallback(
                "http://127.0.0.1:9/",
                Err(FetchError::Other("つながりません".to_string())),
                &client
            ),
            Err("つながりません".to_string())
        );
        // ログインしていなければ、送らずにログインを勧める
        let not_found =
            with_session_fallback("http://127.0.0.1:9/", Err(FetchError::NotFound), &client);
        assert_eq!(not_found, Err(NOT_FOUND_LOGGED_OUT.to_string()));
        // ログインしていれば、セッションを付けてもう 1 回読む
        keychain.0.save("session-value").unwrap();
        let (url, server) = serve_once(
            "HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\ntask page",
        );
        assert_eq!(
            with_session_fallback(&url, Err(FetchError::NotFound), &client),
            Ok("task page".to_string())
        );
        assert!(
            server
                .join()
                .unwrap()
                .contains("Cookie: REVEL_SESSION=session-value")
        );
        // ログインしても読めなければ、その状態を出す
        let (url, server) =
            serve_once("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        assert!(
            with_session_fallback(&url, Err(FetchError::NotFound), &client)
                .unwrap_err()
                .contains("HTTP 404")
        );
        server.join().unwrap();
    }

    // 問題ページの作りをまねた小さな例（01 §2 の観察と、2026-10-25 に保存した問題の HTML による。実際のページはテストで取得しない）。
    // 取得したページの pre には id がない。「入力」の区画の pre（入力の形式）と、出力例の説明の中の pre は、サンプルではない
    const PAGE: &str = r#"<html><body>
<span class="h2">
    A - Happy Birthday!
    <a class="btn btn-default btn-sm" href="/contests/abc100/tasks/abc100_a/editorial">解説</a>
</span>
<p>実行時間制限: 2 sec / メモリ制限: 1024 MiB</p>
<div id="task-statement"><span class="lang">
<span class="lang-ja">
<p>配点 : <var>100</var> 点</p>
<div class="part"><section><h3>問題文</h3><p><var>A</var> 個と <var>B</var> 個</p></section></div>
<div class="io-style">
<div class="part"><section><h3>入力</h3><p>入力は以下の形式で与えられる。</p><pre><var>A</var> <var>B</var>
</pre></section></div>
</div>
<hr>
<div class="part">
<section>
<h3>入力例 1</h3><pre>5 4
</pre>
</section>
</div>
<div class="part"><section><h3>出力例 1</h3><pre>Yay!
</pre><p>説明の中の例：</p><pre>not a sample</pre></section></div>
<div class="part"><section><h3>入力例 2</h3><pre>8 8</pre></section></div>
<div class="part"><section><h3>出力例 2</h3><pre>Yay!</pre></section></div>
</span>
<span class="lang-en"><p>Score : <var>100</var> points</p>
<div class="part"><section><h3>Sample Input 1</h3><pre>5 4</pre></section></div></span>
</span></div>
</body></html>"#;

    #[test]
    fn parses_title_limits_statement_and_samples() {
        let problem = parse_problem(PAGE).unwrap();
        assert_eq!(problem.title, "A - Happy Birthday!");
        assert_eq!(problem.time_limit, "2 sec");
        assert_eq!(problem.memory_limit, "1024 MiB");
        assert!(problem.statement_html.contains("問題文"));
        assert!(problem.statement_html.contains("<var>A</var>"));
        // 英語の問題文は含めない
        assert!(!problem.statement_html.contains("Score"));
        assert_eq!(
            problem.samples,
            vec![
                Sample {
                    input: "5 4\n".to_string(),
                    output: "Yay!\n".to_string()
                },
                Sample {
                    input: "8 8\n".to_string(),
                    output: "Yay!\n".to_string()
                },
            ]
        );
    }

    #[test]
    fn reads_limits_on_english_page() {
        let english = PAGE.replace(
            "実行時間制限: 2 sec / メモリ制限: 1024 MiB",
            "Time Limit: 2 sec / Memory Limit: 1024 MiB",
        );
        let problem = parse_problem(&english).unwrap();
        assert_eq!(problem.time_limit, "2 sec");
        assert_eq!(problem.memory_limit, "1024 MiB");
    }

    #[test]
    fn reports_pages_with_other_structure() {
        assert!(parse_problem("<html><body><p>404 Not Found</p></body></html>").is_err());
        let without_statement = PAGE.replace("task-statement", "other");
        assert!(parse_problem(&without_statement).is_err());
        let odd_samples = PAGE.replace(
            r#"<div class="part"><section><h3>出力例 2</h3><pre>Yay!</pre></section></div>"#,
            "",
        );
        assert!(parse_problem(&odd_samples).is_err());
        let empty_sample = PAGE.replace("<h3>入力例 2</h3><pre>8 8</pre>", "<h3>入力例 2</h3>");
        // 中身のない区画は、その見出しを理由に出す
        assert!(
            parse_problem(&empty_sample)
                .unwrap_err()
                .contains("「入力例 2」")
        );
    }

    // 古い ABC の問題ページ（Phase 32。D-256）。lang-ja がなく、見出しの置き方が 3 通りある。
    // 作りは D-256 の説明（div.part > h3＋section・#task-statement の入れ子と div.part > section > h3・section > h3）から、
    // 偽の問題名・偽の中身で作った（実際のページは読んでいない。AtCoder の文は写していない）。
    // 画面のテスト（tests/sections.test.ts）も、同じ 3 通りの形（無害化のあとの形）を使う
    fn old_page(statement: &str) -> String {
        format!(
            "<html><body>\n<span class=\"h2\">\n    A - 偽の問題\n</span>\n\
             <p>実行時間制限: 2 sec / メモリ制限: 64 MB</p>\n{statement}\n</body></html>"
        )
    }

    // 1 つ目：div.part の直下に h3 があり、中身は隣の section（abc001_1 の形）
    const OLD_HEADING_OUTSIDE: &str = r#"<div id="task-statement">
<div class="part"><h3>問題文</h3><section><p>偽の文その一 <var>N</var></p></section></div>
<div class="part"><h3>制約</h3><section><ul><li><var>1 \leq N \leq 100</var></li></ul></section></div>
<div class="part"><h3>入力</h3><section><p>入力は以下の形式で与えられる。</p><pre><var>N</var>
</pre></section></div>
<div class="part"><h3>出力</h3><section><p>答えを出力せよ。誤差は <var>10^{-6}</var> まで許される。</p></section></div>
<hr>
<div class="part"><h3>入力例 1</h3><section><pre>1
</pre></section></div>
<div class="part"><h3>出力例 1</h3><section><pre>2
</pre><p>説明の中の例：</p><pre>not a sample</pre></section></div>
<div class="part"><h3>入力例 2</h3><section><pre>3</pre></section></div>
<div class="part"><h3>出力例 2</h3><section><pre>4</pre></section></div>
<div class="part"><h3>入力例 3</h3><section><pre>5</pre></section></div>
<div class="part"><h3>出力例 3</h3><section><pre>6</pre></section></div>
</div>"#;

    // 2 つ目：#task-statement が入れ子で、見出しは div.part > section > h3（abc020_a の形）
    const OLD_NESTED: &str = r#"<div id="task-statement"><div id="task-statement">
<div class="part"><section><h3>問題文</h3><p>偽の文その二 <var>N</var></p></section></div>
<div class="part"><section><h3>制約</h3><ul><li><var>1 \leq N \leq 100</var></li></ul></section></div>
<div class="part"><section><h3>入力</h3><p>入力は以下の形式で与えられる。</p><pre><var>N</var>
</pre></section></div>
<div class="part"><section><h3>入力例 1</h3><pre>7</pre></section></div>
<div class="part"><section><h3>出力例 1</h3><pre>8</pre></section></div>
<div class="part"><section><h3>入力例 2</h3><pre>9</pre></section></div>
<div class="part"><section><h3>出力例 2</h3><pre>10</pre></section></div>
</div></div>"#;

    // 3 つ目：div.part がなく、section > h3（abc041_a の形）
    const OLD_NO_PART: &str = r#"<div id="task-statement">
<section><h3>問題文</h3><p>偽の文その三 <var>N</var></p></section>
<section><h3>制約</h3><ul><li><var>1 \leq N \leq 100</var></li></ul></section>
<section><h3>入力</h3><p>入力は以下の形式で与えられる。</p><pre><var>N</var>
</pre></section>
<section><h3>入力例 1</h3><pre>11</pre></section>
<section><h3>出力例 1</h3><pre>12</pre></section>
<section><h3>入力例 2</h3><pre>13</pre></section>
<section><h3>出力例 2</h3><pre>14</pre></section>
<section><h3>入力例 3</h3><pre>15</pre></section>
<section><h3>出力例 3</h3><pre>16</pre></section>
</div>"#;

    fn samples_of(pairs: &[(&str, &str)]) -> Vec<Sample> {
        pairs
            .iter()
            .map(|(input, output)| Sample {
                input: format!("{input}\n"),
                output: format!("{output}\n"),
            })
            .collect()
    }

    // AC32-01：見出しが section の外の形
    #[test]
    fn reads_an_old_page_with_headings_outside_the_sections() {
        let problem = parse_problem(&old_page(OLD_HEADING_OUTSIDE)).unwrap();
        assert_eq!(problem.title, "A - 偽の問題");
        assert_eq!(problem.time_limit, "2 sec");
        assert_eq!(problem.memory_limit, "64 MB");
        assert_eq!(problem.statement_html.matches("偽の文その一").count(), 1);
        assert_eq!(
            problem.samples,
            samples_of(&[("1", "2"), ("3", "4"), ("5", "6")])
        );
        // 出力の誤差も、h3 の隣の section から読む
        assert_eq!(
            output_tolerance(&problem.statement_html),
            Some(Tolerance {
                abs: true,
                rel: true,
                exponent: 6
            })
        );
    }

    // AC32-02：#task-statement の入れ子。問題文は 1 回だけ入り、サンプルは 2 つ
    #[test]
    fn reads_an_old_page_with_nested_statements_once() {
        let problem = parse_problem(&old_page(OLD_NESTED)).unwrap();
        assert_eq!(problem.statement_html.matches("偽の文その二").count(), 1);
        assert_eq!(problem.statement_html.matches("<h3>問題文</h3>").count(), 1);
        assert_eq!(problem.samples, samples_of(&[("7", "8"), ("9", "10")]));
    }

    // AC32-03：div.part がない形
    #[test]
    fn reads_an_old_page_without_parts() {
        let problem = parse_problem(&old_page(OLD_NO_PART)).unwrap();
        assert_eq!(problem.statement_html.matches("偽の文その三").count(), 1);
        assert_eq!(
            problem.samples,
            samples_of(&[("11", "12"), ("13", "14"), ("15", "16")])
        );
    }

    // 区画の見分け方（F17 の 2）：見出しと、区画の要素の名前
    fn section_names(html: &str) -> Vec<(String, String)> {
        let document = Document::from(html);
        fragment_sections(&document)
            .into_iter()
            .map(|(heading, node)| {
                let name = node.node_name().map(|n| n.to_string()).unwrap_or_default();
                (heading, name)
            })
            .collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn finds_the_section_of_each_heading() {
        // 1 つ目の形：区画は h3 と section を包む div
        let names = section_names(OLD_HEADING_OUTSIDE);
        assert_eq!(names.len(), 10);
        assert_eq!(names[0], ("問題文".to_string(), "div".to_string()));
        assert_eq!(names[9], ("出力例 3".to_string(), "div".to_string()));
        // 2 つ目・3 つ目の形：区画は section
        for html in [OLD_NESTED, OLD_NO_PART] {
            let names = section_names(html);
            assert!(names.iter().all(|(_, name)| name == "section"), "{names:?}");
            assert_eq!(names[0].0, "問題文");
        }
        // 今の形（F17 の足す条件 b）：div.io-style の中に「入力」「出力」の 2 つの div.part があっても、
        // それぞれの区画は io-style でなく、それぞれの section
        let now = r#"<div class="part"><section><h3>問題文</h3><p>偽の文</p></section></div>
<div class="io-style">
<div class="part"><section><h3>入力</h3><pre><var>N</var></pre></section></div>
<div class="part"><section><h3>出力</h3><p>答え</p></section></div>
</div>"#;
        assert_eq!(
            section_names(now),
            pairs(&[
                ("問題文", "section"),
                ("入力", "section"),
                ("出力", "section")
            ])
        );
    }

    #[test]
    fn leaves_headings_without_their_own_section() {
        // 根（断片では body）の直下の h3 は、根まで上がらないので区画なし（F17 の 2）
        assert_eq!(section_names("<h3>入力例 1</h3><pre>1</pre>"), pairs(&[]));
        // h3 が 2 つ入った要素は、どちらの区画にもしない。内側に自分だけの要素がある h3 は、その要素
        assert_eq!(
            section_names(
                "<div><h3>入力例 1</h3><h3>出力例 1</h3><pre>1</pre></div>\
                 <div><div><h3>入力例 2</h3><pre>2</pre></div><h3>出力例 2</h3></div>"
            ),
            pairs(&[("入力例 2", "div")])
        );
    }

    // D-155：パッケージのフォルダから問題を決める
    #[test]
    fn decides_the_problem_from_the_package_folder() {
        let dir = std::env::temp_dir().join(format!(
            "atcoder-studio-package-problem-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let id = |contest: &str, task: &str| Some(ProblemId::new(contest, task).unwrap());
        // 一覧がないとき：JOI は名前で比べて親のフォルダ名、ほかは今までの決まり
        assert_eq!(
            package_problem(&dir, "joi2027yo1b/joi2027_yo1b_a"),
            id("joi2027yo1b", "joi2027_yo1b_a")
        );
        assert_eq!(
            package_problem(&dir, "abc480/abc480_a"),
            id("abc480", "abc480_a")
        );
        assert_eq!(
            package_problem(&dir, "problems/abc001_a"),
            id("abc001", "abc001_a")
        );
        assert_eq!(package_problem(&dir, "abc001_a"), id("abc001", "abc001_a"));
        assert_eq!(
            package_problem(&dir, "abc042/arc058_a"),
            id("arc058", "arc058_a")
        );
        // 保存した一覧にあれば、親のフォルダ名（問題 ID に別のコンテストの名前が付く形）
        std::fs::create_dir_all(dir.join("task-lists")).unwrap();
        std::fs::write(
            dir.join("task-lists/abc042.json"),
            r#"[{"task":"arc058_a","label":"C","title":"x"}]"#,
        )
        .unwrap();
        assert_eq!(
            package_problem(&dir, "abc042/arc058_a"),
            id("abc042", "arc058_a")
        );
        // 一覧にない問題は、一覧からは決めない
        assert_eq!(
            package_problem(&dir, "abc042/arc058_b"),
            id("arc058", "arc058_b")
        );
        // 決まらないもの
        for package in [
            "",
            "perf-output",
            "solution",
            "x/abc001_",
            "x/_a",
            "X/abc001_a/Y",
        ] {
            assert_eq!(package_problem(&dir, package), None, "{package}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn accepts_only_simple_ids() {
        assert_eq!(
            ProblemId::new("abc430", "abc430_a").unwrap().url(),
            "https://atcoder.jp/contests/abc430/tasks/abc430_a"
        );
        assert!(ProblemId::new("abc430", "../x").is_err());
        assert!(ProblemId::new("ABC430", "abc430_a").is_err());
        assert!(ProblemId::new("", "abc430_a").is_err());
    }

    // ID の形の決まり（Phase 33 で ProblemId::new から分けた。F19 の 3）
    #[test]
    fn valid_id_accepts_only_simple_ids() {
        for good in ["abc430_a", "arc058_a", "abc-x_1", &"a".repeat(64)] {
            assert!(valid_id(good), "{good}");
        }
        for bad in [
            "",
            "../x",
            "ABC430_A",
            "abc430 a",
            "abc430/a",
            "ａｂｃ",
            &"a".repeat(65),
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn uses_saved_problem_without_fetching() {
        let dir =
            std::env::temp_dir().join(format!("atcoder-studio-problem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let id = ProblemId::new("abc100", "abc100_a").unwrap();
        let problem = parse_problem(PAGE).unwrap();
        storage::write_atomic(
            &cache_path(&dir, &id),
            &serde_json::to_vec(&problem).unwrap(),
        )
        .unwrap();
        // 保存してあるので、取得せずに返す（テストでは AtCoder につながない）
        assert_eq!(load_problem(&dir, &id, false).unwrap(), problem);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loading_a_problem_does_not_fetch_its_images() {
        // Phase 23（AC23-08）：「コンテストを作る」「この問題を作る」「サンプルを保存」が使う load_problem は、
        // 問題文に img.atcoder.jp の画像があっても取得せず、images/ を作らない（画像は load_problem_images だけ）
        let dir = std::env::temp_dir().join(format!(
            "atcoder-studio-problem-images-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let id = ProblemId::new("abc100", "abc100_b").unwrap();
        let mut problem = parse_problem(PAGE).unwrap();
        problem
            .statement_html
            .push_str(r#"<p><img src="https://img.atcoder.jp/abc100/fig.png" alt="図"></p>"#);
        storage::write_atomic(
            &cache_path(&dir, &id),
            &serde_json::to_vec(&problem).unwrap(),
        )
        .unwrap();
        assert_eq!(load_problem(&dir, &id, false).unwrap(), problem);
        assert_eq!(load_saved(&dir, &id).unwrap(), problem);
        assert!(!dir.join("problems").join("abc100").join("images").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_task_list() {
        let html = r#"<table><thead><tr><th>問題</th></tr></thead><tbody>
<tr><td class="text-center no-break"><a href="/contests/abc475/tasks/abc475_a">A</a></td><td><a href="/contests/abc475/tasks/abc475_a">mnclr</a></td><td>2 sec</td></tr>
<tr><td><a href="/contests/abc475/tasks/abc475_b">B</a></td><td><a href="/contests/abc475/tasks/abc475_b">Change</a></td><td>2 sec</td></tr>
<tr><td><a href="https://example.com/x">C</a></td><td>外のリンク</td></tr>
</tbody></table>"#;
        assert_eq!(
            parse_task_list(html, "abc475").unwrap(),
            vec![
                TaskEntry {
                    task: "abc475_a".to_string(),
                    label: "A".to_string(),
                    title: "mnclr".to_string()
                },
                TaskEntry {
                    task: "abc475_b".to_string(),
                    label: "B".to_string(),
                    title: "Change".to_string()
                },
            ]
        );
        assert!(parse_task_list("<p>404</p>", "abc475").is_err());
    }

    #[test]
    fn remembers_choice_per_package() {
        let dir =
            std::env::temp_dir().join(format!("atcoder-studio-choice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let package = Path::new("/ws/A");
        assert_eq!(choice_for(&dir, package), None);
        let id = ProblemId::new("abc011", "abc011_a").unwrap();
        set_choice(&dir, package, id.clone()).unwrap();
        assert_eq!(choice_for(&dir, package), Some(id));
        assert_eq!(choice_for(&dir, Path::new("/ws/B")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_samples_without_overwriting() {
        let dir =
            std::env::temp_dir().join(format!("atcoder-studio-samples-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("test");
        let samples = vec![
            Sample {
                input: "1\n".to_string(),
                output: "2\n".to_string(),
            },
            Sample {
                input: "3\n".to_string(),
                output: "4\n".to_string(),
            },
        ];
        let first = save_samples(&folder, &samples).unwrap();
        assert_eq!(first.written.len(), 4);
        assert_eq!(
            std::fs::read_to_string(folder.join("sample-2.out")).unwrap(),
            "4\n"
        );
        // 利用者が書き換えたファイルは上書きしない
        std::fs::write(folder.join("sample-1.out"), "edited\n").unwrap();
        let second = save_samples(&folder, &samples).unwrap();
        assert_eq!(second.written, Vec::<String>::new());
        assert_eq!(second.skipped, vec!["sample-1.out".to_string()]);
        assert_eq!(second.unchanged.len(), 3);
        assert_eq!(
            std::fs::read_to_string(folder.join("sample-1.out")).unwrap(),
            "edited\n"
        );
        assert!(second.leftover.is_empty());
        // サンプルが減ったら（「再取得」など）、残った番号のファイルを知らせる。消さない
        std::fs::write(folder.join("sample-3.in"), "5\n").unwrap();
        std::fs::write(folder.join("sample-10.out"), "6\n").unwrap();
        let third = save_samples(&folder, &samples).unwrap();
        assert_eq!(
            third.leftover,
            vec!["sample-3.in".to_string(), "sample-10.out".to_string()]
        );
        assert!(folder.join("sample-3.in").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_the_editorial_url_from_the_problem_id() {
        // AC25-09：解説の URL は、確かめた ID から IDE が組み立てる（画面から受け取らない。決めたこと F3 の 7）
        let id = ProblemId::new("abc100", "abc100_a").unwrap();
        assert_eq!(
            id.editorial_url(),
            "https://atcoder.jp/contests/abc100/tasks/abc100_a/editorial?lang=ja"
        );
        // 問題文のページの「解説」のリンク（/contests/abc100/tasks/abc100_a/editorial）と同じ場所
        assert!(
            id.editorial_url()
                .starts_with(&format!("{}/editorial", id.url()))
        );
    }

    // テストケースを足すテストの作業用のフォルダ（名前ごとに分け、前の残りは消してから使う）
    fn case_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atcoder-studio-addcase-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn read(path: &Path) -> Vec<u8> {
        std::fs::read(path).unwrap()
    }

    // フォルダの中の sample- のファイルの名前（並べたもの）
    fn sample_files(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .filter(|name| name.starts_with("sample-"))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn adds_a_case_after_the_largest_sample_number() {
        // AC25-01・AC25-09：sample-1〜3 があれば sample-4。random-N・形の違う名前・input.txt は数えない
        let dir = case_dir("next");
        let folder = dir.join("test");
        std::fs::create_dir_all(&folder).unwrap();
        for n in 1..=3 {
            std::fs::write(folder.join(format!("sample-{n}.in")), "1\n").unwrap();
            std::fs::write(folder.join(format!("sample-{n}.out")), "2\n").unwrap();
        }
        for other in [
            "random-9.in",
            "random-9.out",
            "sample-x.in",
            "sample-.in",
            "sample-+7.in",
            "sample-8.txt",
            "input.txt",
        ] {
            std::fs::write(folder.join(other), "0\n").unwrap();
        }
        let added = add_case(&folder, "5 6", "11").unwrap();
        assert_eq!(
            added,
            AddedCase {
                name: "sample-4".to_string(),
                has_expected: true,
            }
        );
        // 最後に改行が 1 つ
        assert_eq!(read(&folder.join("sample-4.in")), b"5 6\n");
        assert_eq!(read(&folder.join("sample-4.out")), b"11\n");
        // 間は詰めない。.out だけ残っている番号も数える（決めたこと F3 の 1）
        std::fs::remove_file(folder.join("sample-2.in")).unwrap();
        std::fs::remove_file(folder.join("sample-2.out")).unwrap();
        std::fs::write(folder.join("sample-7.out"), "orphan\n").unwrap();
        let added = add_case(&folder, "1\n", "2\n").unwrap();
        assert_eq!(added.name, "sample-8");
        assert_eq!(read(&folder.join("sample-7.out")), b"orphan\n");
        assert!(!folder.join("sample-2.in").exists());
        assert!(!folder.join("sample-7.in").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn creates_the_folder_and_starts_from_sample_1() {
        // AC25-04：フォルダがなければ作って sample-1。random-N だけのフォルダも sample-1 から
        let dir = case_dir("first");
        let folder = dir.join("test");
        let added = add_case(&folder, "3\n", "9\n").unwrap();
        assert_eq!(added.name, "sample-1");
        assert_eq!(read(&folder.join("sample-1.in")), b"3\n");
        assert_eq!(read(&folder.join("sample-1.out")), b"9\n");
        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("random-5.in"), "5\n").unwrap();
        assert_eq!(add_case(&other, "1", "").unwrap().name, "sample-1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn turns_crlf_into_lf_and_ends_with_one_newline() {
        // AC25-03・AC25-09：\r\n だけを \n にし、\r だけのものは残す。最後に改行がなければ 1 つ足し、あれば足さない
        let dir = case_dir("newline");
        let folder = dir.join("test");
        add_case(&folder, "1 2\r\n3 4\r\n", "a\rb").unwrap();
        assert_eq!(read(&folder.join("sample-1.in")), b"1 2\n3 4\n");
        assert_eq!(read(&folder.join("sample-1.out")), b"a\rb\n");
        add_case(&folder, "x\n\n", "\r\n").unwrap();
        assert_eq!(read(&folder.join("sample-2.in")), b"x\n\n");
        assert_eq!(read(&folder.join("sample-2.out")), b"\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn leaves_out_the_expected_file_when_it_is_empty() {
        // AC25-02・AC25-09：期待出力が空なら .in だけ（目視確認のケース）
        let dir = case_dir("visual");
        let folder = dir.join("test");
        let added = add_case(&folder, "7\n", "").unwrap();
        assert_eq!(
            added,
            AddedCase {
                name: "sample-1".to_string(),
                has_expected: false,
            }
        );
        assert_eq!(sample_files(&folder), vec!["sample-1.in".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_an_empty_input() {
        let dir = case_dir("empty");
        let folder = dir.join("test");
        let error = add_case(&folder, "", "1\n").unwrap_err();
        assert!(error.contains("入力"), "{error}");
        assert!(sample_files(&folder).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_text_over_the_limit_before_fixing_newlines() {
        // 1 つの欄は、改行を直す前のバイト数で 4 MiB まで（決めたこと F3 の 3）
        let dir = case_dir("limit");
        let folder = dir.join("test");
        let full = "a".repeat(CASE_TEXT_LIMIT);
        let over = "a".repeat(CASE_TEXT_LIMIT + 1);
        let error = add_case(&folder, &over, "").unwrap_err();
        assert!(error.contains("4,194,304"), "{error}");
        assert!(add_case(&folder, "1\n", &over).is_err());
        // \r\n を \n にすると上限より小さくなる文でも、直す前に上限を超えていれば断る
        let crlf = "\r\n".repeat(CASE_TEXT_LIMIT / 2 + 1);
        assert!(add_case(&folder, &crlf, "").is_err());
        assert!(sample_files(&folder).is_empty());
        // ちょうど上限なら足せる（最後に改行を足すので、ファイルは 1 バイト大きい）
        assert_eq!(add_case(&folder, &full, &full).unwrap().name, "sample-1");
        assert_eq!(
            std::fs::metadata(folder.join("sample-1.in")).unwrap().len(),
            CASE_TEXT_LIMIT as u64 + 1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn never_overwrites_an_existing_file() {
        // AC25-09：作る名前のファイルがすでにあれば書かない（確かめてから書くまでの間に作られた場合）
        let dir = case_dir("overwrite");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample-1.in");
        std::fs::write(&path, "mine\n").unwrap();
        let error = write_new_case_file(&path, "other\n").unwrap_err();
        assert!(error.contains("sample-1.in"), "{error}");
        assert_eq!(read(&path), b"mine\n");
        write_new_case_file(&dir.join("sample-2.in"), "new\n").unwrap();
        assert_eq!(read(&dir.join("sample-2.in")), b"new\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn waits_between_fetches() {
        wait_for_interval();
        let started = Instant::now();
        wait_for_interval();
        assert!(started.elapsed() >= Duration::from_millis(900));
    }

    // ---- 印刷用のページ（Phase 38。D-262。21 章・F24） ----
    // 作りものの最小の形（F24 の 1。実際のページは読んでいない。AtCoder の文は写していない）。
    // 問題ごとの区画は、span.h2（「記号 - 問題名」）・制限の行・#task-statement を入れた div で、区画が並ぶ

    fn print_region(heading: &str, limits: &str, statement: &str) -> String {
        format!(
            "<div class=\"col-sm-12 next-page\">\n<span class=\"h2\">\n    {heading}\n</span>\n\
             <hr>\n<p>{limits}</p>\n{statement}\n</div>\n"
        )
    }

    fn print_page(regions: &[String]) -> String {
        format!(
            "<html><body><div id=\"main-container\"><div class=\"row\">\n{}</div></div></body></html>",
            regions.concat()
        )
    }

    // PAGE（今の作りの問題ページ）の #task-statement
    fn current_statement() -> &'static str {
        let start = PAGE.find("<div id=\"task-statement\">").unwrap();
        let end = PAGE.find("</body>").unwrap();
        &PAGE[start..end]
    }

    const LIMITS: &str = "実行時間制限: 2 sec / メモリ制限: 1024 MiB";

    // 古い ABC の問題ページから読んだものの、問題名と制限だけを替えたもの
    fn old_problem(statement: &str, title: &str, time: &str, memory: &str) -> Problem {
        Problem {
            title: title.to_string(),
            time_limit: time.to_string(),
            memory_limit: memory.to_string(),
            ..parse_problem(&old_page(statement)).unwrap()
        }
    }

    // AC38-02・03・足す条件 a：区画ごとに、問題ページから読んだものと同じになり、ほかの問題の問題文・制限・サンプルが混ざらない
    #[test]
    fn reads_each_problem_of_the_print_page_from_its_own_region() {
        let html = print_page(&[
            print_region("A - Happy Birthday!", LIMITS, current_statement()),
            print_region(
                "B - 偽の問題その一",
                "実行時間制限: 3 sec / メモリ制限: 64 MB",
                OLD_HEADING_OUTSIDE,
            ),
            print_region(
                "C - 偽の問題その二",
                "実行時間制限: 4 sec / メモリ制限: 128 MB",
                OLD_NESTED,
            ),
            print_region(
                "D - 偽の問題その三",
                "実行時間制限: 5 sec / メモリ制限: 256 MB",
                OLD_NO_PART,
            ),
        ]);
        let found = parse_print_page(&html);
        assert_eq!(found.keys().collect::<Vec<_>>(), ["A", "B", "C", "D"]);
        assert_eq!(found["A"], parse_problem(PAGE).unwrap());
        assert_eq!(
            found["B"],
            old_problem(OLD_HEADING_OUTSIDE, "B - 偽の問題その一", "3 sec", "64 MB")
        );
        assert_eq!(
            found["C"],
            old_problem(OLD_NESTED, "C - 偽の問題その二", "4 sec", "128 MB")
        );
        assert_eq!(
            found["D"],
            old_problem(OLD_NO_PART, "D - 偽の問題その三", "5 sec", "256 MB")
        );
        // ほかの問題の中身が混ざらない
        let marks = ["Yay!", "偽の文その一", "偽の文その二", "偽の文その三"];
        for (index, problem) in found.values().enumerate() {
            for (other, mark) in marks.iter().enumerate() {
                let count = problem.statement_html.matches(mark).count();
                assert_eq!(count > 0, index == other, "{} に {mark}", problem.title);
            }
        }
        // 古い ABC の誤差の読み取りも、区画の中で同じ
        assert_eq!(
            output_tolerance(&found["B"].statement_html),
            Some(Tolerance {
                abs: true,
                rel: true,
                exponent: 6
            })
        );
    }

    // 決めたこと 6・D-262：同じ記号が 2 つ以上・読めない区画・span.h2 が 2 つ以上入る区画・記号のない見出しは使わない
    #[test]
    fn skips_unclear_regions_of_the_print_page() {
        let good = |label: &str| print_region(&format!("{label} - 偽の問題"), LIMITS, OLD_NO_PART);
        let unreadable = |label: &str| {
            print_region(
                &format!("{label} - 偽の問題"),
                "制限の行がない",
                OLD_NO_PART,
            )
        };
        let html = print_page(&[
            good("A"),
            good("B"),
            good("B"),
            unreadable("C"),
            // 1 つの区画に span.h2 が 2 つ
            format!(
                "<div>\n<span class=\"h2\">D - 偽の問題</span>\n<span class=\"h2\">E - 偽の問題</span>\n\
                 <p>{LIMITS}</p>\n{OLD_NO_PART}\n</div>\n"
            ),
            print_region("偽の見出し", LIMITS, OLD_NO_PART),
            good("G"),
            unreadable("G"),
            good("F"),
        ]);
        let found = parse_print_page(&html);
        assert_eq!(found.keys().collect::<Vec<_>>(), ["A", "F"]);
        assert_eq!(found["F"].title, "F - 偽の問題");
        assert!(parse_print_page("<html><body><p>404</p></body></html>").is_empty());
    }

    fn prefetch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atcoder-studio-prefetch-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    // 一覧の行（問題 ID は「コンテスト_記号の小文字」）
    fn entries(contest: &str, labels: &[&str]) -> Vec<TaskEntry> {
        labels
            .iter()
            .map(|label| TaskEntry {
                task: format!("{contest}_{}", label.to_lowercase()),
                label: label.to_string(),
                title: "例".to_string(),
            })
            .collect()
    }

    fn id(contest: &str, label: &str) -> ProblemId {
        ProblemId::new(contest, &format!("{contest}_{}", label.to_lowercase())).unwrap()
    }

    // 記号ごとに、制限で見分けられる問題の区画
    fn page_of(labels: &[&str]) -> String {
        let regions: Vec<String> = labels
            .iter()
            .enumerate()
            .map(|(index, label)| {
                print_region(
                    &format!("{label} - 偽の問題"),
                    &format!("実行時間制限: {} sec / メモリ制限: 1024 MiB", index + 1),
                    OLD_NO_PART,
                )
            })
            .collect();
        print_page(&regions)
    }

    // AC38-01・足す条件 b：保存していない問題が 2 問以上なら、印刷用のページを 1 回だけ読み、取り出せた問題を保存する。
    // 保存したあとは、もう読まない（1 問ずつの読み込みも、保存したものを使う）
    #[test]
    fn prefetches_unsaved_problems_with_one_print_page() {
        let dir = prefetch_dir("unsaved");
        let page = page_of(&["A", "B", "C"]);
        let calls = std::cell::RefCell::new(Vec::new());
        let fetch = |url: &str| {
            calls.borrow_mut().push(url.to_string());
            Ok(page.clone())
        };
        let tasks = entries("abc100", &["A", "B", "C"]);
        assert_eq!(prefetch_with(&dir, "abc100", &tasks, &fetch), 3);
        assert_eq!(
            *calls.borrow(),
            ["https://atcoder.jp/contests/abc100/tasks_print?lang=ja"]
        );
        let found = parse_print_page(&page);
        for label in ["A", "B", "C"] {
            assert!(is_saved(&dir, &id("abc100", label)));
            assert_eq!(
                load_saved(&dir, &id("abc100", label)).unwrap(),
                found[label]
            );
        }
        // 2 回目は、すべて保存してあるので読まない
        assert_eq!(prefetch_with(&dir, "abc100", &tasks, &fetch), 0);
        assert_eq!(calls.borrow().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // AC38-04・決めたこと 8・足す条件 b：保存してある問題は書き直さない。保存していないのが 1 問以下なら読まない。
    // 壊れた保存は保存していないとして、読めれば書き直す
    #[test]
    fn keeps_saved_problems_and_reads_only_when_two_or_more_are_unsaved() {
        let dir = prefetch_dir("saved");
        let page = page_of(&["A", "B", "C"]);
        let calls = std::cell::Cell::new(0);
        let fetch = |_: &str| {
            calls.set(calls.get() + 1);
            Ok(page.clone())
        };
        let earlier = Problem {
            title: "A - 前に保存したもの".to_string(),
            ..parse_problem(PAGE).unwrap()
        };
        // 一部だけ保存してある
        save_problem(&dir, &id("abc100", "A"), &earlier).unwrap();
        let before = std::fs::read(cache_path(&dir, &id("abc100", "A"))).unwrap();
        let tasks = entries("abc100", &["A", "B", "C"]);
        assert_eq!(prefetch_with(&dir, "abc100", &tasks, &fetch), 2);
        assert_eq!(calls.get(), 1);
        assert_eq!(
            std::fs::read(cache_path(&dir, &id("abc100", "A"))).unwrap(),
            before
        );
        assert_eq!(
            load_saved(&dir, &id("abc100", "B")).unwrap().time_limit,
            "2 sec"
        );
        // 保存していないのが 1 問なら、印刷用のページを読まない
        save_problem(&dir, &id("abc200", "A"), &earlier).unwrap();
        save_problem(&dir, &id("abc200", "B"), &earlier).unwrap();
        let tasks = entries("abc200", &["A", "B", "C"]);
        assert_eq!(prefetch_with(&dir, "abc200", &tasks, &fetch), 0);
        assert_eq!(calls.get(), 1);
        assert!(!is_saved(&dir, &id("abc200", "C")));
        // 壊れた保存は保存していないとする（ほかに 1 問保存していなければ 2 問になるので読む）
        storage::write_atomic(&cache_path(&dir, &id("abc300", "A")), b"{").unwrap();
        save_problem(&dir, &id("abc300", "C"), &earlier).unwrap();
        let tasks = entries("abc300", &["A", "B", "C"]);
        assert_eq!(prefetch_with(&dir, "abc300", &tasks, &fetch), 2);
        assert_eq!(calls.get(), 2);
        assert_eq!(
            load_saved(&dir, &id("abc300", "A")).unwrap().time_limit,
            "1 sec"
        );
        assert_eq!(load_saved(&dir, &id("abc300", "C")).unwrap(), earlier);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // AC38-05 の一部・D-262：印刷用のページが読めない・ページにない・一覧に同じ記号が 2 つある問題は保存しない
    // （このあと 1 問ずつ読む）。ID の形が違えば読まない
    #[test]
    fn leaves_problems_it_cannot_take_from_the_print_page() {
        let dir = prefetch_dir("fallback");
        let calls = std::cell::Cell::new(0);
        let failing = |_: &str| -> Result<String, String> {
            calls.set(calls.get() + 1);
            Err(NOT_FOUND_LOGGED_OUT.to_string())
        };
        let tasks = entries("abc100", &["A", "B", "C"]);
        assert_eq!(prefetch_with(&dir, "abc100", &tasks, &failing), 0);
        assert_eq!(calls.get(), 1);
        assert!(!dir.join("problems").exists());
        // ページに C がなく、一覧に D が 2 つある
        let page = page_of(&["A", "B", "D"]);
        let fetch = |_: &str| {
            calls.set(calls.get() + 1);
            Ok(page.clone())
        };
        let mut tasks = entries("abc100", &["A", "B", "C", "D"]);
        tasks.push(TaskEntry {
            task: "abc100_d2".to_string(),
            label: "D".to_string(),
            title: "例".to_string(),
        });
        assert_eq!(prefetch_with(&dir, "abc100", &tasks, &fetch), 2);
        assert_eq!(calls.get(), 2);
        assert!(is_saved(&dir, &id("abc100", "A")));
        assert!(is_saved(&dir, &id("abc100", "B")));
        assert!(!is_saved(&dir, &id("abc100", "C")));
        assert!(!is_saved(&dir, &id("abc100", "D")));
        assert!(!is_saved(
            &dir,
            &ProblemId::new("abc100", "abc100_d2").unwrap()
        ));
        // ID の形が違えば、読まない
        assert_eq!(prefetch_with(&dir, "../x", &tasks, &fetch), 0);
        assert_eq!(calls.get(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
