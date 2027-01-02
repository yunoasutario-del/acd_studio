// IDE の作業データ（設定・レイアウト・前回の作業領域）の保存（作業 6）。
// D-034：自前の JSON。D-035：アプリのフォルダ。D-036：一時ファイルと名前の変更（W3）。
// D-039：読めないときは別名で退避して既定値で起動する。D-041：ファイルの権限は 0600。
//
// settings.json：キー割り当てと見た目（色・表示の入切・文字の大きさ）、提出の設定。利用者が手で書き換えてよい（D-052・D-159・D-162）
// state.json：レイアウト、前回の作業領域、開いていたタブ（IDE が書き続ける）
// trusted.json：信頼したフォルダの一覧（D-128。IDE が書く。手で書き換えて取り消してもよい）
// history.json：実行履歴（Phase 4a 作業 4。D-137。history.rs）

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cpp::CppSettings;
use crate::language::Language;
use crate::python::{Interpreter, PythonSettings};

// 保存するデータの版番号（D-039）。形を変えたら上げる
pub const VERSION: u32 = 1;

pub const SETTINGS_FILE: &str = "settings.json";
pub const STATE_FILE: &str = "state.json";
pub const TRUSTED_FILE: &str = "trusted.json";
const LOCK_FILE: &str = "instance.lock";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub sidebar_width: f64,
    pub sidebar_visible: bool,
    pub right_width: f64,
    pub right_visible: bool,
    pub bottom_ratio: f64,
    pub bottom_visible: bool,
    pub bottom_right_ratio: f64,
    pub bottom_right_visible: bool,
    // サイドバーの中身（Phase 12 作業 1。D-182）。値は画面側が確かめる（知らなければエクスプローラー）。
    // 前の版の state.json にはないので、なければエクスプローラー
    #[serde(default = "default_sidebar_view")]
    pub sidebar_view: String,
    // 中央の「過去問」のタブ（Phase 24。元の版の D-236）。開いているか・手前か。前の state.json にはないので、なければ閉じている
    #[serde(default)]
    pub past_tab_open: bool,
    #[serde(default)]
    pub past_tab_active: bool,
    // 中央の「設定」のタブ（Phase 26。元の版の D-246）。開いているか・手前か。前の state.json にはないので、なければ閉じている
    #[serde(default)]
    pub settings_tab_open: bool,
    #[serde(default)]
    pub settings_tab_active: bool,
    // 「過去問」の「JOI」で選んだ小分け（Phase 36。元の版の D-260。yo1 など）。値は画面側が確かめる（知らなければ一次予選）。
    // 前の state.json にはないので、なければ None。形が違う（文字列でない・空・16 文字を超える）ときも None にし、
    // state.json 全体は読めない扱いにしない（F22 の 4）
    #[serde(
        default,
        deserialize_with = "lenient_past_joi",
        skip_serializing_if = "Option::is_none"
    )]
    pub past_joi: Option<String>,
    // 右下のパネルだけの幅（px。小さな作業 3。F32 の 7）。問題文と同じ幅で動く間・前の state.json にはないので、なければ None。
    // 形が違う（数でない・0 以下・10000 より大きい）ときも None にし、state.json 全体は読めない扱いにしない
    #[serde(
        default,
        deserialize_with = "lenient_width",
        skip_serializing_if = "Option::is_none"
    )]
    pub bottom_right_width: Option<f64>,
    // 「実行」の ▾ で選んだ動かし方（Phase 45。F36 の 3）。"manual"（自分で入力して実行）のときだけ書き、
    // ないとき・ほかの値のときは None（input.txt で実行）
    #[serde(
        default,
        deserialize_with = "lenient_run_mode",
        skip_serializing_if = "Option::is_none"
    )]
    pub run_mode: Option<String>,
}

// 動かし方を読む。どんな値でも読み、"manual" だけを残す
fn lenient_run_mode<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok((value == "manual").then(|| "manual".to_string()))
}

// bottomRightWidth の上限（px）
const WIDTH_MAX: f64 = 10000.0;

// 幅を読む。どんな値でも読み、0 より大きく上限以下の数だけを残す
fn lenient_width<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_f64()
        .filter(|width| *width > 0.0 && *width <= WIDTH_MAX))
}

// pastJoi の上限の長さ（文字の数）
const PAST_JOI_MAX: usize = 16;

// pastJoi を読む。どんな値でも読み、1〜16 文字の文字列だけを残す
fn lenient_past_joi<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value {
        serde_json::Value::String(text)
            if !text.is_empty() && text.chars().count() <= PAST_JOI_MAX =>
        {
            Some(text)
        }
        _ => None,
    })
}

fn default_sidebar_view() -> String {
    "files".to_string()
}

// state.json の中身。作業領域のパスは Rust 側だけが扱う（WebView には名前だけを渡す。D-065）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedState {
    pub version: u32,
    pub layout: Layout,
    pub workspace: Option<PathBuf>,
    // 作業領域のルートからの相対パス
    pub tabs: Vec<String>,
    pub active_tab: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBinding {
    pub command: String,
    pub key: String,
    #[serde(default)]
    pub meta: bool,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
}

// 初期のキー割り当て（D-022・D-051）。フロントエンドの src/keybindings.ts の既定と同じ内容
pub fn default_key_bindings() -> Vec<KeyBinding> {
    // modifiers は (⌘, ⌥, ⇧)
    let binding = |command: &str, key: &str, (meta, alt, shift): (bool, bool, bool)| KeyBinding {
        command: command.to_string(),
        key: key.to_string(),
        #[cfg(target_os = "macos")]
        meta,
        #[cfg(target_os = "macos")]
        ctrl: false,
        // macOS 以外では ⌘ の代わりに Ctrl を使う（Windows 移植の段階 1 C9。docs/windows-port-plan.md 9.1 の 5）
        #[cfg(not(target_os = "macos"))]
        meta: false,
        #[cfg(not(target_os = "macos"))]
        ctrl: meta,
        alt,
        shift,
    };
    vec![
        binding("toggleSidebar", "b", (true, false, false)),
        binding("save", "s", (true, false, false)),
        // 作業 7b（D-083）
        binding("closeTab", "w", (true, false, false)),
        binding("openFolder", "o", (true, false, false)),
        // Phase 2 作業 6（D-101）：⌘R 実行、⇧⌘R サンプルテスト、⌘. 停止
        binding("run", "r", (true, false, false)),
        binding("test", "r", (true, false, true)),
        binding("stop", ".", (true, false, false)),
        // Phase 3b-2 作業 4（D-133）：F12 定義へジャンプ、⇧F12 参照検索
        binding("goToDefinition", "f12", (false, false, false)),
        binding("findReferences", "f12", (false, false, true)),
        // Phase 3b-2 作業 6（D-133）：⇧⌥F 整形
        binding("formatDocument", "f", (false, true, true)),
        // Phase 5 作業 2（D-146 2.5）：F5 デバッグの開始・続行、F9 ブレークポイント、F10 ステップオーバー、
        // F11 ステップイン、⇧F11 ステップアウト
        binding("debug", "f5", (false, false, false)),
        binding("toggleBreakpoint", "f9", (false, false, false)),
        binding("stepOver", "f10", (false, false, false)),
        binding("stepIn", "f11", (false, false, false)),
        binding("stepOut", "f11", (false, false, true)),
        // Phase 8 作業 6（D-159）：⌘, 設定
        binding("openSettings", ",", (true, false, false)),
        // Phase 12 作業 1（D-182）：⇧⌘E エクスプローラー、⇧⌘F 検索、⇧⌘D 実行とデバッグ
        binding("showExplorer", "e", (true, false, true)),
        binding("showSearch", "f", (true, false, true)),
        binding("showDebug", "d", (true, false, true)),
        // Phase 39（元の版の D-263。F26 の 1）：⇧⌘M メモ（Windows は Ctrl+Shift+M）
        binding("showMemo", "m", (true, false, true)),
    ]
}

// settings.json の見た目の設定（Phase 8 作業 6。D-159）。書いていない項目・読めない項目は既定の値
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    // 色の変数の名前（先頭の -- を除く）と値。色の変数の名前か、値が色として読めるかは、画面側で確かめる
    pub colors: BTreeMap<String, String>,
    pub indent_rainbow: bool,
    // 全角スペースの強調（Phase 43。F33 の 12）
    pub full_width_space: bool,
    pub error_lens: bool,
    // パンくずリスト（Phase 18 作業 1。D-216）
    pub breadcrumbs: bool,
    pub editor_font_size: u32,
    pub problem_font_size: u32,
    // 設定の画面の形（Phase 26。元の版の D-246。editor.settingsUi）。画面が渡さなければ dialog
    #[serde(default)]
    pub settings_ui: SettingsUi,
}

// 設定の画面の形（Phase 26）。dialog は窓に重ねる「設定1」、editor は中央のタブの「設定2」（VS Code 風）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsUi {
    #[default]
    Dialog,
    Editor,
}

// settings.json の提出の設定（Phase 9 作業 2。D-162）。書いていない・読めない項目は true（今までどおり確かめる側）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitSettings {
    // 「提出」で、まずサンプルテストを動かす。すべて AC でなければ提出しない
    pub test_before_submit: bool,
    // false なら、サンプルテストがすべて AC のときだけ、確認のダイアログを省く
    pub confirm_dialog: bool,
}

impl Default for SubmitSettings {
    fn default() -> Self {
        SubmitSettings {
            test_before_submit: true,
            confirm_dialog: true,
        }
    }
}

fn parse_submit(value: &Value, problems: &mut Vec<String>) -> SubmitSettings {
    let mut submit = SubmitSettings::default();
    if let Some(section) = section(value, "submit", problems) {
        submit.test_before_submit = flag(section, "testBeforeSubmit", "submit", problems);
        submit.confirm_dialog = flag(section, "confirmDialog", "submit", problems);
    }
    submit
}

// settings.json の通知の設定（Phase 22。元の版の D-239。docs/windows-features-plan.md 5 章）。
// 書いていない・読めない項目は false（通知しない）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotifySettings {
    // IDE から出した提出の判定が決まったとき
    pub judge: bool,
    // 残り時間を出しているコンテストが始まったとき
    pub contest_start: bool,
}

fn parse_notify(value: &Value, problems: &mut Vec<String>) -> NotifySettings {
    let mut notify = NotifySettings::default();
    if let Some(section) = section(value, "notify", problems) {
        // flag は「なければ・読めなければ true」なので使わない（通知は、なければ・読めなければ false）
        let mut read = |key: &str| match section.get(key) {
            None => false,
            Some(Value::Bool(on)) => *on,
            Some(_) => {
                problems.push(format!("notify.{key}（true か false にしてください）"));
                false
            }
        };
        notify.judge = read("judge");
        notify.contest_start = read("contestStart");
    }
    notify
}

// settings.json の過去問の設定（Phase 24。元の版の D-241。計画書 7 章の F8 の 3 の (c)）。
// atcoderProblems.user は AC 状況に使う AtCoder の ID（英数字と _、16 文字まで）。書いていない・形が違えば空
// （空なら、ログインしているアカウントの ID を使う）。形の違う値は、知らせる文に値を入れない
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PastSettings {
    pub user: String,
}

fn parse_past(value: &Value, problems: &mut Vec<String>) -> PastSettings {
    let mut past = PastSettings::default();
    if let Some(section) = section(value, "atcoderProblems", problems) {
        match section.get("user") {
            None => {}
            Some(Value::String(user))
                if user.is_empty() || crate::atcoder_problems::valid_user(user) =>
            {
                past.user = user.clone();
            }
            Some(_) => {
                problems.push("atcoderProblems.user（英数字と _ で、16 文字まで）".to_string())
            }
        }
    }
    past
}

// settings.json の追跡するユーザー（Phase 31。元の版の D-253。計画書 13 章）。
// standings.follow は AtCoder の ID の一覧（30 人まで。形は atcoder_problems::valid_user と同じ）。
// 形の違う ID と 31 人目からは使わず、知らせる（文に値を入れない）。大文字と小文字だけが違う ID は 1 つにまとめる
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowSettings {
    pub follow: Vec<String>,
}

// 追跡できる人数（D-253）
pub const MAX_FOLLOW: usize = 30;

fn parse_follow(value: &Value, problems: &mut Vec<String>) -> FollowSettings {
    let mut follow = FollowSettings::default();
    let Some(section) = section(value, "standings", problems) else {
        return follow;
    };
    let items = match section.get("follow") {
        None => return follow,
        Some(Value::Array(items)) => items,
        Some(_) => {
            problems.push("standings.follow（ID の一覧にしてください）".to_string());
            return follow;
        }
    };
    let (mut invalid, mut over) = (false, false);
    for item in items {
        let Some(user) = item
            .as_str()
            .filter(|user| crate::atcoder_problems::valid_user(user))
        else {
            invalid = true;
            continue;
        };
        if follow
            .follow
            .iter()
            .any(|known| known.eq_ignore_ascii_case(user))
        {
            continue;
        }
        if follow.follow.len() >= MAX_FOLLOW {
            over = true;
            continue;
        }
        follow.follow.push(user.to_string());
    }
    if invalid {
        problems.push(
            "standings.follow（形の正しくない ID は使いません。英数字と _ で、16 文字まで）"
                .to_string(),
        );
    }
    if over {
        problems.push(format!(
            "standings.follow（{} 人目からは使いません。{MAX_FOLLOW} 人まで）",
            MAX_FOLLOW + 1
        ));
    }
    follow
}

// 大文字と小文字だけが違う ID を 1 つにまとめる（先のものを残す）
fn distinct_users(users: &[String]) -> Vec<String> {
    let mut distinct: Vec<String> = Vec::new();
    for user in users {
        if !distinct
            .iter()
            .any(|known| known.eq_ignore_ascii_case(user))
        {
            distinct.push(user.clone());
        }
    }
    distinct
}

// settings.json の問題文の欄の設定（Phase 15 作業 3。D-196・D-197）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemSettings {
    // 見出しの行に出すボタン（PROBLEM_BUTTONS の名前）。出さないものは「…」の一覧に入る
    pub buttons: Vec<String>,
    // テストケースが複数のとき、main() に input! { t } と for _ in 0..t { solve(); } まで書く
    pub main_loop: bool,
    // 問題・コンテストを作るときに input! を入れておく（D-198）
    pub fill_input: bool,
    // 問題・コンテストを作るときの言語（Phase 16 作業 3。D-208）
    pub language: Language,
}

// 見出しの行に出せるボタンの名前（input! を作る・サンプルを保存・再取得・公式ページ・解説・この問題を作る・生成器と愚直解を作る・白紙から解き直す）。
// 解説（editorial）は Phase 25 作業 2（D-244）、生成器と愚直解を作る（makeRandom）は Phase 35（D-259）、白紙から解き直す（restart）は Phase 34（D-258）。
// 画面の src/ipc/state.ts の PROBLEM_BUTTONS と同じ並び（tests/problemButtons.test.ts）
pub const PROBLEM_BUTTONS: [&str; 8] = [
    "makeInput",
    "saveSamples",
    "refresh",
    "openPage",
    "editorial",
    "createProblem",
    "makeRandom",
    "restart",
];

impl Default for ProblemSettings {
    fn default() -> Self {
        ProblemSettings {
            buttons: vec!["makeInput".to_string(), "saveSamples".to_string()],
            main_loop: false,
            fill_input: false,
            language: Language::Rust,
        }
    }
}

// problem の欄の buttons・mainLoop。欄がオブジェクトでないことは parse_appearance が知らせる
fn parse_problem_settings(value: &Value, problems: &mut Vec<String>) -> ProblemSettings {
    let mut settings = ProblemSettings::default();
    let Some(section) = value.get("problem").filter(|section| section.is_object()) else {
        return settings;
    };
    match section.get("buttons") {
        None => {}
        Some(Value::Array(items)) => {
            let mut buttons = Vec::new();
            for item in items {
                match item.as_str().filter(|name| PROBLEM_BUTTONS.contains(name)) {
                    Some(name) if !buttons.iter().any(|b: &String| b == name) => {
                        buttons.push(name.to_string())
                    }
                    Some(_) => {}
                    None => problems.push(format!("problem.buttons の「{item}」")),
                }
            }
            settings.buttons = buttons;
        }
        Some(_) => problems.push(format!(
            "problem.buttons（{} の一覧にしてください）",
            PROBLEM_BUTTONS.join("・")
        )),
    }
    for (key, slot) in [
        ("mainLoop", &mut settings.main_loop),
        ("fillInput", &mut settings.fill_input),
    ] {
        match section.get(key) {
            None => {}
            Some(Value::Bool(on)) => *slot = *on,
            Some(_) => problems.push(format!("problem.{key}（true か false にしてください）")),
        }
    }
    match section.get("language") {
        None => {}
        Some(value) => match serde_json::from_value::<Language>(value.clone()) {
            Ok(language) => settings.language = language,
            Err(_) => problems
                .push("problem.language（rust・cpp・python のどれかにしてください）".to_string()),
        },
    }
    settings
}

// settings.json の cpp の欄（Phase 16 作業 1。D-205）。compiler は g++ の絶対パス（空なら探す）
fn parse_cpp_settings(value: &Value, problems: &mut Vec<String>) -> CppSettings {
    let mut settings = CppSettings::default();
    if let Some(section) = section(value, "cpp", problems) {
        match section.get("compiler") {
            None => {}
            Some(Value::String(path)) => settings.compiler = path.trim().to_string(),
            Some(_) => {
                problems.push("cpp.compiler（g++ のパスの文字列にしてください）".to_string())
            }
        }
    }
    settings
}

// C++ をビルドするときに読む（D-205）。読めない・ないときは既定（g++ を探す）
pub fn cpp_settings(dir: &Path) -> CppSettings {
    match reread_settings(dir) {
        Ok(Some(loaded)) => loaded.cpp,
        _ => CppSettings::default(),
    }
}

// settings.json の python の欄（Phase 19 作業 1。D-221）。interpreter は cpython か pypy、
// cpython・pypy は処理系の絶対パス（空なら探す）
fn parse_python_settings(value: &Value, problems: &mut Vec<String>) -> PythonSettings {
    let mut settings = PythonSettings::default();
    if let Some(section) = section(value, "python", problems) {
        match section.get("interpreter") {
            None => {}
            Some(Value::String(name)) if name == "cpython" => {
                settings.interpreter = Interpreter::Cpython
            }
            Some(Value::String(name)) if name == "pypy" => settings.interpreter = Interpreter::Pypy,
            Some(_) => problems
                .push("python.interpreter（\"cpython\" か \"pypy\" にしてください）".to_string()),
        }
        for (key, slot) in [
            ("cpython", &mut settings.cpython),
            ("pypy", &mut settings.pypy),
        ] {
            match section.get(key) {
                None => {}
                Some(Value::String(path)) => *slot = path.trim().to_string(),
                Some(_) => problems.push(format!(
                    "python.{key}（処理系のパスの文字列にしてください）"
                )),
            }
        }
    }
    settings
}

// Python を動かすときに読む（D-221）。読めない・ないときは既定（CPython を探す）
pub fn python_settings(dir: &Path) -> PythonSettings {
    match reread_settings(dir) {
        Ok(Some(loaded)) => loaded.python,
        _ => PythonSettings::default(),
    }
}

// Windows（移植の段階 4 T6。9.1 の追加 39）：言語サーバーの実行ファイルのパス（settings.json の cpp.clangd）。空なら探す。
// macOS では読まない（Unix の探し方は変えない。知らない項目として残る）
#[cfg(windows)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LspPaths {
    pub clangd: String,
    // settings.json の python.basedpyright（basedpyright-langserver.exe のパス。段階 4 T7）
    pub basedpyright: String,
}

#[cfg(windows)]
fn parse_lsp_paths(value: &Value, problems: &mut Vec<String>) -> LspPaths {
    let mut paths = LspPaths::default();
    // cpp の欄がオブジェクトでないときの知らせは parse_cpp_settings が出すので、ここでは出さない
    if let Some(section) = value.get("cpp").and_then(Value::as_object) {
        match section.get("clangd") {
            None => {}
            Some(Value::String(path)) => paths.clangd = path.trim().to_string(),
            Some(_) => {
                problems.push("cpp.clangd（clangd.exe のパスの文字列にしてください）".to_string())
            }
        }
    }
    // python の欄がオブジェクトでないときの知らせは parse_python_settings が出すので、ここでは出さない（段階 4 T7）
    if let Some(section) = value.get("python").and_then(Value::as_object) {
        match section.get("basedpyright") {
            None => {}
            Some(Value::String(path)) => paths.basedpyright = path.trim().to_string(),
            Some(_) => problems.push(
                "python.basedpyright（basedpyright-langserver.exe のパスの文字列にしてください）"
                    .to_string(),
            ),
        }
    }
    paths
}

// Windows：言語サーバーを起動するときに読む。読めない・ないときは既定（探す）
#[cfg(windows)]
pub fn lsp_paths(dir: &Path) -> LspPaths {
    match reread_settings(dir) {
        Ok(Some(loaded)) => loaded.lsp_paths,
        _ => LspPaths::default(),
    }
}

// 問題・コンテストを作るときに読む（D-198）。読めない・ないときは既定（input! は入れない）
pub fn problem_settings(dir: &Path) -> ProblemSettings {
    match reread_settings(dir) {
        Ok(Some(loaded)) => loaded.problem,
        _ => ProblemSettings::default(),
    }
}

// 提出のときに読む（D-162）。読めない・ないときは既定（確かめる側）
pub fn submit_settings(dir: &Path) -> SubmitSettings {
    match reread_settings(dir) {
        Ok(Some(loaded)) => loaded.submit,
        _ => SubmitSettings::default(),
    }
}

// 通知を出すときに読む（Phase 22）。読めない・ないときは既定（通知しない）
pub fn notify_settings(dir: &Path) -> NotifySettings {
    match reread_settings(dir) {
        Ok(Some(loaded)) => loaded.notify,
        _ => NotifySettings::default(),
    }
}

// 過去問の表を開くときに読む（Phase 24）。読めない・ないときは空（ログインしているアカウントの ID を使う）
pub fn past_settings(dir: &Path) -> PastSettings {
    match reread_settings(dir) {
        Ok(Some(loaded)) => loaded.past,
        _ => PastSettings::default(),
    }
}

// 「追跡」の順位表を読むときに読む（Phase 31）。読めない・ないときは空
pub fn follow_settings(dir: &Path) -> FollowSettings {
    match reread_settings(dir) {
        Ok(Some(loaded)) => loaded.follow,
        _ => FollowSettings::default(),
    }
}

// 文字の大きさ（px）の既定と範囲
pub const DEFAULT_FONT_SIZE: u32 = 13;
const MIN_FONT_SIZE: u32 = 8;
const MAX_FONT_SIZE: u32 = 32;
// 色の変数の名前・値の長さの上限
const MAX_COLOR_NAME: usize = 64;
const MAX_COLOR_VALUE: usize = 100;

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            colors: BTreeMap::new(),
            indent_rainbow: true,
            full_width_space: true,
            error_lens: true,
            breadcrumbs: true,
            editor_font_size: DEFAULT_FONT_SIZE,
            problem_font_size: DEFAULT_FONT_SIZE,
            settings_ui: SettingsUi::Dialog,
        }
    }
}

// 見た目の設定を読む。読めない項目は既定の値にして、その項目の名前（と理由）を返す
pub fn parse_appearance(value: &Value) -> (Appearance, Vec<String>) {
    let mut appearance = Appearance::default();
    let mut problems = Vec::new();
    match value.get("colors") {
        None => {}
        Some(Value::Object(colors)) => {
            for (name, color) in colors {
                let name_ok = !name.is_empty()
                    && name.len() <= MAX_COLOR_NAME
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
                match color.as_str() {
                    Some(color)
                        if name_ok
                            && !color.trim().is_empty()
                            && color.len() <= MAX_COLOR_VALUE =>
                    {
                        appearance.colors.insert(name.clone(), color.to_string());
                    }
                    _ => {
                        let shown: String = name.chars().take(MAX_COLOR_NAME).collect();
                        problems.push(format!("colors の「{shown}」"));
                    }
                }
            }
        }
        Some(_) => problems.push("colors（名前と色の組にしてください）".to_string()),
    }
    if let Some(editor) = section(value, "editor", &mut problems) {
        appearance.indent_rainbow = flag(editor, "indentRainbow", "editor", &mut problems);
        appearance.full_width_space = flag(editor, "fullWidthSpace", "editor", &mut problems);
        appearance.error_lens = flag(editor, "errorLens", "editor", &mut problems);
        appearance.breadcrumbs = flag(editor, "breadcrumbs", "editor", &mut problems);
        appearance.editor_font_size = font_size(editor, "editor", &mut problems);
        appearance.settings_ui = settings_ui(editor, &mut problems);
    }
    if let Some(problem) = section(value, "problem", &mut problems) {
        appearance.problem_font_size = font_size(problem, "problem", &mut problems);
    }
    (appearance, problems)
}

// editor・problem の欄。なければ None。オブジェクトでなければ知らせて None
fn section<'a>(value: &'a Value, name: &str, problems: &mut Vec<String>) -> Option<&'a Value> {
    match value.get(name) {
        None => None,
        Some(section) if section.is_object() => Some(section),
        Some(_) => {
            problems.push(name.to_string());
            None
        }
    }
}

// 入切。なければ true
fn flag(section: &Value, key: &str, prefix: &str, problems: &mut Vec<String>) -> bool {
    match section.get(key) {
        None => true,
        Some(Value::Bool(on)) => *on,
        Some(_) => {
            problems.push(format!("{prefix}.{key}（true か false にしてください）"));
            true
        }
    }
}

// 設定の画面の形（Phase 26）。なければ dialog。"dialog"・"editor" でなければ知らせて dialog
fn settings_ui(editor: &Value, problems: &mut Vec<String>) -> SettingsUi {
    match editor.get("settingsUi") {
        None => SettingsUi::Dialog,
        Some(Value::String(value)) if value == "dialog" => SettingsUi::Dialog,
        Some(Value::String(value)) if value == "editor" => SettingsUi::Editor,
        Some(_) => {
            problems.push("editor.settingsUi（dialog か editor にしてください）".to_string());
            SettingsUi::Dialog
        }
    }
}

// 文字の大きさ。なければ既定。8〜32 の整数でなければ知らせて既定
fn font_size(section: &Value, prefix: &str, problems: &mut Vec<String>) -> u32 {
    match section.get("fontSize") {
        None => DEFAULT_FONT_SIZE,
        Some(size) => match size.as_u64() {
            Some(size) if (MIN_FONT_SIZE as u64..=MAX_FONT_SIZE as u64).contains(&size) => {
                size as u32
            }
            _ => {
                problems.push(format!(
                    "{prefix}.fontSize（{MIN_FONT_SIZE}〜{MAX_FONT_SIZE} の整数にしてください）"
                ));
                DEFAULT_FONT_SIZE
            }
        },
    }
}

// 読み込みの結果
#[derive(Debug, PartialEq)]
pub enum Loaded<T> {
    // ファイルがなかった（初めての起動）
    Missing,
    Ok(T),
    // 読めなかったので退避した。退避先のパス
    Broken(PathBuf),
}

// Windows には Unix のパーミッション（0700・0600）がない。Unix の DirBuilderExt・OpenOptionsExt の mode と
// 同じ名前で何もしないものを置き、Unix と同じ書き方のまま動くようにする。アプリのフォルダ（%APPDATA% の下）は
// 利用者だけが読み書きできる ACL になっていると思われる（推測。未確認。docs/windows-port-plan.md 3.3）
#[cfg(windows)]
trait ModeShim {
    fn mode(&mut self, mode: u32) -> &mut Self;
}

#[cfg(windows)]
impl ModeShim for fs::DirBuilder {
    fn mode(&mut self, _mode: u32) -> &mut Self {
        self
    }
}

#[cfg(windows)]
impl ModeShim for fs::OpenOptions {
    fn mode(&mut self, _mode: u32) -> &mut Self {
        self
    }
}

// アプリのフォルダを作る（所有者だけが読み書きできる 0700）
pub fn ensure_dir(dir: &Path) -> Result<(), String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|_| "アプリのフォルダを作れません".to_string())
}

// 同じパスへの保存を、IDE の中で 1 つずつにするためのロック（Windows 移植の段階 2 S10d。Windows だけ）。
// Windows では、自分のスレッドどうしが同じファイルを同時に置き換えると、名前の変更が失敗しうる（Unix の名前の変更は
// 同時でも失敗しないので、Unix では使わない）。
// - 鍵は、渡されたパスの形のまま（canonicalize しない。呼び出し側は、アプリのフォルダなどに決まった名前をつないだパスを渡す）
// - 限界：同じファイルを別の書き方（相対パスと絶対パス、大文字と小文字、`\\?\` の有無、`/` と `\` など）で渡すと、
//   別のロックになって 1 つずつにならない
// - IDE の外のもの（ウイルス対策など）が開いているときには効かない（そのときの案内は win::rename_replacing）
// - 鍵は消さない（保存するファイルは決まった数なので増え続けない）
#[cfg(windows)]
fn save_lock(path: &Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    use std::collections::HashMap;
    use std::sync::{Arc, LazyLock, Mutex, PoisonError};
    static LOCKS: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> =
        LazyLock::new(Default::default);
    let mut locks = LOCKS.lock().unwrap_or_else(PoisonError::into_inner);
    locks.entry(path.to_path_buf()).or_default().clone()
}

// W3：同じフォルダの一時ファイルに書き、sync_all で確定させ、名前の変更で置き換える（D-036）。
// 権限は 0600（D-041）。OS のクラッシュ・電源断に対する完全な耐久性は保証しない
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path
        .parent()
        .ok_or_else(|| "保存先が不正です".to_string())?;
    ensure_dir(dir)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // 同じファイルへの書き込みが同時に起きても混ざらないように、書くたびに進む番号も入れる（Phase 10 作業 14）
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(".{name}.tmp-{}-{serial}", std::process::id()));
    // Windows：同じパスへの保存は 1 つずつ（save_lock。段階 2 S10d）
    #[cfg(windows)]
    let lock = save_lock(path);
    #[cfg(windows)]
    let _guard = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // 失敗したら、どの段階か（と OS のエラー）を返す（Windows 移植の段階 2 S10c。同時の保存の失敗の原因を調べる）
    let result = (|| -> Result<(), (&str, std::io::Error)> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|error| ("一時ファイルを作る", error))?;
        // すでにあった一時ファイルの権限も 0600 にそろえる
        #[cfg(unix)]
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|error| ("一時ファイルの権限", error))?;
        file.write_all(bytes)
            .map_err(|error| ("一時ファイルに書く", error))?;
        file.sync_all()
            .map_err(|error| ("一時ファイルを確定する", error))?;
        // Windows では、同時に置き換えていると失敗するので、少し待って試し直す（win.rs。Windows 移植の段階 1 C7）
        #[cfg(windows)]
        drop(file);
        #[cfg(windows)]
        return crate::win::rename_replacing(&tmp, path)
            .map_err(|error| ("名前を変えて置き換える", error));
        #[cfg(unix)]
        return fs::rename(&tmp, path).map_err(|error| ("名前を変えて置き換える", error));
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|(step, error)| format!("設定を保存できません（{step}：{error}）"))
}

// 退避したファイルを、種類ごとに残す数（新しいものから。Phase 10 作業 15。D-173）
const BACKUPS_KEPT: usize = 5;

// 読めないファイルを別名で退避する（例：state.broken-1792130000.json。同じ秒なら -1・-2 を付ける）。
// 同じ種類の退避が BACKUPS_KEPT を超えたら、古いものから消す（IDE が作った退避だけ）
fn move_aside(path: &Path) -> Result<PathBuf, String> {
    move_aside_as(path, "broken").map_err(|_| "読めない設定ファイルを退避できません".to_string())
}

// 置き換える前のファイルを別名で退避する（例：snippets.backup-1792130000.json。Phase 13 作業 2。D-187）。
// 残す数は、読めないファイルの退避と同じ（種類ごとに BACKUPS_KEPT）
pub fn back_up(path: &Path) -> Result<PathBuf, String> {
    move_aside_as(path, "backup")
}

// path を stem.<label>-<秒>[-<番号>].json に移し、同じ種類の古い退避を消す
fn move_aside_as(path: &Path, label: &str) -> Result<PathBuf, String> {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut backup = path.with_file_name(format!("{stem}.{label}-{secs}.json"));
    let mut serial = 0;
    while fs::symlink_metadata(&backup).is_ok() {
        serial += 1;
        backup = path.with_file_name(format!("{stem}.{label}-{secs}-{serial}.json"));
    }
    fs::rename(path, &backup).map_err(|_| "ファイルを退避できません".to_string())?;
    prune_backups(path, &stem, label);
    Ok(backup)
}

// stem.<label>-<秒>[-<番号>].json のうち、新しい BACKUPS_KEPT 個だけを残す
fn prune_backups(path: &Path, stem: &str, label: &str) {
    let Some(dir) = path.parent() else {
        return;
    };
    let prefix = format!("{stem}.{label}-");
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut backups: Vec<((u64, u64), PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rest = name.strip_prefix(&prefix)?.strip_suffix(".json")?;
            let (secs, serial) = rest.split_once('-').unwrap_or((rest, "0"));
            let key = (secs.parse().ok()?, serial.parse().ok()?);
            entry.path().is_file().then(|| (key, entry.path()))
        })
        .collect();
    backups.sort();
    let excess = backups.len().saturating_sub(BACKUPS_KEPT);
    for (_, old) in backups.into_iter().take(excess) {
        let _ = fs::remove_file(old);
    }
}

// JSON として読めて、版が今のものなら、その中身
fn versioned(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .filter(|value| value.get("version").and_then(Value::as_u64) == Some(VERSION as u64))
}

// JSON のファイルを読む。なければ Missing。JSON として読めない、版が違う、形が違うときは退避して Broken（D-039）
pub(crate) fn load_json<T>(
    path: &Path,
    parse: impl FnOnce(Value) -> Option<T>,
) -> Result<Loaded<T>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Loaded::Missing),
        Err(_) => return Err("設定ファイルを読めません".to_string()),
    };
    match versioned(&bytes).and_then(parse) {
        Some(value) => Ok(Loaded::Ok(value)),
        None => Ok(Loaded::Broken(move_aside(path)?)),
    }
}

pub fn load_state(dir: &Path) -> Result<Loaded<SavedState>, String> {
    load_json(&dir.join(STATE_FILE), |value| {
        serde_json::from_value(value).ok()
    })
}

pub fn save_state(dir: &Path, state: &SavedState) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(state).map_err(|_| "設定を保存できません".to_string())?;
    write_atomic(&dir.join(STATE_FILE), &bytes)
}

// 信頼の記録（D-128）。folders は信頼したフォルダ、denied は「信頼しない」を選んだフォルダ（Phase 10 作業 12。
// 次からは聞かない。D-172）。パスは canonicalize 済みのもので、完全に同じものだけに当てはめる
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrustRecord {
    pub folders: Vec<PathBuf>,
    pub denied: Vec<PathBuf>,
}

fn paths_of(value: &Value) -> Option<Vec<PathBuf>> {
    value
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(PathBuf::from))
        .collect()
}

// 読めないときは退避する（呼び出し側は何も信頼していないものとして扱う）。denied はなくてよい（前の版の記録）
pub fn load_trusted(dir: &Path) -> Result<Loaded<TrustRecord>, String> {
    load_json(&dir.join(TRUSTED_FILE), |value| {
        let folders = paths_of(value.get("folders")?)?;
        let denied = match value.get("denied") {
            None => Vec::new(),
            Some(denied) => paths_of(denied)?,
        };
        Some(TrustRecord { folders, denied })
    })
}

pub fn save_trusted(dir: &Path, record: &TrustRecord) -> Result<(), String> {
    // UTF-8 で書けないパスは記録できない（その作業領域は開くたびに確かめる）
    let strings = |paths: &[PathBuf]| -> Vec<String> {
        paths
            .iter()
            .filter_map(|path| path.to_str().map(str::to_string))
            .collect()
    };
    let value = serde_json::json!({
        "version": VERSION,
        "folders": strings(&record.folders),
        "denied": strings(&record.denied),
    });
    let bytes =
        serde_json::to_vec_pretty(&value).map_err(|_| "設定を保存できません".to_string())?;
    write_atomic(&dir.join(TRUSTED_FILE), &bytes)
}

// settings.json のキー割り当てと見た目。正しくない割り当て・項目は、それだけを使わずに知らせる（D-052 の保留事項・D-159）
#[derive(Debug, PartialEq)]
pub struct LoadedSettings {
    // key が空のものは「割り当てなし」（D-159）
    pub key_bindings: Vec<KeyBinding>,
    // 読めなかった割り当て（JSON の文字列）
    pub invalid: Vec<String>,
    pub appearance: Appearance,
    pub submit: SubmitSettings,
    pub notify: NotifySettings,
    // 過去問（Phase 24）
    pub past: PastSettings,
    // 追跡するユーザー（Phase 31）
    pub follow: FollowSettings,
    pub problem: ProblemSettings,
    pub cpp: CppSettings,
    pub python: PythonSettings,
    // Windows：言語サーバーの実行ファイルのパス（段階 4 T6）
    #[cfg(windows)]
    pub lsp_paths: LspPaths,
    // 読めなかった見た目・提出・問題文の欄・C++・Python の項目
    pub appearance_problems: Vec<String>,
}

// keyBindings はなくてもよい（書いていないコマンドは既定の割り当て）。あるのに一覧でなければ、読めないファイルとする
fn parse_settings(value: Value) -> Option<LoadedSettings> {
    let items = match value.get("keyBindings") {
        None => Vec::new(),
        Some(items) => items.as_array()?.clone(),
    };
    let mut key_bindings = Vec::new();
    let mut invalid = Vec::new();
    for item in items {
        match serde_json::from_value::<KeyBinding>(item.clone()) {
            Ok(binding) => key_bindings.push(binding),
            _ => invalid.push(item.to_string()),
        }
    }
    let (appearance, mut appearance_problems) = parse_appearance(&value);
    let submit = parse_submit(&value, &mut appearance_problems);
    let notify = parse_notify(&value, &mut appearance_problems);
    let past = parse_past(&value, &mut appearance_problems);
    let follow = parse_follow(&value, &mut appearance_problems);
    let problem = parse_problem_settings(&value, &mut appearance_problems);
    let cpp = parse_cpp_settings(&value, &mut appearance_problems);
    let python = parse_python_settings(&value, &mut appearance_problems);
    #[cfg(windows)]
    let lsp_paths = parse_lsp_paths(&value, &mut appearance_problems);
    Some(LoadedSettings {
        key_bindings,
        invalid,
        appearance,
        submit,
        notify,
        past,
        follow,
        problem,
        cpp,
        python,
        #[cfg(windows)]
        lsp_paths,
        appearance_problems,
    })
}

pub fn load_settings(dir: &Path) -> Result<Loaded<LoadedSettings>, String> {
    load_json(&dir.join(SETTINGS_FILE), parse_settings)
}

// 窓に戻ったときの読み直し（D-159）。退避はしない。なければ Ok(None)。
// 読めない（書いている途中で崩れているなど）ときは Err で、呼び出し側は今の設定のまま使う
pub fn reread_settings(dir: &Path) -> Result<Option<LoadedSettings>, String> {
    let bytes = match fs::read(dir.join(SETTINGS_FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("settings.json を読めません".to_string()),
    };
    versioned(&bytes)
        .and_then(parse_settings)
        .map(Some)
        .ok_or_else(|| {
            format!(
                "settings.json を読めません（JSON の誤り、版が {VERSION} でない、または keyBindings が一覧でない）。今の設定のまま使います"
            )
        })
}

// settings.json の更新日時と大きさ。窓に戻ったときに、変わったかを比べる（D-159）。なければ None
pub fn settings_stamp(dir: &Path) -> Option<(SystemTime, u64)> {
    let metadata = fs::metadata(dir.join(SETTINGS_FILE)).ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

// 設定の画面の保存（作業 6b。D-159）。今のファイルの keyBindings・colors と、editor・problem・submit・notify・python の
// 設定の画面で扱う項目だけを入れ替え、ほかの項目は残す（python は interpreter だけ。処理系のパスは残す。Phase 19 作業 3。D-221）。読めないファイル（JSON の誤り・版の違い）には書かない
pub fn write_settings(
    dir: &Path,
    key_bindings: &[KeyBinding],
    appearance: &Appearance,
    submit: &SubmitSettings,
    notify: &NotifySettings,
    problem_settings: &ProblemSettings,
    interpreter: Interpreter,
) -> Result<(), String> {
    let path = dir.join(SETTINGS_FILE);
    let mut value = match fs::read(&path) {
        Ok(bytes) => versioned(&bytes).filter(Value::is_object).ok_or_else(|| {
            "settings.json を読めないので、保存しません。テキストエディタで直してから、もう一度保存してください"
                .to_string()
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(_) => return Err("settings.json を読めません".to_string()),
    };
    let editor = serde_json::json!({
        "indentRainbow": appearance.indent_rainbow,
        "fullWidthSpace": appearance.full_width_space,
        "errorLens": appearance.error_lens,
        "breadcrumbs": appearance.breadcrumbs,
        "fontSize": appearance.editor_font_size,
        // Phase 26：設定の画面の形
        "settingsUi": appearance.settings_ui,
    });
    let problem = serde_json::json!({
        "fontSize": appearance.problem_font_size,
        "buttons": problem_settings.buttons,
        "mainLoop": problem_settings.main_loop,
        "fillInput": problem_settings.fill_input,
        "language": problem_settings.language,
    });
    // 読むときと同じ決まりで確かめる（画面が確かめたものでも、範囲の外の値・知らない名前などは書かない）
    let checked = serde_json::json!({
        "colors": appearance.colors,
        "editor": editor,
        "problem": problem,
    });
    let (_, mut problems) = parse_appearance(&checked);
    parse_problem_settings(&checked, &mut problems);
    if !problems.is_empty() || key_bindings.iter().any(|binding| binding.key.len() > 32) {
        return Err(format!(
            "保存できない値があるので、保存しません：{}",
            problems.join("、")
        ));
    }
    let object = value
        .as_object_mut()
        .ok_or_else(|| "settings.json を読めません".to_string())?;
    object.insert("version".to_string(), VERSION.into());
    object.insert(
        "keyBindings".to_string(),
        serde_json::to_value(key_bindings).map_err(|_| "設定を保存できません".to_string())?,
    );
    object.insert(
        "colors".to_string(),
        serde_json::to_value(&appearance.colors).map_err(|_| "設定を保存できません".to_string())?,
    );
    merge_section(object, "editor", editor);
    merge_section(object, "problem", problem);
    merge_section(
        object,
        "submit",
        serde_json::json!({
            "testBeforeSubmit": submit.test_before_submit,
            "confirmDialog": submit.confirm_dialog,
        }),
    );
    merge_section(
        object,
        "notify",
        serde_json::json!({
            "judge": notify.judge,
            "contestStart": notify.contest_start,
        }),
    );
    merge_section(
        object,
        "python",
        serde_json::json!({ "interpreter": interpreter }),
    );
    let bytes =
        serde_json::to_vec_pretty(&value).map_err(|_| "設定を保存できません".to_string())?;
    write_atomic(&path, &bytes)
}

// 設定の画面の保存のうち、過去問の AtCoder の ID（Phase 24）。atcoderProblems.user だけを入れ替え、ほかの項目は残す。
// 形の違う ID は書かない（知らせる文に値を入れない）。読めないファイルには書かない
pub fn write_past_settings(dir: &Path, past: &PastSettings) -> Result<(), String> {
    if !past.user.is_empty() && !crate::atcoder_problems::valid_user(&past.user) {
        return Err(
            "AtCoder の ID の形が違うので、保存しません（英数字と _ で、16 文字まで）".to_string(),
        );
    }
    let path = dir.join(SETTINGS_FILE);
    let mut value = match fs::read(&path) {
        Ok(bytes) => versioned(&bytes).filter(Value::is_object).ok_or_else(|| {
            "settings.json を読めないので、保存しません。テキストエディタで直してから、もう一度保存してください"
                .to_string()
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            serde_json::json!({ "version": VERSION })
        }
        Err(_) => return Err("settings.json を読めません".to_string()),
    };
    let object = value
        .as_object_mut()
        .ok_or_else(|| "settings.json を読めません".to_string())?;
    merge_section(
        object,
        "atcoderProblems",
        serde_json::json!({ "user": past.user }),
    );
    let bytes =
        serde_json::to_vec_pretty(&value).map_err(|_| "設定を保存できません".to_string())?;
    write_atomic(&path, &bytes)
}

// 設定の画面の保存のうち、追跡するユーザー（Phase 31）。standings.follow だけを入れ替え、ほかの項目は残す。
// 形の違う ID・31 人以上は書かない（知らせる文に値を入れない）。大文字と小文字だけが違う ID は 1 つにまとめる。読めないファイルには書かない
pub fn write_follow_settings(dir: &Path, follow: &FollowSettings) -> Result<(), String> {
    check_follow_settings(follow)?;
    let path = dir.join(SETTINGS_FILE);
    let mut value = match fs::read(&path) {
        Ok(bytes) => versioned(&bytes).filter(Value::is_object).ok_or_else(|| {
            "settings.json を読めないので、保存しません。テキストエディタで直してから、もう一度保存してください"
                .to_string()
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            serde_json::json!({ "version": VERSION })
        }
        Err(_) => return Err("settings.json を読めません".to_string()),
    };
    let object = value
        .as_object_mut()
        .ok_or_else(|| "settings.json を読めません".to_string())?;
    merge_section(
        object,
        "standings",
        serde_json::json!({ "follow": distinct_users(&follow.follow) }),
    );
    let bytes =
        serde_json::to_vec_pretty(&value).map_err(|_| "設定を保存できません".to_string())?;
    write_atomic(&path, &bytes)
}

// 保存してよい追跡するユーザーか（形の違う ID がない・30 人まで。大文字と小文字だけが違うものは 1 人と数える）。文に値を入れない
pub fn check_follow_settings(follow: &FollowSettings) -> Result<(), String> {
    if !follow
        .follow
        .iter()
        .all(|user| crate::atcoder_problems::valid_user(user))
    {
        return Err(
            "追跡するユーザーに形の違う ID があるので、保存しません（英数字と _ で、16 文字まで）"
                .to_string(),
        );
    }
    if distinct_users(&follow.follow).len() > MAX_FOLLOW {
        return Err(format!(
            "追跡するユーザーは {MAX_FOLLOW} 人までです。保存しません"
        ));
    }
    Ok(())
}

// editor・problem の欄の項目を入れ替える。欄にほかの項目があれば残す（オブジェクトでなければ置き換える）
fn merge_section(object: &mut serde_json::Map<String, Value>, name: &str, items: Value) {
    match object.get_mut(name) {
        Some(Value::Object(section)) => {
            if let Value::Object(items) = items {
                section.extend(items);
            }
        }
        _ => {
            object.insert(name.to_string(), items);
        }
    }
}

// 初めての起動のときに、既定の内容の settings.json を作る（利用者が書き換えられるように）
pub fn write_default_settings(dir: &Path) -> Result<(), String> {
    let value = serde_json::json!({
        "version": VERSION,
        "keyBindings": default_key_bindings(),
        "colors": {},
        "editor": { "indentRainbow": true, "fullWidthSpace": true, "errorLens": true, "breadcrumbs": true, "fontSize": DEFAULT_FONT_SIZE },
        "problem": {
            "fontSize": DEFAULT_FONT_SIZE,
            "buttons": ProblemSettings::default().buttons,
            "mainLoop": false,
            "fillInput": false,
            "language": "rust",
        },
        "submit": { "testBeforeSubmit": true, "confirmDialog": true },
        "notify": { "judge": false, "contestStart": false },
        "atcoderProblems": { "user": "" },
        "standings": { "follow": [] },
        "cpp": { "compiler": "" },
        "python": { "interpreter": "cpython", "cpython": "", "pypy": "" },
    });
    let bytes =
        serde_json::to_vec_pretty(&value).map_err(|_| "設定を保存できません".to_string())?;
    write_atomic(&dir.join(SETTINGS_FILE), &bytes)
}

// 単一起動（D-040）。アプリのフォルダのロック用のファイルに排他のロックをかける。
// 取れたら Some(ファイル)。プロセスが終わるまで持ち続ける。ほかのプロセスが持っていれば None
pub fn acquire_instance_lock(dir: &Path) -> Result<Option<fs::File>, String> {
    ensure_dir(dir)?;
    let file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join(LOCK_FILE))
        .map_err(|_| "ロック用のファイルを開けません".to_string())?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(_) => Err("ロックを取れません".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "atcoder-studio-storage-{}-{}",
                name,
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            TempDir(path.join("app"))
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            if let Some(parent) = self.0.parent() {
                let _ = fs::remove_dir_all(parent);
            }
        }
    }

    fn sample_state() -> SavedState {
        SavedState {
            version: VERSION,
            layout: Layout {
                sidebar_width: 300.0,
                sidebar_visible: true,
                right_width: 400.0,
                right_visible: false,
                bottom_ratio: 0.25,
                bottom_visible: true,
                bottom_right_ratio: 0.375,
                bottom_right_visible: true,
                sidebar_view: "debug".to_string(),
                past_tab_open: true,
                past_tab_active: false,
                settings_tab_open: true,
                settings_tab_active: true,
                past_joi: Some("ho".to_string()),
                bottom_right_width: Some(520.0),
                run_mode: Some("manual".to_string()),
            },
            workspace: Some(PathBuf::from("/tmp/ws")),
            tabs: vec!["src/main.rs".to_string()],
            active_tab: Some("src/main.rs".to_string()),
        }
    }

    #[test]
    fn saves_and_loads_state_with_private_permissions() {
        let dir = TempDir::new("state");
        assert_eq!(load_state(&dir.0), Ok(Loaded::Missing));
        save_state(&dir.0, &sample_state()).unwrap();
        assert_eq!(load_state(&dir.0), Ok(Loaded::Ok(sample_state())));
        // パーミッションは Unix だけ（Windows には 0600・0700 がない）
        #[cfg(unix)]
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        #[cfg(unix)]
        assert_eq!(mode(&dir.0.join(STATE_FILE)), 0o600);
        #[cfg(unix)]
        assert_eq!(mode(&dir.0), 0o700);
        // 一時ファイルは残らない
        let names: Vec<_> = fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![STATE_FILE.to_string()]);
    }

    #[test]
    fn loads_state_without_sidebar_view() {
        // Phase 12 より前の state.json（sidebarView がない）も読め、エクスプローラーになる（D-182）
        let dir = TempDir::new("old-state");
        ensure_dir(&dir.0).unwrap();
        let mut value = serde_json::to_value(sample_state()).unwrap();
        value["layout"]
            .as_object_mut()
            .unwrap()
            .remove("sidebarView");
        fs::write(dir.0.join(STATE_FILE), value.to_string()).unwrap();
        let Ok(Loaded::Ok(state)) = load_state(&dir.0) else {
            panic!("読めない");
        };
        assert_eq!(state.layout.sidebar_view, "files");
    }

    #[test]
    fn loads_state_without_the_past_tab() {
        // Phase 24 より前の state.json（過去問のタブの項目がない）も読め、タブは閉じている
        let dir = TempDir::new("old-state-past");
        ensure_dir(&dir.0).unwrap();
        let mut value = serde_json::to_value(sample_state()).unwrap();
        let layout = value["layout"].as_object_mut().unwrap();
        layout.remove("pastTabOpen");
        layout.remove("pastTabActive");
        fs::write(dir.0.join(STATE_FILE), value.to_string()).unwrap();
        let Ok(Loaded::Ok(state)) = load_state(&dir.0) else {
            panic!("読めない");
        };
        assert!(!state.layout.past_tab_open);
        assert!(!state.layout.past_tab_active);
        assert_eq!(state.layout.sidebar_view, "debug");
    }

    #[test]
    fn loads_state_without_the_settings_tab() {
        // Phase 26 より前の state.json（設定のタブの項目がない）も読め、設定のタブは閉じている。過去問のタブはそのまま
        let dir = TempDir::new("old-state-settings");
        ensure_dir(&dir.0).unwrap();
        let mut value = serde_json::to_value(sample_state()).unwrap();
        let layout = value["layout"].as_object_mut().unwrap();
        assert_eq!(layout["settingsTabOpen"], true);
        assert_eq!(layout["settingsTabActive"], true);
        layout.remove("settingsTabOpen");
        layout.remove("settingsTabActive");
        fs::write(dir.0.join(STATE_FILE), value.to_string()).unwrap();
        let Ok(Loaded::Ok(state)) = load_state(&dir.0) else {
            panic!("読めない");
        };
        assert!(!state.layout.settings_tab_open);
        assert!(!state.layout.settings_tab_active);
        assert!(state.layout.past_tab_open);
    }

    // AC36-01 と F22 の 4：JOI の小分け（pastJoi）を書いて読める。Phase 36 より前の state.json（pastJoi がない）も読め、None になる
    #[test]
    fn loads_state_with_and_without_past_joi() {
        let dir = TempDir::new("state-past-joi");
        save_state(&dir.0, &sample_state()).unwrap();
        let Ok(Loaded::Ok(state)) = load_state(&dir.0) else {
            panic!("読めない");
        };
        assert_eq!(state.layout.past_joi.as_deref(), Some("ho"));
        let mut value = serde_json::to_value(sample_state()).unwrap();
        assert_eq!(value["layout"]["pastJoi"], "ho");
        value["layout"].as_object_mut().unwrap().remove("pastJoi");
        fs::write(dir.0.join(STATE_FILE), value.to_string()).unwrap();
        let Ok(Loaded::Ok(state)) = load_state(&dir.0) else {
            panic!("読めない");
        };
        assert_eq!(state.layout.past_joi, None);
        assert_eq!(state.tabs, vec!["src/main.rs".to_string()]);
    }

    // F22 の 4：pastJoi の形が違っても（文字列でない・空・16 文字を超える）、state.json 全体は読め（退避しない）、pastJoi だけ None になる
    #[test]
    fn reads_a_bad_past_joi_as_none_without_moving_the_state_aside() {
        let long = "y".repeat(17);
        for bad in [
            serde_json::json!(5),
            serde_json::json!(true),
            serde_json::json!(null),
            serde_json::json!({ "kind": "ho" }),
            serde_json::json!(["ho"]),
            serde_json::json!(""),
            serde_json::json!(long),
        ] {
            let dir = TempDir::new("state-bad-past-joi");
            ensure_dir(&dir.0).unwrap();
            let mut value = serde_json::to_value(sample_state()).unwrap();
            value["layout"]["pastJoi"] = bad.clone();
            fs::write(dir.0.join(STATE_FILE), value.to_string()).unwrap();
            let Ok(Loaded::Ok(state)) = load_state(&dir.0) else {
                panic!("読めない：{bad}");
            };
            assert_eq!(state.layout.past_joi, None, "{bad}");
            assert_eq!(state.layout.sidebar_view, "debug", "{bad}");
            assert_eq!(state.tabs, vec!["src/main.rs".to_string()], "{bad}");
            // 退避していない（state.json だけがある）
            let names: Vec<_> = fs::read_dir(&dir.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            assert_eq!(names, vec![STATE_FILE.to_string()], "{bad}");
        }
        // 16 文字までの文字列は、そのまま読む（知らない値かは画面側が確かめる）
        let dir = TempDir::new("state-unknown-past-joi");
        ensure_dir(&dir.0).unwrap();
        let mut value = serde_json::to_value(sample_state()).unwrap();
        value["layout"]["pastJoi"] = serde_json::json!("y".repeat(16));
        fs::write(dir.0.join(STATE_FILE), value.to_string()).unwrap();
        let Ok(Loaded::Ok(state)) = load_state(&dir.0) else {
            panic!("読めない");
        };
        assert_eq!(state.layout.past_joi, Some("y".repeat(16)));
    }

    // S3-14：右下のパネルだけの幅（bottomRightWidth）を書いて読める。前の版の state.json（項目がない）も読め、
    // 項目は書かない（画面は問題文と同じ幅にする）
    #[test]
    fn loads_state_with_and_without_the_bottom_right_width() {
        for width in [serde_json::json!(612.5), serde_json::json!(10000)] {
            let dir = TempDir::new("state-bottom-right-width");
            ensure_dir(&dir.0).unwrap();
            let mut value = serde_json::to_value(sample_state()).unwrap();
            value["layout"]["bottomRightWidth"] = width.clone();
            fs::write(dir.0.join(STATE_FILE), value.to_string()).unwrap();
            let Ok(Loaded::Ok(state)) = load_state(&dir.0) else {
                panic!("読めない：{width}");
            };
            // 書き直しても残る
            save_state(&dir.0, &state).unwrap();
            let saved: serde_json::Value =
                serde_json::from_slice(&fs::read(dir.0.join(STATE_FILE)).unwrap()).unwrap();
            assert_eq!(
                saved["layout"]["bottomRightWidth"].as_f64(),
                width.as_f64(),
                "{width}"
            );
        }
        let dir = TempDir::new("state-no-bottom-right-width");
        ensure_dir(&dir.0).unwrap();
        let mut value = serde_json::to_value(sample_state()).unwrap();
        value["layout"]
            .as_object_mut()
            .unwrap()
            .remove("bottomRightWidth");
        fs::write(dir.0.join(STATE_FILE), value.to_string()).unwrap();
        let Ok(Loaded::Ok(state)) = load_state(&dir.0) else {
            panic!("読めない");
        };
        assert_eq!(state.tabs, vec!["src/main.rs".to_string()]);
        let again = serde_json::to_value(&state).unwrap();
        assert!(again["layout"].get("bottomRightWidth").is_none());
    }

    // Phase 45（F36 の 3）：「実行」の動かし方（runMode）を書いて読める。ない・形が違うときは None になり、
    // state.json 全体は読める（退避しない）
    #[test]
    fn keeps_the_run_mode_and_ignores_bad_values() {
        for (written, expected) in [
            (Some(serde_json::json!("manual")), Some("manual")),
            (None, None),
            (Some(serde_json::json!("input")), None),
            (Some(serde_json::json!(1)), None),
            (Some(serde_json::json!(null)), None),
            (Some(serde_json::json!(["manual"])), None),
        ] {
            let dir = TempDir::new("state-run-mode");
            ensure_dir(&dir.0).unwrap();
            let mut value = serde_json::to_value(sample_state()).unwrap();
            let layout = value["layout"].as_object_mut().unwrap();
            layout.remove("runMode");
            if let Some(written) = &written {
                layout.insert("runMode".to_string(), written.clone());
            }
            fs::write(dir.0.join(STATE_FILE), value.to_string()).unwrap();
            let Ok(Loaded::Ok(state)) = load_state(&dir.0) else {
                panic!("読めない：{written:?}");
            };
            assert_eq!(state.layout.run_mode.as_deref(), expected, "{written:?}");
            save_state(&dir.0, &state).unwrap();
            let saved: serde_json::Value =
                serde_json::from_slice(&fs::read(dir.0.join(STATE_FILE)).unwrap()).unwrap();
            assert_eq!(saved["layout"]["runMode"].as_str(), expected, "{written:?}");
        }
    }

    // S3-14・F32 の 7：bottomRightWidth の形が違っても（数でない・0 以下・10000 より大きい）、state.json 全体は読め（退避しない）、
    // その項目だけを使わない
    #[test]
    fn reads_a_bad_bottom_right_width_as_none_without_moving_the_state_aside() {
        for bad in [
            serde_json::json!("440"),
            serde_json::json!(true),
            serde_json::json!(null),
            serde_json::json!([440]),
            serde_json::json!({ "width": 440 }),
            serde_json::json!(0),
            serde_json::json!(-1),
            serde_json::json!(10000.5),
        ] {
            let dir = TempDir::new("state-bad-bottom-right-width");
            ensure_dir(&dir.0).unwrap();
            let mut value = serde_json::to_value(sample_state()).unwrap();
            value["layout"]["bottomRightWidth"] = bad.clone();
            fs::write(dir.0.join(STATE_FILE), value.to_string()).unwrap();
            let Ok(Loaded::Ok(state)) = load_state(&dir.0) else {
                panic!("読めない：{bad}");
            };
            let again = serde_json::to_value(&state).unwrap();
            assert!(again["layout"].get("bottomRightWidth").is_none(), "{bad}");
            assert_eq!(state.layout.right_width, 400.0, "{bad}");
            assert_eq!(state.tabs, vec!["src/main.rs".to_string()], "{bad}");
            // 退避していない（state.json だけがある）
            let names: Vec<_> = fs::read_dir(&dir.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            assert_eq!(names, vec![STATE_FILE.to_string()], "{bad}");
        }
    }

    #[test]
    fn reads_the_settings_ui() {
        // 書いていなければ設定1（dialog）
        let (appearance, problems) = parse_appearance(&serde_json::json!({ "editor": {} }));
        assert_eq!(appearance.settings_ui, SettingsUi::Dialog);
        assert!(problems.is_empty());
        let (appearance, problems) =
            parse_appearance(&serde_json::json!({ "editor": { "settingsUi": "editor" } }));
        assert_eq!(appearance.settings_ui, SettingsUi::Editor);
        assert!(problems.is_empty(), "{problems:?}");
        let (appearance, problems) =
            parse_appearance(&serde_json::json!({ "editor": { "settingsUi": "dialog" } }));
        assert_eq!(appearance.settings_ui, SettingsUi::Dialog);
        assert!(problems.is_empty(), "{problems:?}");
        // 知らない値・文字でない値は dialog にして知らせる
        for bad in [serde_json::json!("vscode"), serde_json::json!(1)] {
            let (appearance, problems) =
                parse_appearance(&serde_json::json!({ "editor": { "settingsUi": bad } }));
            assert_eq!(appearance.settings_ui, SettingsUi::Dialog);
            assert_eq!(problems.len(), 1, "{problems:?}");
            assert!(problems[0].starts_with("editor.settingsUi"));
        }
        // 画面からの値（JSON の名前）
        assert_eq!(
            serde_json::to_value(SettingsUi::Editor).unwrap(),
            serde_json::json!("editor")
        );
    }

    #[test]
    fn writes_the_settings_ui_but_not_in_the_first_settings() {
        // 初めて作る settings.json には書かない（書かなければ dialog。Phase 26 の決めたこと 11）
        let dir = TempDir::new("settings-ui");
        write_default_settings(&dir.0).unwrap();
        let value: Value =
            serde_json::from_slice(&fs::read(dir.0.join(SETTINGS_FILE)).unwrap()).unwrap();
        assert!(value["editor"].get("settingsUi").is_none());
        // 設定の画面の保存では editor の中に書き、読み直すと同じ値
        let appearance = Appearance {
            settings_ui: SettingsUi::Editor,
            ..Appearance::default()
        };
        write_settings(
            &dir.0,
            &default_key_bindings(),
            &appearance,
            &SubmitSettings::default(),
            &NotifySettings::default(),
            &ProblemSettings::default(),
            Interpreter::Cpython,
        )
        .unwrap();
        let value: Value =
            serde_json::from_slice(&fs::read(dir.0.join(SETTINGS_FILE)).unwrap()).unwrap();
        assert_eq!(value["editor"]["settingsUi"], "editor");
        let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
            panic!("読めるはず");
        };
        assert_eq!(loaded.appearance.settings_ui, SettingsUi::Editor);
    }

    // Phase 43（AC43-17）：全角スペースの強調の入切。書いていない前の settings.json では出す。形が違えば出して知らせる。
    // 設定の画面の保存で書き、ほかの項目は残す
    #[test]
    fn reads_and_writes_the_full_width_space_switch() {
        let read = |editor: Value| parse_appearance(&serde_json::json!({ "editor": editor }));
        let (appearance, problems) = read(serde_json::json!({ "indentRainbow": false }));
        assert!(appearance.full_width_space && problems.is_empty());
        let (appearance, problems) = read(serde_json::json!({ "fullWidthSpace": false }));
        assert!(!appearance.full_width_space && problems.is_empty());
        let (appearance, problems) = read(serde_json::json!({ "fullWidthSpace": 1 }));
        assert!(appearance.full_width_space);
        assert_eq!(
            problems,
            vec!["editor.fullWidthSpace（true か false にしてください）".to_string()]
        );

        let dir = TempDir::new("full-width-space");
        ensure_dir(&dir.0).unwrap();
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "keyBindings": [], "editor": {"other": 1}}"#,
        )
        .unwrap();
        let appearance = Appearance {
            full_width_space: false,
            ..Appearance::default()
        };
        write_settings(
            &dir.0,
            &[],
            &appearance,
            &SubmitSettings::default(),
            &NotifySettings::default(),
            &ProblemSettings::default(),
            Interpreter::Cpython,
        )
        .unwrap();
        let value: Value =
            serde_json::from_slice(&fs::read(dir.0.join(SETTINGS_FILE)).unwrap()).unwrap();
        assert_eq!(value["editor"]["fullWidthSpace"], false);
        assert_eq!(value["editor"]["other"], 1);
        let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
            panic!("読めるはず");
        };
        assert!(!loaded.appearance.full_width_space);
    }

    #[test]
    fn concurrent_writes_do_not_mix() {
        let dir = TempDir::new("concurrent");
        ensure_dir(&dir.0).unwrap();
        let path = dir.0.join("same.json");
        // 同じファイルに、違う中身を同時に何度も書く。どの時点の中身も、どれか 1 つの書き込みの全体になる
        let writers: Vec<_> = (0..8)
            .map(|index| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let content = format!("{index}").repeat(20_000);
                    for _ in 0..20 {
                        write_atomic(&path, content.as_bytes()).unwrap();
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.len(), 20_000);
        let first = text.chars().next().unwrap();
        assert!(text.chars().all(|c| c == first));
        // 一時ファイルは残らない
        let names: Vec<_> = fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["same.json".to_string()]);
    }

    // Windows（段階 2 S10d）：置き換える先をほかが削除の共有を許さずに開いている間は、試し直しを使い切って諦め、
    // ほかのプログラムが使っている可能性を案内する。一時ファイルは残さない
    #[cfg(windows)]
    #[test]
    fn tells_that_another_program_may_hold_the_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = TempDir::new("held");
        ensure_dir(&dir.0).unwrap();
        let path = dir.0.join("held.json");
        fs::write(&path, "old").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let result = write_atomic(&path, b"new");
        drop(held);
        let message = result.unwrap_err();
        assert!(
            message.contains("ほかのプログラム（ウイルス対策など）が使っている可能性があります"),
            "{message}"
        );
        assert!(
            message.contains("os error") && message.contains("回試し直した"),
            "{message}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "old");
        let names: Vec<_> = fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["held.json".to_string()]);
    }

    // Windows（段階 2 S10d）：同じパスへの保存は同じロックで 1 つずつにする。別のパスは別のロック
    #[cfg(windows)]
    #[test]
    fn uses_one_lock_per_path() {
        let a = Path::new(r"C:\app\settings.json");
        let b = Path::new(r"C:\app\state.json");
        assert!(std::sync::Arc::ptr_eq(&save_lock(a), &save_lock(a)));
        assert!(!std::sync::Arc::ptr_eq(&save_lock(a), &save_lock(b)));
    }

    #[test]
    fn moves_broken_or_old_files_aside() {
        let dir = TempDir::new("broken");
        ensure_dir(&dir.0).unwrap();
        fs::write(dir.0.join(STATE_FILE), "{ not json").unwrap();
        let Ok(Loaded::Broken(backup)) = load_state(&dir.0) else {
            panic!("退避されるはず");
        };
        assert!(backup.exists());
        assert!(!dir.0.join(STATE_FILE).exists());
        // 版が違うファイルも退避する
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 99, "keyBindings": []}"#,
        )
        .unwrap();
        assert!(matches!(load_settings(&dir.0), Ok(Loaded::Broken(_))));
    }

    #[test]
    fn keeps_only_the_newest_backups() {
        let dir = TempDir::new("backups");
        ensure_dir(&dir.0).unwrap();
        // 古い退避（秒が小さい）を 6 つと、ほかの種類の退避・利用者のファイルを置く
        for secs in 1..=6 {
            fs::write(dir.0.join(format!("state.broken-{secs}.json")), "x").unwrap();
        }
        fs::write(dir.0.join("settings.broken-1.json"), "x").unwrap();
        fs::write(dir.0.join("state.broken-mine.json"), "x").unwrap();
        fs::write(dir.0.join(STATE_FILE), "{ broken").unwrap();
        let Ok(Loaded::Broken(backup)) = load_state(&dir.0) else {
            panic!("退避されるはず");
        };
        let mut names: Vec<String> = fs::read_dir(&dir.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        // 今の退避と、新しい 4 つ（3〜6）だけが残る。ほかの種類と、形の違う名前は消さない
        let backup_name = backup.file_name().unwrap().to_string_lossy().into_owned();
        let mut expected = vec![
            "settings.broken-1.json".to_string(),
            "state.broken-3.json".to_string(),
            "state.broken-4.json".to_string(),
            "state.broken-5.json".to_string(),
            "state.broken-6.json".to_string(),
            "state.broken-mine.json".to_string(),
            backup_name,
        ];
        expected.sort();
        assert_eq!(names, expected);
        // 同じ秒に 2 回退避しても、前の退避を上書きしない
        fs::write(dir.0.join(STATE_FILE), "{ broken").unwrap();
        let Ok(Loaded::Broken(second)) = load_state(&dir.0) else {
            panic!("退避されるはず");
        };
        assert_ne!(second, backup);
    }

    #[test]
    fn saves_and_loads_trusted_folders() {
        let dir = TempDir::new("trusted");
        assert_eq!(load_trusted(&dir.0), Ok(Loaded::Missing));
        let record = TrustRecord {
            folders: vec![PathBuf::from("/tmp/a"), PathBuf::from("/tmp/b c")],
            denied: vec![PathBuf::from("/tmp/no")],
        };
        save_trusted(&dir.0, &record).unwrap();
        assert_eq!(load_trusted(&dir.0), Ok(Loaded::Ok(record)));
        // 前の版の記録（denied がない）も読める
        fs::write(
            dir.0.join(TRUSTED_FILE),
            r#"{"version": 1, "folders": ["/tmp/a"]}"#,
        )
        .unwrap();
        assert_eq!(
            load_trusted(&dir.0),
            Ok(Loaded::Ok(TrustRecord {
                folders: vec![PathBuf::from("/tmp/a")],
                denied: Vec::new()
            }))
        );
        #[cfg(unix)]
        let mode = fs::metadata(dir.0.join(TRUSTED_FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        #[cfg(unix)]
        assert_eq!(mode, 0o600);
        // 文字列でない要素や、形の違うファイルは退避する（何も信頼していないものとして扱われる）
        for bad in [
            r#"{"version": 1, "folders": ["/tmp/a", 3]}"#,
            r#"{"version": 1, "folders": "/tmp/a"}"#,
            r#"{"version": 1}"#,
            r#"{"version": 1, "folders": [], "denied": [1]}"#,
        ] {
            fs::write(dir.0.join(TRUSTED_FILE), bad).unwrap();
            assert!(
                matches!(load_trusted(&dir.0), Ok(Loaded::Broken(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn keeps_valid_key_bindings_and_reports_invalid_ones() {
        let dir = TempDir::new("settings");
        write_default_settings(&dir.0).unwrap();
        let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
            panic!("読めるはず");
        };
        assert_eq!(loaded.key_bindings, default_key_bindings());
        assert_eq!(loaded.appearance, Appearance::default());
        assert!(loaded.appearance_problems.is_empty());
        // key が空のものは「割り当てなし」として読む（D-159）
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "keyBindings": [
                {"command": "toggleSidebar", "key": "e", "meta": true},
                {"command": "save"},
                {"command": "stepIn", "key": ""},
                {"command": "run", "key": 3}
            ]}"#,
        )
        .unwrap();
        let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
            panic!("読めるはず");
        };
        assert_eq!(loaded.key_bindings.len(), 2);
        assert_eq!(loaded.key_bindings[0].key, "e");
        assert_eq!(
            (
                loaded.key_bindings[1].command.as_str(),
                loaded.key_bindings[1].key.as_str()
            ),
            ("stepIn", "")
        );
        assert_eq!(loaded.invalid.len(), 2);
        // keyBindings がなくても読める（見た目だけを書いた settings.json）
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "editor": {"fontSize": 18}}"#,
        )
        .unwrap();
        let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
            panic!("読めるはず");
        };
        assert!(loaded.key_bindings.is_empty());
        assert_eq!(loaded.appearance.editor_font_size, 18);
        // あるのに一覧でなければ、読めないファイル
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "keyBindings": {}}"#,
        )
        .unwrap();
        assert!(matches!(load_settings(&dir.0), Ok(Loaded::Broken(_))));
    }

    #[test]
    fn reads_appearance_and_reports_bad_items() {
        let (appearance, problems) = parse_appearance(&serde_json::json!({
            "colors": { "indent-rainbow-1": "rgba(255, 255, 64, 0.25)", "syntax-keyword": "#ff8080" },
            "editor": { "indentRainbow": false, "errorLens": true, "breadcrumbs": false, "fontSize": 18 },
            "problem": { "fontSize": 20 }
        }));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(appearance.colors.len(), 2);
        assert_eq!(appearance.colors["syntax-keyword"], "#ff8080");
        assert!(!appearance.indent_rainbow);
        assert!(appearance.error_lens);
        assert!(!appearance.breadcrumbs);
        assert_eq!(
            (appearance.editor_font_size, appearance.problem_font_size),
            (18, 20)
        );
        // 範囲の外・数でない大きさ、真偽でない入切、名前・値の形の違う色は、既定の値にして知らせる
        let long = "a".repeat(MAX_COLOR_VALUE + 1);
        let (appearance, problems) = parse_appearance(&serde_json::json!({
            "colors": { "Bad_Name": "#fff", "fg-default": 3, "bg-base": long, "accent-focus": " ", "fg-strong": "#fff" },
            "editor": { "indentRainbow": "no", "breadcrumbs": 0, "fontSize": 40 },
            "problem": { "fontSize": "大" }
        }));
        assert_eq!(
            appearance.colors.keys().collect::<Vec<_>>(),
            vec!["fg-strong"]
        );
        assert!(appearance.indent_rainbow);
        assert!(appearance.breadcrumbs);
        assert_eq!(
            (appearance.editor_font_size, appearance.problem_font_size),
            (DEFAULT_FONT_SIZE, DEFAULT_FONT_SIZE)
        );
        assert_eq!(problems.len(), 8, "{problems:?}");
        assert!(problems.iter().any(|p| p.starts_with("editor.breadcrumbs")));
        assert!(problems.iter().any(|p| p.starts_with("editor.fontSize")));
        assert!(problems.iter().any(|p| p.starts_with("problem.fontSize")));
        assert!(
            problems
                .iter()
                .any(|p| p.starts_with("editor.indentRainbow"))
        );
        // 範囲の端は使える
        for size in [MIN_FONT_SIZE, MAX_FONT_SIZE] {
            let (appearance, problems) =
                parse_appearance(&serde_json::json!({ "editor": { "fontSize": size } }));
            assert!(problems.is_empty());
            assert_eq!(appearance.editor_font_size, size);
        }
        for size in [MIN_FONT_SIZE - 1, MAX_FONT_SIZE + 1] {
            let (_, problems) =
                parse_appearance(&serde_json::json!({ "editor": { "fontSize": size } }));
            assert_eq!(problems.len(), 1);
        }
        // 欄がオブジェクトでないとき
        let (_, problems) =
            parse_appearance(&serde_json::json!({ "colors": [], "editor": 1, "problem": "x" }));
        assert_eq!(problems.len(), 3);
    }

    #[test]
    fn rereads_settings_without_moving_them_aside() {
        let dir = TempDir::new("reread");
        assert_eq!(reread_settings(&dir.0), Ok(None));
        assert_eq!(settings_stamp(&dir.0), None);
        write_default_settings(&dir.0).unwrap();
        let first = settings_stamp(&dir.0).unwrap();
        let loaded = reread_settings(&dir.0).unwrap().unwrap();
        assert_eq!(loaded.key_bindings, default_key_bindings());
        // 書いている途中で崩れた JSON は、退避せずに Err
        fs::write(dir.0.join(SETTINGS_FILE), "{ \"version\": 1, ").unwrap();
        assert!(reread_settings(&dir.0).is_err());
        assert!(dir.0.join(SETTINGS_FILE).exists());
        let names: Vec<_> = fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![SETTINGS_FILE.to_string()]);
        // 中身が変われば、大きさか更新日時が変わる
        assert_ne!(settings_stamp(&dir.0).unwrap(), first);
    }

    #[test]
    fn writes_only_the_settings_screen_items() {
        let dir = TempDir::new("write");
        ensure_dir(&dir.0).unwrap();
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r##"{"version": 1, "note": "残す", "keyBindings": [], "colors": {"bg-base": "#000"},
                "editor": {"fontSize": 13, "other": 1}, "problem": 5}"##,
        )
        .unwrap();
        let mut appearance = Appearance::default();
        appearance
            .colors
            .insert("syntax-keyword".to_string(), "#ff8080".to_string());
        appearance.indent_rainbow = false;
        appearance.breadcrumbs = false;
        appearance.editor_font_size = 18;
        appearance.problem_font_size = 20;
        let bindings = vec![KeyBinding {
            command: "stepIn".to_string(),
            key: String::new(),
            meta: false,
            ctrl: false,
            alt: false,
            shift: false,
        }];
        write_settings(
            &dir.0,
            &bindings,
            &appearance,
            &SubmitSettings::default(),
            &NotifySettings::default(),
            &ProblemSettings::default(),
            Interpreter::Cpython,
        )
        .unwrap();
        let value: Value =
            serde_json::from_slice(&fs::read(dir.0.join(SETTINGS_FILE)).unwrap()).unwrap();
        // 知らない項目と、editor の中のほかの項目は残る。colors は送ったものだけになる
        assert_eq!(value["note"], "残す");
        assert_eq!(value["editor"]["other"], 1);
        assert_eq!(
            value["colors"],
            serde_json::json!({"syntax-keyword": "#ff8080"})
        );
        let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
            panic!("読めるはず");
        };
        assert_eq!(loaded.key_bindings, bindings);
        assert_eq!(loaded.appearance, appearance);
        assert!(loaded.appearance_problems.is_empty());
        #[cfg(unix)]
        let mode = fs::metadata(dir.0.join(SETTINGS_FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        #[cfg(unix)]
        assert_eq!(mode, 0o600);
        // 範囲の外の大きさは書かない
        let mut bad = appearance.clone();
        bad.editor_font_size = 40;
        assert!(
            write_settings(
                &dir.0,
                &bindings,
                &bad,
                &SubmitSettings::default(),
                &NotifySettings::default(),
                &ProblemSettings::default(),
                Interpreter::Cpython
            )
            .is_err()
        );
        assert_eq!(load_settings(&dir.0), Ok(Loaded::Ok(loaded)));
        // 読めないファイルには書かない（直してもらう）。ファイルはそのまま
        fs::write(dir.0.join(SETTINGS_FILE), "{ broken").unwrap();
        assert!(
            write_settings(
                &dir.0,
                &bindings,
                &appearance,
                &SubmitSettings::default(),
                &NotifySettings::default(),
                &ProblemSettings::default(),
                Interpreter::Cpython
            )
            .is_err()
        );
        assert_eq!(fs::read(dir.0.join(SETTINGS_FILE)).unwrap(), b"{ broken");
        // なければ作る
        fs::remove_file(dir.0.join(SETTINGS_FILE)).unwrap();
        write_settings(
            &dir.0,
            &bindings,
            &appearance,
            &SubmitSettings::default(),
            &NotifySettings::default(),
            &ProblemSettings::default(),
            Interpreter::Cpython,
        )
        .unwrap();
        assert!(matches!(load_settings(&dir.0), Ok(Loaded::Ok(_))));
    }

    #[test]
    fn reads_and_writes_submit_settings() {
        let dir = TempDir::new("submit");
        // なければ・読めなければ、確かめる側（両方 true）
        assert_eq!(submit_settings(&dir.0), SubmitSettings::default());
        assert!(
            SubmitSettings::default().test_before_submit
                && SubmitSettings::default().confirm_dialog
        );
        ensure_dir(&dir.0).unwrap();
        fs::write(dir.0.join(SETTINGS_FILE), "{ broken").unwrap();
        assert_eq!(submit_settings(&dir.0), SubmitSettings::default());
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "submit": {"testBeforeSubmit": false, "confirmDialog": "no"}}"#,
        )
        .unwrap();
        let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
            panic!("読めるはず");
        };
        assert_eq!(
            loaded.submit,
            SubmitSettings {
                test_before_submit: false,
                confirm_dialog: true
            }
        );
        assert_eq!(loaded.appearance_problems.len(), 1);
        // 書いて読み直す（ほかの項目は残る）
        let submit = SubmitSettings {
            test_before_submit: true,
            confirm_dialog: false,
        };
        write_settings(
            &dir.0,
            &[],
            &Appearance::default(),
            &submit,
            &NotifySettings::default(),
            &ProblemSettings::default(),
            Interpreter::Cpython,
        )
        .unwrap();
        assert_eq!(submit_settings(&dir.0), submit);
        // 初めての起動で作る settings.json にも書く
        write_default_settings(&dir.0).unwrap();
        assert_eq!(submit_settings(&dir.0), SubmitSettings::default());
    }

    // Phase 22：通知の設定。書いていない・読めないときは通知しない（false）
    #[test]
    fn reads_and_writes_notify_settings() {
        let dir = TempDir::new("notify");
        let off = NotifySettings {
            judge: false,
            contest_start: false,
        };
        assert_eq!(NotifySettings::default(), off);
        assert_eq!(notify_settings(&dir.0), off);
        ensure_dir(&dir.0).unwrap();
        fs::write(dir.0.join(SETTINGS_FILE), "{ broken").unwrap();
        assert_eq!(notify_settings(&dir.0), off);
        // 片方だけ書いてある（書いていない方は false）
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "notify": {"judge": true}}"#,
        )
        .unwrap();
        assert_eq!(
            notify_settings(&dir.0),
            NotifySettings {
                judge: true,
                contest_start: false
            }
        );
        // 片方だけ書いてある・片方が読めない
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "notify": {"judge": true, "contestStart": "yes"}}"#,
        )
        .unwrap();
        let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
            panic!("読めるはず");
        };
        assert_eq!(
            loaded.notify,
            NotifySettings {
                judge: true,
                contest_start: false
            }
        );
        assert_eq!(
            loaded.appearance_problems,
            vec!["notify.contestStart（true か false にしてください）".to_string()]
        );
        // notify がオブジェクトでなければ、読めない項目として知らせる
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "notify": true, "submit": {"testBeforeSubmit": true}}"#,
        )
        .unwrap();
        let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
            panic!("読めるはず");
        };
        assert_eq!(loaded.notify, off);
        assert_eq!(loaded.appearance_problems, vec!["notify".to_string()]);
        // 書いて読み直す。notify の欄のほかの項目と、ほかの欄は残る
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "notify": {"judge": true, "extra": 1}, "standings": {"follow": []}}"#,
        )
        .unwrap();
        let notify = NotifySettings {
            judge: false,
            contest_start: true,
        };
        write_settings(
            &dir.0,
            &[],
            &Appearance::default(),
            &SubmitSettings::default(),
            &notify,
            &ProblemSettings::default(),
            Interpreter::Cpython,
        )
        .unwrap();
        assert_eq!(notify_settings(&dir.0), notify);
        let written: Value =
            serde_json::from_slice(&fs::read(dir.0.join(SETTINGS_FILE)).unwrap()).unwrap();
        assert_eq!(written["notify"]["extra"], 1);
        assert_eq!(written["notify"]["contestStart"], true);
        assert!(written["standings"].is_object());
        // 初めての起動で作る settings.json には、どちらも false で書く
        write_default_settings(&dir.0).unwrap();
        let written: Value =
            serde_json::from_slice(&fs::read(dir.0.join(SETTINGS_FILE)).unwrap()).unwrap();
        assert_eq!(written["notify"]["judge"], false);
        assert_eq!(written["notify"]["contestStart"], false);
        assert_eq!(notify_settings(&dir.0), off);
    }

    // Phase 24（F8 の 3 の (c)・14）：過去問の AtCoder の ID（偽の ID）。形の違う ID は使わず、知らせる文に値を入れない
    #[test]
    fn reads_and_writes_the_atcoder_problems_user() {
        let dir = TempDir::new("past");
        assert_eq!(past_settings(&dir.0), PastSettings::default());
        ensure_dir(&dir.0).unwrap();
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "atcoderProblems": {"user": "fake_user"}}"#,
        )
        .unwrap();
        assert_eq!(past_settings(&dir.0).user, "fake_user");
        for bad in [
            r#""fake\nuser""#,
            r#""fake&user""#,
            r#""fake\"user""#,
            r#""fake\\user""#,
            r#""abcdefghijklmnopq""#,
            "1",
        ] {
            fs::write(
                dir.0.join(SETTINGS_FILE),
                format!(r#"{{"version": 1, "atcoderProblems": {{"user": {bad}}}}}"#),
            )
            .unwrap();
            let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
                panic!("読めるはず：{bad}");
            };
            assert_eq!(loaded.past, PastSettings::default(), "{bad}");
            assert_eq!(
                loaded.appearance_problems,
                vec!["atcoderProblems.user（英数字と _ で、16 文字まで）".to_string()]
            );
        }
        // 書く：atcoderProblems.user だけを入れ替え、ほかは残す
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "atcoderProblems": {"user": "", "extra": 1}, "notify": {"judge": true}}"#,
        )
        .unwrap();
        write_past_settings(
            &dir.0,
            &PastSettings {
                user: "other_user".to_string(),
            },
        )
        .unwrap();
        assert_eq!(past_settings(&dir.0).user, "other_user");
        let written: Value =
            serde_json::from_slice(&fs::read(dir.0.join(SETTINGS_FILE)).unwrap()).unwrap();
        assert_eq!(written["atcoderProblems"]["extra"], 1);
        assert_eq!(written["notify"]["judge"], true);
        // 形の違う ID は書かない（文に値を入れない）
        let error = write_past_settings(
            &dir.0,
            &PastSettings {
                user: "a&b".to_string(),
            },
        )
        .unwrap_err();
        assert!(!error.contains("a&b"), "{error}");
        assert_eq!(past_settings(&dir.0).user, "other_user");
        // 空にできる
        write_past_settings(&dir.0, &PastSettings::default()).unwrap();
        assert_eq!(past_settings(&dir.0).user, "");
        // 初めての起動で作る settings.json は空
        write_default_settings(&dir.0).unwrap();
        assert_eq!(past_settings(&dir.0).user, "");
    }

    // Phase 31（AC31-01。13 章の決めたこと 11）：追跡するユーザー（偽の ID）。形の違う ID と 31 人目からは使わず、
    // 知らせる文に値を入れない。大文字と小文字だけが違う ID は 1 つにまとめる
    #[test]
    fn reads_and_writes_the_followed_users() {
        let dir = TempDir::new("follow");
        assert_eq!(follow_settings(&dir.0), FollowSettings::default());
        ensure_dir(&dir.0).unwrap();
        let read = |text: &str| parse_settings(serde_json::from_str(text).unwrap()).unwrap();
        let follow = |names: &[&str]| FollowSettings {
            follow: names.iter().map(|name| name.to_string()).collect(),
        };
        // 読む：形の正しいものだけを、書いた順に。大文字と小文字だけが違うものは先のもの
        let loaded = read(
            r#"{"version": 1, "standings": {"follow": ["fake_a", "fake&bad", "Fake_B", "FAKE_A", 3, "fake_b", "abcdefghijklmnopq", "fake_c"]}}"#,
        );
        assert_eq!(loaded.follow, follow(&["fake_a", "Fake_B", "fake_c"]));
        assert_eq!(
            loaded.appearance_problems,
            vec![
                "standings.follow（形の正しくない ID は使いません。英数字と _ で、16 文字まで）"
                    .to_string()
            ]
        );
        assert!(
            !loaded.appearance_problems.join("").contains("fake&bad"),
            "{:?}",
            loaded.appearance_problems
        );
        // 30 人まで（31 人目からは使わず、知らせる）
        let many: Vec<String> = (1..=32).map(|i| format!("\"fake_{i:02}\"")).collect();
        let loaded = read(&format!(
            r#"{{"version": 1, "standings": {{"follow": [{}]}}}}"#,
            many.join(",")
        ));
        assert_eq!(loaded.follow.follow.len(), MAX_FOLLOW);
        assert_eq!(loaded.follow.follow[29], "fake_30");
        assert_eq!(
            loaded.appearance_problems,
            vec!["standings.follow（31 人目からは使いません。30 人まで）".to_string()]
        );
        // 一覧でない・欄がオブジェクトでない
        let loaded = read(r#"{"version": 1, "standings": {"follow": "fake_a"}}"#);
        assert_eq!(loaded.follow, FollowSettings::default());
        assert_eq!(
            loaded.appearance_problems,
            vec!["standings.follow（ID の一覧にしてください）".to_string()]
        );
        let loaded = read(r#"{"version": 1, "standings": 1}"#);
        assert_eq!(loaded.follow, FollowSettings::default());
        assert_eq!(loaded.appearance_problems, vec!["standings".to_string()]);
        // 書いていなければ空で、知らせない
        let loaded = read(r#"{"version": 1}"#);
        assert_eq!(loaded.follow, FollowSettings::default());
        assert!(loaded.appearance_problems.is_empty());

        // 書く：standings.follow だけを入れ替え、ほかは残す。大文字と小文字だけが違うものは 1 つにする
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "standings": {"follow": [], "extra": 1}, "notify": {"judge": true}}"#,
        )
        .unwrap();
        write_follow_settings(&dir.0, &follow(&["fake_a", "fake_b", "FAKE_A", "fake_c"])).unwrap();
        assert_eq!(
            follow_settings(&dir.0),
            follow(&["fake_a", "fake_b", "fake_c"])
        );
        let written: Value =
            serde_json::from_slice(&fs::read(dir.0.join(SETTINGS_FILE)).unwrap()).unwrap();
        assert_eq!(written["standings"]["extra"], 1);
        assert_eq!(written["notify"]["judge"], true);
        // 形の違う ID・31 人は書かない（文に値を入れない）
        let error = write_follow_settings(&dir.0, &follow(&["fake_a", "a&b"])).unwrap_err();
        assert!(!error.contains("a&b"), "{error}");
        let names: Vec<String> = (1..=31).map(|i| format!("fake_{i:02}")).collect();
        let error = write_follow_settings(&dir.0, &FollowSettings { follow: names }).unwrap_err();
        assert!(error.contains("30 人"), "{error}");
        assert_eq!(
            follow_settings(&dir.0),
            follow(&["fake_a", "fake_b", "fake_c"])
        );
        // 空にできる
        write_follow_settings(&dir.0, &FollowSettings::default()).unwrap();
        assert_eq!(follow_settings(&dir.0), FollowSettings::default());
        // 初めての起動で作る settings.json は空の一覧
        write_default_settings(&dir.0).unwrap();
        let written: Value =
            serde_json::from_slice(&fs::read(dir.0.join(SETTINGS_FILE)).unwrap()).unwrap();
        assert_eq!(written["standings"]["follow"], serde_json::json!([]));
        assert_eq!(follow_settings(&dir.0), FollowSettings::default());
    }

    #[test]
    fn reads_python_settings() {
        let read = |text: &str| parse_settings(serde_json::from_str(text).unwrap()).unwrap();
        let loaded = read(
            r#"{"version": 1, "python": {"interpreter": "pypy", "pypy": " /opt/x/pypy3 ", "cpython": ""}}"#,
        );
        assert_eq!(loaded.python.interpreter, Interpreter::Pypy);
        assert_eq!(loaded.python.pypy, "/opt/x/pypy3");
        assert!(loaded.appearance_problems.is_empty());
        // ない・読めないときは CPython を探す。読めない項目は知らせる
        assert_eq!(read(r#"{"version": 1}"#).python, PythonSettings::default());
        let wrong = read(r#"{"version": 1, "python": {"interpreter": "jython", "cpython": 3}}"#);
        assert_eq!(wrong.python, PythonSettings::default());
        assert_eq!(
            wrong.appearance_problems,
            [
                "python.interpreter（\"cpython\" か \"pypy\" にしてください）",
                "python.cpython（処理系のパスの文字列にしてください）"
            ]
        );
    }

    // 設定の画面は処理系だけを書く。処理系のパスなど、ほかの項目は残す（Phase 19 作業 3。D-221）
    #[test]
    fn writes_the_python_interpreter() {
        let dir = TempDir::new("python-write");
        fs::create_dir_all(&dir.0).unwrap();
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "python": {"interpreter": "cpython", "pypy": "/opt/x/pypy3", "other": 1}}"#,
        )
        .unwrap();
        let write = |interpreter| {
            write_settings(
                &dir.0,
                &[],
                &Appearance::default(),
                &SubmitSettings::default(),
                &NotifySettings::default(),
                &ProblemSettings::default(),
                interpreter,
            )
            .unwrap()
        };
        write(Interpreter::Pypy);
        let settings = python_settings(&dir.0);
        assert_eq!(settings.interpreter, Interpreter::Pypy);
        assert_eq!(settings.pypy, "/opt/x/pypy3");
        let text = fs::read_to_string(dir.0.join(SETTINGS_FILE)).unwrap();
        assert!(text.contains(r#""other": 1"#));
        write(Interpreter::Cpython);
        assert_eq!(python_settings(&dir.0).interpreter, Interpreter::Cpython);
        // 初めての起動で作る settings.json にも書く
        write_default_settings(&dir.0).unwrap();
        let text = fs::read_to_string(dir.0.join(SETTINGS_FILE)).unwrap();
        assert!(text.contains(r#""interpreter": "cpython""#));
        assert_eq!(python_settings(&dir.0), PythonSettings::default());
    }

    #[test]
    fn reads_cpp_settings() {
        let read = |text: &str| parse_settings(serde_json::from_str(text).unwrap()).unwrap();
        let loaded = read(r#"{"version": 1, "cpp": {"compiler": " /opt/x/g++-15 "}}"#);
        assert_eq!(loaded.cpp.compiler, "/opt/x/g++-15");
        assert!(loaded.appearance_problems.is_empty());
        // ない・読めないときは探す（空）。読めない項目は知らせる
        assert_eq!(read(r#"{"version": 1}"#).cpp, CppSettings::default());
        let wrong = read(r#"{"version": 1, "cpp": {"compiler": 15}}"#);
        assert_eq!(wrong.cpp, CppSettings::default());
        assert_eq!(
            wrong.appearance_problems,
            ["cpp.compiler（g++ のパスの文字列にしてください）"]
        );
        assert_eq!(
            read(r#"{"version": 1, "cpp": "x"}"#).appearance_problems,
            ["cpp"]
        );
    }

    // 段階 4 T6（9.1 の追加 39）：Windows では cpp.clangd（clangd.exe のパス）を読む。ない・読めないときは空（探す）
    #[cfg(windows)]
    #[test]
    fn reads_the_clangd_path_on_windows() {
        let read = |text: &str| parse_settings(serde_json::from_str(text).unwrap()).unwrap();
        let loaded = read(
            r#"{"version": 1, "cpp": {"compiler": "C:\\x\\g++.exe", "clangd": " C:\\x\\clangd.exe "}}"#,
        );
        assert_eq!(loaded.lsp_paths.clangd, r"C:\x\clangd.exe");
        assert_eq!(loaded.cpp.compiler, r"C:\x\g++.exe");
        assert!(loaded.appearance_problems.is_empty());
        assert_eq!(read(r#"{"version": 1}"#).lsp_paths, LspPaths::default());
        let wrong = read(r#"{"version": 1, "cpp": {"clangd": 23}}"#);
        assert_eq!(wrong.lsp_paths, LspPaths::default());
        assert_eq!(
            wrong.appearance_problems,
            ["cpp.clangd（clangd.exe のパスの文字列にしてください）"]
        );
        // cpp の欄がオブジェクトでないときの知らせは 1 つだけ（parse_cpp_settings の「cpp」）
        assert_eq!(
            read(r#"{"version": 1, "cpp": "x"}"#).appearance_problems,
            ["cpp"]
        );
        // lsp_paths はファイルから読む
        let dir = TempDir::new("clangd-path");
        fs::create_dir_all(&dir.0).unwrap();
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "cpp": {"clangd": "C:\\y\\clangd.exe"}}"#,
        )
        .unwrap();
        assert_eq!(lsp_paths(&dir.0).clangd, r"C:\y\clangd.exe");
    }

    // 段階 4 T6・T7：macOS（Unix）では cpp.clangd・python.basedpyright を読まない。型が違っても「読めなかった項目」に
    // 出さない（知らない項目と同じ）
    #[cfg(unix)]
    #[test]
    fn ignores_the_language_server_paths_on_unix() {
        let loaded = parse_settings(
            serde_json::from_str(
                r#"{"version": 1, "cpp": {"clangd": 23, "compiler": "/opt/x/g++-15"}, "python": {"basedpyright": 23, "pypy": "/opt/x/pypy3"}}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert!(
            loaded.appearance_problems.is_empty(),
            "{:?}",
            loaded.appearance_problems
        );
        assert_eq!(loaded.cpp.compiler, "/opt/x/g++-15");
        assert_eq!(loaded.python.pypy, "/opt/x/pypy3");
    }

    // 段階 4 T7（9.1 の追加 39）：Windows では python.basedpyright（basedpyright-langserver.exe のパス）を読む。
    // ない・読めないときは空（探す）。python の欄がオブジェクトでないときの知らせは、parse_python_settings の「python」だけ
    #[cfg(windows)]
    #[test]
    fn reads_the_basedpyright_path_on_windows() {
        let read = |text: &str| parse_settings(serde_json::from_str(text).unwrap()).unwrap();
        let loaded = read(
            r#"{"version": 1, "python": {"interpreter": "cpython", "basedpyright": " C:\\x\\basedpyright-langserver.exe "}}"#,
        );
        assert_eq!(
            loaded.lsp_paths.basedpyright,
            r"C:\x\basedpyright-langserver.exe"
        );
        assert!(loaded.appearance_problems.is_empty());
        assert_eq!(read(r#"{"version": 1}"#).lsp_paths.basedpyright, "");
        let wrong = read(r#"{"version": 1, "python": {"basedpyright": 23}}"#);
        assert_eq!(wrong.lsp_paths.basedpyright, "");
        assert_eq!(
            wrong.appearance_problems,
            ["python.basedpyright（basedpyright-langserver.exe のパスの文字列にしてください）"]
        );
        assert_eq!(
            read(r#"{"version": 1, "python": "x"}"#).appearance_problems,
            ["python"]
        );
        // lsp_paths はファイルから読む（cpp.clangd と一緒に）
        let dir = TempDir::new("basedpyright-path");
        fs::create_dir_all(&dir.0).unwrap();
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "cpp": {"clangd": "C:\\y\\clangd.exe"}, "python": {"basedpyright": "C:\\y\\basedpyright-langserver.exe"}}"#,
        )
        .unwrap();
        let paths = lsp_paths(&dir.0);
        assert_eq!(paths.clangd, r"C:\y\clangd.exe");
        assert_eq!(paths.basedpyright, r"C:\y\basedpyright-langserver.exe");
    }

    // 段階 4 T6（9.1 の追加 39）：設定の画面で保存しても、cpp.clangd・python.basedpyright（と cpp.compiler）は消えない
    // （write_settings は cpp の欄に触れず、python の欄は interpreter だけを入れ替える）
    #[test]
    fn keeps_the_language_server_paths_when_saving() {
        let dir = TempDir::new("lsp-paths-write");
        fs::create_dir_all(&dir.0).unwrap();
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "cpp": {"compiler": "C:\\x\\g++.exe", "clangd": "C:\\x\\clangd.exe"}, "python": {"interpreter": "cpython", "basedpyright": "C:\\x\\basedpyright-langserver.exe"}}"#,
        )
        .unwrap();
        write_settings(
            &dir.0,
            &[],
            &Appearance::default(),
            &SubmitSettings::default(),
            &NotifySettings::default(),
            &ProblemSettings::default(),
            Interpreter::Pypy,
        )
        .unwrap();
        let value: Value =
            serde_json::from_str(&fs::read_to_string(dir.0.join(SETTINGS_FILE)).unwrap()).unwrap();
        assert_eq!(value["cpp"]["compiler"], r"C:\x\g++.exe");
        assert_eq!(value["cpp"]["clangd"], r"C:\x\clangd.exe");
        assert_eq!(
            value["python"]["basedpyright"],
            r"C:\x\basedpyright-langserver.exe"
        );
        assert_eq!(value["python"]["interpreter"], "pypy");
    }

    // Phase 35（D-259）：「生成器と愚直解を作る」（makeRandom）は「この問題を作る」の次・「白紙から解き直す」の前
    // （元の版の usage.md の problem.buttons の表の並び）。既定では見出しに並べない（「…」の一覧に入る）
    #[test]
    fn reads_the_random_programs_button() {
        let at = |name: &str| PROBLEM_BUTTONS.iter().position(|b| *b == name);
        assert_eq!(
            at("makeRandom"),
            at("createProblem").map(|index| index + 1),
            "{PROBLEM_BUTTONS:?}"
        );
        assert_eq!(
            at("restart"),
            at("makeRandom").map(|index| index + 1),
            "{PROBLEM_BUTTONS:?}"
        );
        assert!(
            !ProblemSettings::default()
                .buttons
                .contains(&"makeRandom".to_string())
        );
    }

    #[test]
    fn reads_the_editorial_button() {
        // Phase 25 作業 2（D-244）：「解説」（editorial）は「公式ページ」の次。既定では見出しに並べない（「…」の一覧に入る）
        let at = |name: &str| PROBLEM_BUTTONS.iter().position(|b| *b == name);
        assert_eq!(
            at("editorial"),
            at("openPage").map(|index| index + 1),
            "{PROBLEM_BUTTONS:?}"
        );
        assert!(
            !ProblemSettings::default()
                .buttons
                .contains(&"editorial".to_string())
        );
        // AC25-08：設定の「問題文」で見出しに並べたものを読める（知らない名前としては知らせない）
        let dir = TempDir::new("problem-editorial");
        ensure_dir(&dir.0).unwrap();
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "problem": {"buttons": ["makeInput", "editorial"]}}"#,
        )
        .unwrap();
        let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
            panic!("読めるはず");
        };
        assert_eq!(
            loaded.problem.buttons,
            vec!["makeInput".to_string(), "editorial".to_string()]
        );
        assert!(
            loaded.appearance_problems.is_empty(),
            "{:?}",
            loaded.appearance_problems
        );
    }

    #[test]
    fn reads_and_writes_problem_settings() {
        let dir = TempDir::new("problem-settings");
        ensure_dir(&dir.0).unwrap();
        let load = || {
            let Ok(Loaded::Ok(loaded)) = load_settings(&dir.0) else {
                panic!("読めるはず");
            };
            loaded
        };
        // 書いていなければ既定（input! を作る・サンプルを保存、for は書かない）
        fs::write(dir.0.join(SETTINGS_FILE), r#"{"version": 1}"#).unwrap();
        assert_eq!(load().problem, ProblemSettings::default());
        // 知らない名前・重なりは使わず、知らない名前は知らせる。並びは書いた順のまま読む
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "problem": {"fontSize": 15, "buttons": ["refresh", "nope", "refresh", "openPage"], "mainLoop": true, "fillInput": true, "language": "cpp"}}"#,
        )
        .unwrap();
        let loaded = load();
        assert_eq!(
            loaded.problem,
            ProblemSettings {
                buttons: vec!["refresh".to_string(), "openPage".to_string()],
                main_loop: true,
                fill_input: true,
                language: Language::Cpp,
            }
        );
        assert_eq!(loaded.appearance.problem_font_size, 15);
        assert_eq!(
            loaded.appearance_problems,
            ["problem.buttons の「\"nope\"」"]
        );
        // 一覧でない・真偽でない
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "problem": {"buttons": "refresh", "mainLoop": 1, "fillInput": "yes", "language": "java"}}"#,
        )
        .unwrap();
        let loaded = load();
        assert_eq!(loaded.problem, ProblemSettings::default());
        assert_eq!(loaded.appearance_problems.len(), 4);
        assert!(
            loaded.appearance_problems.contains(
                &"problem.language（rust・cpp・python のどれかにしてください）".to_string()
            )
        );
        // 書いて読み直す（問題文の文字の大きさなど、ほかの項目は残る）
        fs::write(
            dir.0.join(SETTINGS_FILE),
            r#"{"version": 1, "problem": {"fontSize": 15, "other": 1}}"#,
        )
        .unwrap();
        let appearance = Appearance {
            problem_font_size: 15,
            ..Appearance::default()
        };
        let problem = ProblemSettings {
            buttons: PROBLEM_BUTTONS.iter().map(|b| b.to_string()).collect(),
            main_loop: true,
            fill_input: true,
            language: Language::Cpp,
        };
        write_settings(
            &dir.0,
            &[],
            &appearance,
            &SubmitSettings::default(),
            &NotifySettings::default(),
            &problem,
            Interpreter::Cpython,
        )
        .unwrap();
        let loaded = load();
        assert_eq!(loaded.problem, problem);
        assert_eq!(problem_settings(&dir.0), problem);
        assert_eq!(loaded.appearance.problem_font_size, 15);
        let text = fs::read_to_string(dir.0.join(SETTINGS_FILE)).unwrap();
        assert!(text.contains(r#""other": 1"#));
        // 知らない名前は書かない
        let bad = ProblemSettings {
            buttons: vec!["nope".to_string()],
            ..ProblemSettings::default()
        };
        assert!(
            write_settings(
                &dir.0,
                &[],
                &appearance,
                &SubmitSettings::default(),
                &NotifySettings::default(),
                &bad,
                Interpreter::Cpython
            )
            .is_err()
        );
        // 初めての起動で作る settings.json にも書く
        write_default_settings(&dir.0).unwrap();
        assert_eq!(load().problem, ProblemSettings::default());
    }

    #[test]
    fn default_key_bindings_do_not_collide() {
        let bindings = default_key_bindings();
        for (i, a) in bindings.iter().enumerate() {
            for b in &bindings[i + 1..] {
                assert!(
                    (&a.key, a.meta, a.ctrl, a.alt, a.shift)
                        != (&b.key, b.meta, b.ctrl, b.alt, b.shift),
                    "{} と {} が同じキー",
                    a.command,
                    b.command
                );
            }
        }
        // ⇧⌥F：整形（D-133）
        let format = bindings
            .iter()
            .find(|b| b.command == "formatDocument")
            .unwrap();
        assert_eq!(
            (format.key.as_str(), format.meta, format.alt, format.shift),
            ("f", false, true, true)
        );
    }

    // macOS 以外：⌘ を使う割り当てはなく、⌘ だったものは Ctrl になる（9.1 の 5）
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn default_key_bindings_use_ctrl_outside_macos() {
        let bindings = default_key_bindings();
        assert!(bindings.iter().all(|b| !b.meta));
        let save = bindings.iter().find(|b| b.command == "save").unwrap();
        assert_eq!(
            (save.key.as_str(), save.ctrl, save.shift),
            ("s", true, false)
        );
        let test = bindings.iter().find(|b| b.command == "test").unwrap();
        assert_eq!(
            (test.key.as_str(), test.ctrl, test.shift),
            ("r", true, true)
        );
        // ⌘ を使わなかったもの（F12・⇧⌥F）は Ctrl も使わない
        let format = bindings
            .iter()
            .find(|b| b.command == "formatDocument")
            .unwrap();
        assert!(!format.ctrl);
    }

    #[test]
    fn allows_only_one_instance_lock() {
        let dir = TempDir::new("lock");
        let first = acquire_instance_lock(&dir.0).unwrap();
        assert!(first.is_some());
        assert!(acquire_instance_lock(&dir.0).unwrap().is_none());
        drop(first);
        // ほかのテストが並行してプロセスを起動すると、fork から exec までの間だけ、子がロックの
        // ファイルを持つことがある（推測）。その間は取れないので、少しだけ取り直す
        let again = (0..50).find_map(|_| {
            let lock = acquire_instance_lock(&dir.0).unwrap();
            if lock.is_none() {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            lock
        });
        assert!(again.is_some());
    }
}
