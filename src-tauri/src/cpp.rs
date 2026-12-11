// C++ のビルド（Phase 16 作業 1。D-204・D-205）
//
// - C++ のパッケージは main.cpp のあるフォルダ。開いたファイルが main.cpp か、そのフォルダの test/ の中なら対象にする
// - コンパイラは GCC だけ（Apple の clang では bits/stdc++.h が使えない）。設定の cpp.compiler、Homebrew、PATH の順に探す
// - オプションはジャッジの C++23 (GCC 15.2.0) に合わせる。ライブラリなど、手元で付けないものは実行ログで知らせる
// - コンパイルのエラーは `<ファイル>:<行>:<列>: error:` の行を読む

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use regex::Regex;

use crate::language::Language;
use crate::run::Diagnostic;
use crate::toolchain::Target;

// ジャッジの GCC の版（AtCoder の 2025/10 版の言語一覧の C++23 (GCC 15.2.0)）
pub const JUDGE_VERSION: &str = "15.2.0";
pub const JUDGE_NOTE: &str = "GCC 15.2.0、-std=gnu++23 -O2（AtCoder の 2025/10 版の言語一覧の C++23 (GCC 15.2.0)。2026/10/28 時点の確認。その後に変わっている可能性があります）";
pub const NOT_LIKE_JUDGE: &str = "手元のビルドは、ジャッジと違い -march=native・-fopenmp・-pthread・-fmodules・-static と、Boost などのライブラリを付けていません";
// 提出の確認のダイアログの注意に添える（D-209）
pub const JUDGE_SUBMIT_NOTE: &str =
    "ジャッジは、AtCoder の 2025/10 版の言語の一覧の C++23 (GCC 15.2.0) です（2026-10-28 に確認）";
#[cfg(not(windows))]
pub const GCC_HINT: &str = "C++ には GCC が要ります（Apple の clang では bits/stdc++.h が使えません）。ターミナルで `brew install gcc` を実行して入れてください。別の場所の GCC を使うときは、settings.json の cpp.compiler に g++ のパスを書いてください";
// Windows の案内（段階 2 S8。9.1 の 10：既存の MinGW-Builds を勧める）
#[cfg(windows)]
pub const GCC_HINT: &str = "C++ には GCC（MinGW-w64 の g++）が要ります。MinGW-Builds（GitHub の niXman/mingw-builds-binaries）の GCC 15.2.0（x86_64・ucrt）を入れて、bin を PATH に足すか、%ProgramFiles%\\mingw64 などに置いてください。別の場所の GCC を使うときは、settings.json の cpp.compiler に g++.exe のパスを書いてください";

// パッケージの中のソースと、ビルドしたものの置き場所（パッケージの target/）
pub const SOURCE: &str = "main.cpp";
pub const BIN: &str = "main";
const OUTPUT_DIR: &str = "target";

// settings.json の cpp の欄（D-205）。compiler が空なら探す。
// ac_library は settings.json には書かず、アプリのフォルダにあれば IDE が入れる（D-206）
// library（自作のライブラリ。libraries/cpp）も settings.json には書かず、アプリのフォルダにあれば IDE が入れる（Phase 27。D-248）
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CppSettings {
    pub compiler: String,
    #[serde(skip)]
    pub ac_library: Option<PathBuf>,
    #[serde(skip)]
    pub library: Option<PathBuf>,
}

// AC Library の置き場所（アプリのフォルダの中。D-206）。この下に atcoder/ を置く
pub const AC_LIBRARY_DIR: &str = "libraries/ac-library";

// アプリのフォルダに AC Library（atcoder/）があれば、その場所（-I に渡す）
pub fn ac_library_dir(app_dir: &Path) -> Option<PathBuf> {
    let dir = app_dir.join(AC_LIBRARY_DIR);
    dir.join("atcoder").is_dir().then_some(dir)
}

// 自作のライブラリの置き場所（アプリのフォルダの中。Phase 27。D-248）。提出と「コードをコピー」のときに展開する
pub const LIBRARY_DIR: &str = "libraries/cpp";

// アプリのフォルダに libraries/cpp があれば、その場所（-I に渡す。AC Library のあと。計画書の F10 の 2）
pub fn library_dir(app_dir: &Path) -> Option<PathBuf> {
    let dir = app_dir.join(LIBRARY_DIR);
    dir.is_dir().then_some(dir)
}

// 「ライブラリのフォルダを開く」の前に、libraries/cpp を作る（なければ。Phase 27。AC27-01）
pub fn ensure_library_dir(app_dir: &Path) -> Result<PathBuf, String> {
    let dir = app_dir.join(LIBRARY_DIR);
    std::fs::create_dir_all(&dir).map_err(|_| "ライブラリのフォルダを作れません".to_string())?;
    Ok(dir)
}

// 実行ログの最初に出す、自作のライブラリの場所の行（Phase 27。元の版の usage.md「実行ログの最初に、読み込む場所が表示されます」）
pub fn library_note(library: Option<&Path>) -> String {
    match library {
        Some(dir) => format!(
            "自作のライブラリ：{}（提出と「コードをコピー」のときに展開します）",
            dir.display()
        ),
        None => format!(
            "自作のライブラリ：なし（使うときは、アプリのフォルダの {LIBRARY_DIR}/ にヘッダーを置いてください）"
        ),
    }
}

// 送る前の文法の確かめの時間の上限（F10 の 9）
pub const SYNTAX_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);
// 送らなかった理由に出す、g++ の標準エラーの行の数（F10 の 9）
const SYNTAX_LINES: usize = 30;
// 文法の確かめに渡す、展開したもの（パッケージの target/ に一時的に書き、g++ の標準入力にする）
const SYNTAX_INPUT: &str = "atcoder-studio-syntax-check.cpp";

// file（canonicalize 済み）が、C++ のパッケージ dir の main.cpp か、dir の test/ の中なら、その対象（D-204）
pub fn target_in_package(root: &Path, dir: &Path, file: &Path) -> Option<Target> {
    let own = file == dir.join(SOURCE) || file.starts_with(dir.join("test"));
    if !own {
        return None;
    }
    let relative = dir.strip_prefix(root).ok()?;
    Some(Target {
        package: relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
        bin: BIN.to_string(),
        language: Language::Cpp,
    })
}

// 使う g++。設定があればそれだけを使う。なければ /opt/homebrew/bin/g++-15、PATH の g++-15、/usr/local/bin/g++-15 の順
pub fn find_compiler(settings: &CppSettings) -> Result<PathBuf, String> {
    if !settings.compiler.is_empty() {
        let path = PathBuf::from(&settings.compiler);
        if path.is_absolute() && path.is_file() {
            return Ok(path);
        }
        return Err(format!(
            "settings.json の cpp.compiler（{}）が見つかりません。{GCC_HINT}",
            settings.compiler
        ));
    }
    #[cfg(not(windows))]
    let found = find_compiler_in(
        std::env::var_os("PATH").as_deref(),
        &[
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ],
    );
    #[cfg(windows)]
    let found =
        find_compiler_on_windows(std::env::var_os("PATH").as_deref(), &fixed_compiler_dirs());
    found.ok_or_else(|| format!("{COMPILER_NAME} が見つかりません。{GCC_HINT}"))
}

// 探す g++ の名前（見つからないときの文に使う）
#[cfg(not(windows))]
const COMPILER_NAME: &str = "g++-15";
#[cfg(windows)]
const COMPILER_NAME: &str = "g++.exe";

// Windows（段階 2 S8。9.1 の 10）：g++.exe を PATH（相対パスのフォルダは見ない）→ 決まった場所の順に探す。
// 版は確かめない（15.2.0 でなければ、ビルドのときに実行ログで知らせる。利用者の選択）
#[cfg(windows)]
fn find_compiler_on_windows(path_var: Option<&OsStr>, fixed: &[PathBuf]) -> Option<PathBuf> {
    let in_path: Vec<PathBuf> = path_var
        .map(|paths| std::env::split_paths(paths).collect())
        .unwrap_or_default();
    in_path
        .into_iter()
        .filter(|dir| dir.is_absolute())
        .chain(fixed.iter().cloned())
        .map(|dir| dir.join("g++.exe"))
        .find(|path| path.is_file())
}

// g++.exe を探す決まった場所（MinGW-Builds を展開したときの場所を先に、MSYS2 の UCRT64 を最後に）
#[cfg(windows)]
fn fixed_compiler_dirs() -> Vec<PathBuf> {
    [
        std::env::var_os("ProgramFiles").map(|dir| PathBuf::from(dir).join(r"mingw64\bin")),
        std::env::var_os("ProgramFiles(x86)").map(|dir| PathBuf::from(dir).join(r"mingw64\bin")),
        Some(PathBuf::from(r"C:\mingw64\bin")),
        Some(PathBuf::from(r"C:\msys64\ucrt64\bin")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(any(not(windows), test))]
fn find_compiler_in(path_var: Option<&OsStr>, brews: &[PathBuf]) -> Option<PathBuf> {
    let name = "g++-15";
    let in_path = || {
        path_var.and_then(|paths| {
            std::env::split_paths(paths)
                .map(|dir| dir.join(name))
                .find(|candidate| candidate.is_file())
        })
    };
    let first = brews.first().map(|dir| dir.join(name));
    let rest = brews.iter().skip(1).map(|dir| dir.join(name));
    first
        .filter(|path| path.is_file())
        .or_else(in_path)
        .or_else(|| rest.into_iter().find(|path| path.is_file()))
}

// 版の表示（`--version` の 1 行目）と、版の番号（`-dumpfullversion`）。GCC でなければ Err
pub fn version(compiler: &Path) -> Result<(String, String), String> {
    let output = |arg: &str| -> Result<String, String> {
        let mut command = crate::process::command(compiler);
        command.arg(arg);
        crate::toolchain::clear_ide_env(&mut command);
        let output = command
            .output()
            .map_err(|error| format!("{} を起動できません：{error}", compiler.display()))?;
        if !output.status.success() {
            return Err(format!("{} {arg} が失敗しました", compiler.display()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    };
    let line = output("--version")?
        .lines()
        .next()
        .unwrap_or_default()
        .to_string();
    if line.to_ascii_lowercase().contains("clang") {
        return Err(format!(
            "{} は GCC ではありません（{line}）。{GCC_HINT}",
            compiler.display()
        ));
    }
    Ok((line, output("-dumpfullversion")?))
}

// Windows（段階 2 S8）：SDK はない（xcrun を起動しようとしない）
#[cfg(windows)]
fn sdk_path() -> Option<&'static str> {
    None
}

// macOS の SDK の場所（`xcrun --show-sdk-path`）。取れなければ None（-isysroot を付けない）
#[cfg(not(windows))]
fn sdk_path() -> Option<&'static str> {
    static SDK: OnceLock<Option<String>> = OnceLock::new();
    SDK.get_or_init(|| {
        let output = Command::new("/usr/bin/xcrun")
            .arg("--show-sdk-path")
            .output()
            .ok()?;
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        (output.status.success() && !path.is_empty()).then_some(path)
    })
    .as_deref()
}

// ビルドしたものの場所。release でなければデバッグ用（-g -O0）の別のファイル
pub fn output_path(dir: &Path, release: bool) -> PathBuf {
    executable(
        dir.join(OUTPUT_DIR)
            .join(if release { BIN } else { "main-debug" }),
    )
}

// 作った実行ファイルの名前。Unix はそのまま
#[cfg(not(windows))]
fn executable(path: PathBuf) -> PathBuf {
    path
}

// Windows（段階 2 S8）：MinGW の g++ は `-o main` で main.exe を作るので、IDE も `.exe` の名前で扱う
// （with_extension は名前の中の `.` のあとを置き換えるので使わず、後ろに足す）
#[cfg(windows)]
fn executable(path: PathBuf) -> PathBuf {
    let mut name = path.into_os_string();
    name.push(".exe");
    PathBuf::from(name)
}

// g++ に渡す引数（パッケージのディレクトリで動かす。ソースは main.cpp）。ジャッジに合わせる（D-205）
pub fn build_args(release: bool, output: &Path, settings: &CppSettings) -> Vec<String> {
    build_args_with(
        release,
        output,
        SOURCE,
        sdk_path(),
        settings.ac_library.as_deref(),
        settings.library.as_deref(),
    )
}

// example（source はパッケージからの相対パス。`examples/gen.cpp` など）を、提出用と同じ引数でビルドする（D-212）
pub fn build_args_for(source: &str, output: &Path, settings: &CppSettings) -> Vec<String> {
    build_args_with(
        true,
        output,
        source,
        sdk_path(),
        settings.ac_library.as_deref(),
        settings.library.as_deref(),
    )
}

fn build_args_with(
    release: bool,
    output: &Path,
    source: &str,
    sdk: Option<&str>,
    ac_library: Option<&Path>,
    library: Option<&Path>,
) -> Vec<String> {
    let mut args = flags_with(release, sdk, ac_library, library);
    // Windows（段階 2 S9）：主スレッドのスタックを 1 GiB にする。ビルドの命令だけに付け、flags_with（clangd の解析の命令と
    // 共通）には入れない
    #[cfg(windows)]
    args.push(format!("-Wl,--stack,{}", crate::toolchain::STACK_SIZE));
    args.extend([
        "-o".into(),
        output.to_string_lossy().into_owned(),
        source.into(),
    ]);
    args
}

// パッケージの examples/ の .cpp の名前（拡張子を除く。名前の順）。ランダムテストの生成器・愚直解、
// 対話テストのジャッジを選ぶのに使う（D-212）
pub fn example_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("examples"))
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.path().is_file())
                .filter_map(|entry| {
                    let name = entry.file_name().into_string().ok()?;
                    name.strip_suffix(".cpp")
                        .filter(|stem| !stem.is_empty())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

// ビルドした example の場所（パッケージの target/examples/<名前>）
pub fn example_output_path(dir: &Path, name: &str) -> PathBuf {
    executable(dir.join(OUTPUT_DIR).join("examples").join(name))
}

// 送る前の文法の確かめ（Phase 27。D-248）に渡す引数。提出用のビルドと同じ引数から、libraries/cpp の -I だけを外し
// （展開したものだけでコンパイルできるかを見る。足す条件 a）、`-fsyntax-only -x c++ -`（標準入力を読む）を付ける
pub fn syntax_args(settings: &CppSettings) -> Vec<String> {
    syntax_args_with(sdk_path(), settings.ac_library.as_deref())
}

fn syntax_args_with(sdk: Option<&str>, ac_library: Option<&Path>) -> Vec<String> {
    let mut args = flags_with(true, sdk, ac_library, None);
    args.extend(["-fsyntax-only", "-x", "c++", "-"].map(String::from));
    args
}

// 展開したもの source の文法を、手元の g++ で確かめる（Phase 27。D-248）。dir はパッケージのディレクトリ。
// 通らなければ、送らなかった理由（g++ の標準エラーの頭の 30 行）を Err で返す
pub fn check_syntax(
    compiler: &Path,
    dir: &Path,
    source: &str,
    settings: &CppSettings,
) -> Result<(), String> {
    check_syntax_with(compiler, dir, source, syntax_args(settings), SYNTAX_LIMIT)
}

// 文法の確かめで g++ の標準入力に書く中身（小さな作業 1 の件 2）。Windows では CRLF を LF にそろえる
// （MinGW の g++ は、CRLF の標準入力を読むと「cc1plus.exe: warning:  is shorter than expected」を出すため。
// テキストのモードで読み、読めたバイト数がファイルの大きさより少なくなると見られる〔推測〕）。行の数は変わらない。
// 提出するもの・利用者のファイルは変えない（この中身は g++ に渡すだけ。足す条件 b）。macOS などでは今までどおり
fn syntax_input(source: &str) -> std::borrow::Cow<'_, str> {
    #[cfg(windows)]
    if source.contains("\r\n") {
        return std::borrow::Cow::Owned(source.replace("\r\n", "\n"));
    }
    std::borrow::Cow::Borrowed(source)
}

// 展開したものは、パッケージの target/ に一時的なファイルとして書き、g++ の標準入力にする（`<stdin>` として読ませるので、
// エラーの文にパスが出ない）。g++ は target/ で動かす（標準入力の `"…"` は今のフォルダから探されるので、ヘッダーのない所にする。
// F10 の 9）。時間の上限を超えたら、process::run が子孫（cc1plus など）ごと止める
fn check_syntax_with(
    compiler: &Path,
    dir: &Path,
    source: &str,
    args: Vec<String>,
    limit: std::time::Duration,
) -> Result<(), String> {
    use crate::process::{Limits, Outcome};
    let work = dir.join(OUTPUT_DIR);
    std::fs::create_dir_all(&work)
        .map_err(|error| format!("文法の確かめの場所（target/）を作れません：{error}"))?;
    let input = work.join(SYNTAX_INPUT);
    std::fs::write(&input, syntax_input(source).as_bytes())
        .map_err(|error| format!("文法の確かめのファイルを書けません：{error}"))?;
    let result = std::fs::File::open(&input)
        .map_err(|error| format!("文法の確かめのファイルを読めません：{error}"))
        .and_then(|stdin| {
            let mut command = crate::process::command(compiler);
            command.current_dir(&work).args(&args);
            crate::toolchain::clear_ide_env(&mut command);
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            crate::process::run(
                command,
                Some(stdin),
                &Limits {
                    time: Some(limit),
                    output: crate::process::OUTPUT_LIMIT,
                    memory: None,
                },
                &cancel,
                |_, _| {},
            )
            .map_err(|error| format!("文法を確かめる g++ を{error}"))
        });
    let _ = std::fs::remove_file(&input);
    let result = result.map_err(|error| format!("{error}。提出しません"))?;
    match result.outcome {
        Outcome::Exited(0) => Ok(()),
        Outcome::Exited(_) => Err(format!(
            "ヘッダーを展開したものに g++ のエラーがあるので、提出しません（<stdin> の行番号は展開したあとのものです）\n{}",
            head_lines(&String::from_utf8_lossy(&result.stderr), SYNTAX_LINES)
        )),
        Outcome::TimedOut => Err(format!(
            "ヘッダーを展開したものの文法の確かめが {} 秒で終わらないので、提出しません",
            limit.as_secs()
        )),
        other => Err(format!(
            "ヘッダーを展開したものの文法の確かめが異常に終わったので、提出しません（{other:?}）"
        )),
    }
}

// text の頭の count 行。残りがあれば「ほか N 行」を足す
fn head_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut shown = lines
        .iter()
        .take(count)
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    if lines.len() > count {
        shown.push_str(&format!("\n（ほか {} 行）", lines.len() - count));
    }
    shown
}

// ビルドのオプション（出力の場所とソースの前まで）。-I は AC Library → libraries/cpp の順（F10 の 2）
fn flags_with(
    release: bool,
    sdk: Option<&str>,
    ac_library: Option<&Path>,
    library: Option<&Path>,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-std=gnu++23".into()];
    if release {
        args.push("-O2".into());
    } else {
        // デバッグ用は、範囲外の読み書きなどを abort にする（D-214。デバッグで止まる）
        args.extend(["-g".into(), "-O0".into(), "-D_GLIBCXX_ASSERTIONS".into()]);
    }
    args.extend(
        [
            "-Wall",
            "-Wextra",
            "-DATCODER",
            "-DONLINE_JUDGE",
            "-fconstexpr-depth=1024",
            "-fconstexpr-loop-limit=524288",
            "-fconstexpr-ops-limit=2097152",
            "-ftrivial-auto-var-init=zero",
            "-fdiagnostics-color=never",
        ]
        .map(String::from),
    );
    if let Some(sdk) = sdk {
        args.extend(["-isysroot".into(), sdk.to_string()]);
    }
    if let Some(dir) = ac_library {
        args.push(format!("-I{}", dir.to_string_lossy()));
    }
    if let Some(dir) = library {
        args.push(format!("-I{}", dir.to_string_lossy()));
    }
    args
}

// ---- clangd（Phase 17 作業 5。D-210） ----

// clang にない、GCC だけのオプション。clangd に渡すと「Unknown argument」の診断になるので除く
const GCC_ONLY: &[&str] = &["-fconstexpr-loop-limit=", "-fconstexpr-ops-limit="];
// clangd に命令を渡すファイルの数の上限（コンテストのフォルダ全体で）
const MAX_ANALYZED_FILES: usize = 200;

// clangd に渡す、1 つのファイルのコンパイルの命令。コンパイラ（--query-driver で標準ヘッダーの場所を聞く）と、
// 提出用のビルドと同じオプション（GCC だけのものを除く）に、`-c <ファイル>` を付ける
fn analysis_command_with(
    compiler: &Path,
    file: &Path,
    sdk: Option<&str>,
    ac_library: Option<&Path>,
    library: Option<&Path>,
) -> Vec<String> {
    let mut command = vec![compiler.to_string_lossy().into_owned()];
    command.extend(
        flags_with(true, sdk, ac_library, library)
            .into_iter()
            .filter(|flag| !GCC_ONLY.iter().any(|prefix| flag.starts_with(prefix))),
    );
    command.extend(["-c".into(), file.to_string_lossy().into_owned()]);
    command
}

// clangd の initializationOptions.compilationDatabaseChanges（ファイルのパス → 場所と命令）。
// packages（canonicalize 済みのパッケージのディレクトリ）の main.cpp と examples/*.cpp を載せる。
// ほかのファイル（パッケージの .hpp など）は、clangd が近くのファイルの命令から推し量る
pub fn compilation_database(
    compiler: &Path,
    packages: &[PathBuf],
    settings: &CppSettings,
) -> serde_json::Value {
    compilation_database_with(
        compiler,
        packages,
        sdk_path(),
        settings.ac_library.as_deref(),
        settings.library.as_deref(),
    )
}

fn compilation_database_with(
    compiler: &Path,
    packages: &[PathBuf],
    sdk: Option<&str>,
    ac_library: Option<&Path>,
    library: Option<&Path>,
) -> serde_json::Value {
    let mut changes = serde_json::Map::new();
    for package in packages {
        // Windows（移植の段階 4 T4）：鍵・workingDirectory・-c のファイルに、canonicalize が付ける `\\?\` を入れない
        // （どれもこの package から作る）
        #[cfg(windows)]
        let package = &crate::trust::without_verbatim(package);
        let mut files = vec![package.join(SOURCE)];
        let mut examples: Vec<PathBuf> = std::fs::read_dir(package.join("examples"))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.extension() == Some(OsStr::new("cpp")))
                    .collect()
            })
            .unwrap_or_default();
        examples.sort();
        files.extend(examples);
        for file in files.into_iter().filter(|file| file.is_file()) {
            if changes.len() >= MAX_ANALYZED_FILES {
                break;
            }
            let command = analysis_command_with(compiler, &file, sdk, ac_library, library);
            changes.insert(
                file.to_string_lossy().into_owned(),
                serde_json::json!({
                    "workingDirectory": package.to_string_lossy(),
                    "compilationCommand": command,
                }),
            );
        }
    }
    serde_json::json!({ "compilationDatabaseChanges": changes })
}

// `g++ -E -v` の標準エラーから、`#include <...>` の検索の場所を取り出す
fn parse_search_dirs(stderr: &str) -> Vec<PathBuf> {
    stderr
        .lines()
        .skip_while(|line| !line.starts_with("#include <...> search starts here:"))
        .skip(1)
        .take_while(|line| !line.starts_with("End of search list."))
        .map(|line| line.trim().trim_end_matches(" (framework directory)"))
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

// 定義ジャンプの行き先として、読み取り専用で開いてよい C++ のヘッダーの場所（D-210・D-133）。
// GCC の検索の場所（`g++ -E -v`）、SDK の usr/include、AC Library、libraries/cpp（Phase 27。F10 の 11）。canonicalize 済み、ないものは載せない
pub fn header_dirs(
    compiler: &Path,
    ac_library: Option<&Path>,
    library: Option<&Path>,
) -> Vec<PathBuf> {
    let mut dirs = header_dirs_command(compiler)
        .output()
        .map(|output| parse_search_dirs(&String::from_utf8_lossy(&output.stderr)))
        .unwrap_or_default();
    if let Some(sdk) = sdk_path() {
        dirs.push(Path::new(sdk).join("usr/include"));
    }
    dirs.extend(ac_library.map(Path::to_path_buf));
    dirs.extend(library.map(Path::to_path_buf));
    let mut real: Vec<PathBuf> = Vec::new();
    for dir in dirs.iter().filter_map(|dir| dir.canonicalize().ok()) {
        if !real.contains(&dir) {
            real.push(dir);
        }
    }
    real
}

// header_dirs の命令（段階 2 S8 で、終わり方をテストで確かめるために分けた）
fn header_dirs_command(compiler: &Path) -> Command {
    let mut command = crate::process::command(compiler);
    #[cfg(not(windows))]
    command.args(["-E", "-v", "-x", "c++", "/dev/null"]);
    // Windows（段階 2 S8）：/dev/null はないので、`-`（標準入力）を読ませる。標準入力は必ず空にする
    // （空にしないと、g++ が入力を待って止まる）
    #[cfg(windows)]
    command
        .args(["-E", "-v", "-x", "c++", "-"])
        .stdin(std::process::Stdio::null());
    crate::toolchain::clear_ide_env(&mut command);
    command
}

// C++ のコンテストのフォルダに置く .clang-format（clangd の整形の書き方。エディタの字下げの 4 に合わせる。D-208・D-210）
pub const CLANG_FORMAT: &str =
    "# AtCoder Studio が作った。clangd の整形の書き方\nBasedOnStyle: LLVM\nIndentWidth: 4\n";

// パッケージの compile_flags.txt の中身（clangd が読む。Phase 17 の言語機能で使う。D-208・D-210）。
// ビルドと同じ言語の版・定義と、AC Library・libraries/cpp の場所（Phase 27）。1 行に 1 つ
pub fn compile_flags(ac_library: Option<&Path>, library: Option<&Path>) -> String {
    let mut flags: Vec<String> = [
        "-std=gnu++23",
        "-Wall",
        "-Wextra",
        "-DATCODER",
        "-DONLINE_JUDGE",
    ]
    .map(String::from)
    .to_vec();
    if let Some(dir) = ac_library {
        flags.push(format!("-I{}", dir.to_string_lossy()));
    }
    if let Some(dir) = library {
        flags.push(format!("-I{}", dir.to_string_lossy()));
    }
    let mut text = flags.join("\n");
    text.push('\n');
    text
}

// g++ の標準エラーから、エラー・警告を取り出す。`note:` と、前の行の「In function …」などは、
// 近くのエラー・警告の本文（rendered）に入れる
pub fn parse_diagnostics(stderr: &str) -> Vec<Diagnostic> {
    static HEADER: OnceLock<Regex> = OnceLock::new();
    let header = HEADER.get_or_init(|| {
        Regex::new(r"^(.+?):(\d+):(?:\d+:)? (fatal error|error|warning|note): (.*)$").unwrap()
    });
    let mut items: Vec<Diagnostic> = Vec::new();
    // まだどのエラーにも付けていない前置きの行（「main.cpp: In function 'int main()':」など）
    let mut pending: Vec<&str> = Vec::new();
    for line in stderr.lines() {
        let Some(found) = header.captures(line) else {
            match items.last_mut() {
                // 本文の続き（ソースの行・^ の印）
                Some(last) if line.starts_with(' ') => {
                    last.rendered.push('\n');
                    last.rendered.push_str(line);
                }
                _ => pending.push(line),
            }
            continue;
        };
        let level = &found[3];
        if level == "note"
            && pending.is_empty()
            && let Some(last) = items.last_mut()
        {
            last.rendered.push('\n');
            last.rendered.push_str(line);
            continue;
        }
        let mut rendered = pending.join("\n");
        if !rendered.is_empty() {
            rendered.push('\n');
        }
        rendered.push_str(line);
        pending.clear();
        items.push(Diagnostic {
            level: match level {
                "fatal error" | "error" => "error",
                "warning" => "warning",
                _ => "note",
            }
            .to_string(),
            message: found[4].to_string(),
            rendered,
            file: Some(found[1].to_string()),
            line: found[2].parse().ok(),
        });
    }
    items
}

// テスト用（段階 2 S8）：この機械の g++.exe（PATH の絶対パスのフォルダ → 決まった場所の順）。答え合わせと、
// 本番の探し方を通さずに g++ を使うテストに使う。なければ None
#[cfg(all(test, windows))]
pub(crate) fn local_gpp_for_test() -> Option<PathBuf> {
    let in_path: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    let fixed = [
        std::env::var_os("ProgramFiles").map(|dir| PathBuf::from(dir).join(r"mingw64\bin")),
        std::env::var_os("ProgramFiles(x86)").map(|dir| PathBuf::from(dir).join(r"mingw64\bin")),
        Some(PathBuf::from(r"C:\mingw64\bin")),
        Some(PathBuf::from(r"C:\msys64\ucrt64\bin")),
    ];
    in_path
        .into_iter()
        .filter(|dir| dir.is_absolute())
        .chain(fixed.into_iter().flatten())
        .map(|dir| dir.join("g++.exe"))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = std::env::temp_dir()
                .join(format!("atcoder-studio-cpp-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir.canonicalize().unwrap())
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn finds_the_target_from_main_or_tests() {
        let root = TempDir::new("target");
        let dir = root.0.join("abc480/abc480_a");
        std::fs::create_dir_all(dir.join("test")).unwrap();
        std::fs::write(dir.join("main.cpp"), "").unwrap();
        let expected = Some(Target {
            package: "abc480/abc480_a".to_string(),
            bin: "main".to_string(),
            language: Language::Cpp,
        });
        assert_eq!(
            target_in_package(&root.0, &dir, &dir.join("main.cpp")),
            expected
        );
        assert_eq!(
            target_in_package(&root.0, &dir, &dir.join("test/sample-1.in")),
            expected
        );
        // ほかの .cpp（生成器など）からは決めない
        assert_eq!(
            target_in_package(&root.0, &dir, &dir.join("examples/gen.cpp")),
            None
        );
        // 作業領域のルートがパッケージ
        assert_eq!(
            target_in_package(&dir, &dir, &dir.join("main.cpp")).map(|t| t.package),
            Some(String::new())
        );
    }

    #[test]
    fn finds_gcc_in_homebrew_then_path_then_usr_local() {
        let base = TempDir::new("find");
        let (brew, path_dir, local) = (
            base.0.join("brew"),
            base.0.join("path"),
            base.0.join("local"),
        );
        for dir in [&brew, &path_dir, &local] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let brews = vec![brew.clone(), local.clone()];
        let path_var = std::ffi::OsString::from(path_dir.as_os_str());
        assert_eq!(find_compiler_in(Some(&path_var), &brews), None);
        std::fs::write(local.join("g++-15"), "").unwrap();
        assert_eq!(
            find_compiler_in(Some(&path_var), &brews),
            Some(local.join("g++-15"))
        );
        std::fs::write(path_dir.join("g++-15"), "").unwrap();
        assert_eq!(
            find_compiler_in(Some(&path_var), &brews),
            Some(path_dir.join("g++-15"))
        );
        std::fs::write(brew.join("g++-15"), "").unwrap();
        assert_eq!(
            find_compiler_in(Some(&path_var), &brews),
            Some(brew.join("g++-15"))
        );
    }

    #[test]
    fn refuses_a_missing_compiler_setting() {
        for compiler in ["/nonexistent/g++-15", "g++-15"] {
            let error = find_compiler(&CppSettings {
                compiler: compiler.to_string(),
                ac_library: None,
                library: None,
            })
            .unwrap_err();
            assert!(error.contains(compiler), "{error}");
            // Windows の案内は guides_installation_on_windows
            #[cfg(not(windows))]
            assert!(error.contains("brew install gcc"), "{error}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn guides_installation_on_windows() {
        // 段階 2 S8：Windows の案内は Homebrew ではなく、MinGW-Builds の GCC と settings.json の g++.exe のパス
        let error = find_compiler(&CppSettings {
            compiler: r"C:\nonexistent\gcc".to_string(),
            ac_library: None,
            library: None,
        })
        .unwrap_err();
        assert!(
            error.contains("cpp.compiler")
                && error.contains("MinGW-Builds")
                && error.contains("g++.exe")
                && !error.contains("brew"),
            "{error}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn finds_gcc_on_windows() {
        // 段階 2 S8：PATH の g++.exe か、決まった場所の g++.exe を見つける（この機械にどちらもなければ飛ばす）
        let Some(expected) = local_gpp_for_test() else {
            eprintln!("g++.exe がないので飛ばします");
            return;
        };
        assert_eq!(find_compiler(&CppSettings::default()), Ok(expected));
    }

    #[cfg(windows)]
    #[test]
    fn finds_gcc_in_path_then_fixed_places_on_windows() {
        // 段階 2 S8：PATH（相対パスのフォルダは見ない）→ 決まった場所（並べた順）の順に g++.exe を探す
        let base = TempDir::new("find-windows");
        let (path_dir, fixed1, fixed2) = (
            base.0.join("path"),
            base.0.join("fixed1"),
            base.0.join("fixed2"),
        );
        for dir in [&path_dir, &fixed1, &fixed2] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let path_var = std::env::join_paths([Path::new("relative"), path_dir.as_path()]).unwrap();
        let fixed = [fixed1.clone(), fixed2.clone()];
        assert_eq!(find_compiler_on_windows(Some(&path_var), &fixed), None);
        std::fs::write(fixed2.join("g++.exe"), "").unwrap();
        assert_eq!(
            find_compiler_on_windows(Some(&path_var), &fixed),
            Some(fixed2.join("g++.exe"))
        );
        std::fs::write(fixed1.join("g++.exe"), "").unwrap();
        assert_eq!(
            find_compiler_on_windows(Some(&path_var), &fixed),
            Some(fixed1.join("g++.exe"))
        );
        std::fs::write(path_dir.join("g++.exe"), "").unwrap();
        assert_eq!(
            find_compiler_on_windows(Some(&path_var), &fixed),
            Some(path_dir.join("g++.exe"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn sets_the_stack_size_only_for_builds_on_windows() {
        // 段階 2 S9：スタックの大きさ（-Wl,--stack,1073741824）は、ビルドの命令（提出用・デバッグ用・example）だけに付け、
        // clangd に渡す解析の命令と compile_flags.txt には付けない（リンクの引数なので）
        let stack = "-Wl,--stack,1073741824";
        let output = Path::new(r"C:\p\target\main.exe");
        let settings = CppSettings::default();
        assert!(
            build_args(true, output, &settings)
                .iter()
                .any(|arg| arg == stack)
        );
        assert!(
            build_args(false, output, &settings)
                .iter()
                .any(|arg| arg == stack)
        );
        assert!(
            build_args_for("examples/gen.cpp", output, &settings)
                .iter()
                .any(|arg| arg == stack)
        );
        let analysis = analysis_command_with(
            Path::new(r"C:\gcc\bin\g++.exe"),
            Path::new(r"C:\p\main.cpp"),
            None,
            None,
            None,
        );
        assert!(
            !analysis.iter().any(|arg| arg.contains("--stack")),
            "{analysis:?}"
        );
        assert!(!compile_flags(None, None).contains("--stack"));
    }

    #[cfg(windows)]
    #[test]
    fn names_outputs_with_exe_on_windows() {
        // 段階 2 S8：MinGW の g++ は `-o main` で main.exe を作るので、IDE も .exe の名前で扱う
        let dir = Path::new(r"C:\p");
        assert_eq!(output_path(dir, true), dir.join(r"target\main.exe"));
        assert_eq!(output_path(dir, false), dir.join(r"target\main-debug.exe"));
        assert_eq!(
            example_output_path(dir, "gen"),
            dir.join(r"target\examples\gen.exe")
        );
    }

    #[cfg(windows)]
    #[test]
    fn reads_header_dirs_without_waiting_for_input() {
        // 段階 2 S8：`g++ -E -v` が止まらずに終わり（標準入力は空）、終了コードが 0 で、ヘッダーの場所の一覧が取れる。
        // 30 秒で終わらなければ失敗にする
        let Some(compiler) = local_gpp_for_test() else {
            eprintln!("g++.exe がないので飛ばします");
            return;
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        let command_compiler = compiler.clone();
        std::thread::spawn(move || {
            let _ = sender.send(header_dirs_command(&command_compiler).output());
        });
        let output = receiver
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("g++ -E -v が 30 秒で終わらない")
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{stderr}");
        let dirs = parse_search_dirs(&stderr);
        assert!(
            dirs.iter().any(|dir| dir.join("bits/stdc++.h").is_file()),
            "{dirs:?}"
        );
        // header_dirs も、同じ場所を返す
        assert!(
            header_dirs(&compiler, None, None)
                .iter()
                .any(|dir| dir.join("bits/stdc++.h").is_file())
        );
    }

    #[cfg(windows)]
    #[test]
    fn needs_compiler_dlls_on_the_path() {
        // 段階 2 S8（前提の確かめ）：MinGW の g++ で作った exe は、コンパイラの bin の DLL（libstdc++-6.dll など）を使う。
        // PATH にその bin がないと 0xC0000135（DLL が見つからない）で落ち、先頭に足すと動く
        let Some(compiler) = local_gpp_for_test() else {
            eprintln!("g++.exe がないので飛ばします");
            return;
        };
        let dir = TempDir::new("dlls");
        std::fs::write(
            dir.0.join(SOURCE),
            "#include <bits/stdc++.h>\nint main(){std::cout<<\"ok\"<<std::endl;}\n",
        )
        .unwrap();
        let output = dir.0.join("hello.exe");
        let built = Command::new(&compiler)
            .current_dir(&dir.0)
            .args(build_args(true, &output, &CppSettings::default()))
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let without = Command::new(&output).env("PATH", &system).output().unwrap();
        assert_eq!(without.status.code(), Some(0xC000_0135_u32 as i32));
        let bin = compiler.parent().unwrap();
        let with = Command::new(&output)
            .env(
                "PATH",
                std::env::join_paths([bin, system.as_path()]).unwrap(),
            )
            .output()
            .unwrap();
        assert_eq!(with.status.code(), Some(0));
        assert_eq!(with.stdout, b"ok\r\n");
    }

    #[test]
    fn builds_with_the_judge_options() {
        let output = Path::new("/p/target/main");
        let args = build_args_with(
            true,
            output,
            SOURCE,
            Some("/sdk"),
            Some(Path::new("/app/acl")),
            None,
        );
        for expected in [
            "-std=gnu++23",
            "-O2",
            "-DATCODER",
            "-DONLINE_JUDGE",
            "-ftrivial-auto-var-init=zero",
        ] {
            assert!(args.iter().any(|arg| arg == expected), "{expected}");
        }
        assert!(args.windows(2).any(|pair| pair == ["-isysroot", "/sdk"]));
        assert!(args.iter().any(|arg| arg == "-I/app/acl"));
        assert_eq!(args[args.len() - 3..], ["-o", "/p/target/main", "main.cpp"]);
        let debug = build_args_with(false, output, SOURCE, None, None, None);
        assert!(debug.iter().any(|arg| arg == "-g") && debug.iter().any(|arg| arg == "-O0"));
        // 範囲外の読み書きの検査は、デバッグ用のビルドだけ（D-214）
        assert!(debug.iter().any(|arg| arg == "-D_GLIBCXX_ASSERTIONS"));
        assert!(!args.iter().any(|arg| arg == "-D_GLIBCXX_ASSERTIONS"));
        assert!(
            !debug
                .iter()
                .any(|arg| arg == "-O2" || arg == "-isysroot" || arg.starts_with("-I"))
        );
    }

    #[test]
    fn writes_compile_flags_for_clangd() {
        assert_eq!(
            compile_flags(Some(Path::new("/app/acl")), None),
            "-std=gnu++23\n-Wall\n-Wextra\n-DATCODER\n-DONLINE_JUDGE\n-I/app/acl\n"
        );
        assert!(!compile_flags(None, None).contains("-I"));
    }

    #[test]
    fn reads_gcc_diagnostics() {
        let stderr = r"main.cpp: In function 'int main()':
main.cpp:4:5: error: 'x' was not declared in this scope
    4 |     x = 1;
      |     ^
main.cpp:5:9: warning: unused variable 'y' [-Wunused-variable]
    5 |     int y;
      |         ^
main.cpp:6:1: note: some note
In file included from main.cpp:1:
other.hpp:2:1: fatal error: missing.h: No such file or directory
compilation terminated.
";
        let items = parse_diagnostics(stderr);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].level, "error");
        assert_eq!(items[0].message, "'x' was not declared in this scope");
        assert_eq!(
            (items[0].file.as_deref(), items[0].line),
            (Some("main.cpp"), Some(4))
        );
        assert!(
            items[0]
                .rendered
                .starts_with("main.cpp: In function 'int main()':\n")
        );
        assert!(items[0].rendered.ends_with("      |     ^"));
        assert_eq!(items[1].level, "warning");
        // note は前の警告の本文に入る
        assert!(items[1].rendered.ends_with("main.cpp:6:1: note: some note"));
        assert_eq!(items[2].level, "error");
        assert_eq!(
            (items[2].file.as_deref(), items[2].line),
            (Some("other.hpp"), Some(2))
        );
        assert!(
            items[2]
                .rendered
                .starts_with("In file included from main.cpp:1:\n")
        );
    }

    #[test]
    fn makes_commands_for_clangd() {
        let dir = TempDir::new("clangd");
        let package = dir.0.join("abc480_a");
        std::fs::create_dir_all(package.join("examples")).unwrap();
        std::fs::write(package.join(SOURCE), "").unwrap();
        std::fs::write(package.join("examples/gen.cpp"), "").unwrap();
        std::fs::write(package.join("examples/notes.txt"), "").unwrap();
        // main.cpp のないパッケージ（消した）は載せない
        let empty = dir.0.join("abc480_b");
        std::fs::create_dir_all(&empty).unwrap();
        let compiler = Path::new("/opt/homebrew/bin/g++-15");
        let database = compilation_database_with(
            compiler,
            &[package.clone(), empty],
            Some("/sdk"),
            Some(Path::new("/app/acl")),
            None,
        );
        let changes = database["compilationDatabaseChanges"].as_object().unwrap();
        #[cfg(not(windows))]
        let main = package.join(SOURCE).to_string_lossy().into_owned();
        #[cfg(not(windows))]
        let generator = package
            .join("examples/gen.cpp")
            .to_string_lossy()
            .into_owned();
        // Windows では、鍵・workingDirectory・-c のファイルは `\\?\` を外した形（段階 4 T4）
        #[cfg(windows)]
        let (main, generator, package) = {
            let plain = crate::trust::without_verbatim(&package);
            (
                plain.join(SOURCE).to_string_lossy().into_owned(),
                plain
                    .join("examples")
                    .join("gen.cpp")
                    .to_string_lossy()
                    .into_owned(),
                plain,
            )
        };
        // 載せるのは main.cpp と examples/*.cpp だけ
        let mut keys: Vec<String> = changes.keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, vec![generator.clone(), main.clone()]);
        assert_eq!(
            changes[&main]["workingDirectory"],
            package.to_string_lossy().as_ref()
        );
        let command: Vec<String> =
            serde_json::from_value(changes[&main]["compilationCommand"].clone()).unwrap();
        // コンパイラが先頭（--query-driver の対象）。ビルドと同じオプションで、GCC だけのものは除く
        assert_eq!(command[0], "/opt/homebrew/bin/g++-15");
        for flag in [
            "-std=gnu++23",
            "-O2",
            "-DATCODER",
            "-DONLINE_JUDGE",
            "-fconstexpr-depth=1024",
            "-isysroot",
            "/sdk",
            "-I/app/acl",
        ] {
            assert!(command.contains(&flag.to_string()), "{flag}: {command:?}");
        }
        assert!(
            !command
                .iter()
                .any(|flag| flag.starts_with("-fconstexpr-loop-limit"))
        );
        assert!(
            !command
                .iter()
                .any(|flag| flag.starts_with("-fconstexpr-ops-limit"))
        );
        assert!(!command.contains(&"-o".to_string()));
        assert_eq!(command[command.len() - 2..], ["-c".to_string(), main]);
        let command: Vec<String> =
            serde_json::from_value(changes[&generator]["compilationCommand"].clone()).unwrap();
        assert_eq!(command.last().unwrap(), &generator);
    }

    // 段階 4 T4：clangd に渡す命令の鍵・workingDirectory・-c のファイルに、canonicalize が付ける `\\?\` を入れない
    // （clangd が didOpen の URI から作るパスは `C:\…` の形なので、鍵が一致しないと IDE の命令が使われない。推測）
    #[cfg(windows)]
    #[test]
    fn makes_commands_for_clangd_without_the_verbatim_prefix_on_windows() {
        let dir = TempDir::new("clangd-win");
        let package = dir.0.join("abc480_a");
        std::fs::create_dir_all(package.join("examples")).unwrap();
        std::fs::write(package.join(SOURCE), "").unwrap();
        std::fs::write(package.join("examples").join("gen.cpp"), "").unwrap();
        assert!(package.to_string_lossy().starts_with(r"\\?\"));
        let plain = crate::trust::without_verbatim(&package);
        let compiler = Path::new(r"C:\mingw64\bin\g++.exe");
        let database =
            compilation_database_with(compiler, std::slice::from_ref(&package), None, None, None);
        let changes = database["compilationDatabaseChanges"].as_object().unwrap();
        let main = plain.join(SOURCE).to_string_lossy().into_owned();
        let generator = plain
            .join("examples")
            .join("gen.cpp")
            .to_string_lossy()
            .into_owned();
        let mut keys: Vec<String> = changes.keys().cloned().collect();
        keys.sort();
        assert!(
            keys == vec![generator.clone(), main.clone()],
            "鍵に \\\\?\\ が付いている"
        );
        for key in [&main, &generator] {
            assert!(
                changes[key]["workingDirectory"] == plain.to_string_lossy().as_ref(),
                "workingDirectory に \\\\?\\ が付いている"
            );
            let command: Vec<String> =
                serde_json::from_value(changes[key]["compilationCommand"].clone()).unwrap();
            assert!(
                command[command.len() - 2..] == ["-c".to_string(), key.clone()],
                "-c のファイルに \\\\?\\ が付いている"
            );
        }
        // どこにも `\\?\` がない（JSON の文字列に ? が出ない）
        assert!(!database.to_string().contains('?'));
    }

    #[test]
    fn lists_examples_and_their_outputs() {
        let dir = TempDir::new("examples");
        assert!(example_names(&dir.0).is_empty());
        std::fs::create_dir_all(dir.0.join("examples/sub.cpp")).unwrap();
        for name in ["naive.cpp", "gen.cpp", "notes.txt", ".cpp", "judge.rs"] {
            std::fs::write(dir.0.join("examples").join(name), "").unwrap();
        }
        // .cpp のファイルだけ（フォルダ・名前のないものは入れない）、名前の順
        assert_eq!(example_names(&dir.0), vec!["gen", "naive"]);
        // Windows は .exe が付く（names_outputs_with_exe_on_windows）
        #[cfg(not(windows))]
        assert_eq!(
            example_output_path(&dir.0, "gen"),
            dir.0.join("target/examples/gen")
        );
        #[cfg(windows)]
        assert_eq!(
            example_output_path(&dir.0, "gen"),
            dir.0.join(r"target\examples\gen.exe")
        );
        let args = build_args_for("examples/gen.cpp", Path::new("/o"), &CppSettings::default());
        assert!(args.contains(&"-O2".to_string()));
        assert_eq!(args[args.len() - 3..], ["-o", "/o", "examples/gen.cpp"]);
    }

    #[test]
    fn reads_the_include_search_list() {
        let stderr = "Using built-in specs.\n#include \"...\" search starts here:\n#include <...> search starts here:\n /gcc/include/c++/15\n /gcc/include/c++/15/aarch64-apple-darwin24\n /sdk/usr/include\n /sdk/System/Library/Frameworks (framework directory)\nEnd of search list.\n /not/this\n";
        assert_eq!(
            parse_search_dirs(stderr),
            [
                "/gcc/include/c++/15",
                "/gcc/include/c++/15/aarch64-apple-darwin24",
                "/sdk/usr/include",
                "/sdk/System/Library/Frameworks"
            ]
            .map(PathBuf::from)
            .to_vec()
        );
        assert!(parse_search_dirs("").is_empty());
    }

    // 手元に g++-15 があるときだけ、本当にビルドして動かす
    #[test]
    fn builds_and_runs_with_local_gcc() {
        let Ok(compiler) = find_compiler(&CppSettings::default()) else {
            eprintln!("g++-15 がないので飛ばします");
            return;
        };
        let (line, number) = version(&compiler).unwrap();
        // Windows は名前に版のない g++.exe を探すので、15 でなければ飛ばす（段階 2 S8。CI の機械の g++ の版は分からない）
        #[cfg(windows)]
        if !number.starts_with("15.") {
            eprintln!("g++ の版が 15 ではない（{number}）ので飛ばします");
            return;
        }
        assert!(!line.is_empty() && number.starts_with("15."));
        let dir = TempDir::new("build");
        std::fs::write(
            dir.0.join(SOURCE),
            "#include <bits/stdc++.h>\nusing namespace std;\nint main(){long long a,b;cin>>a>>b;\n#ifdef ATCODER\ncout<<a+b<<endl;\n#endif\n}\n",
        )
        .unwrap();
        // AC Library の代わりに、atcoder/ の下に小さなヘッダーを置いた場所を -I に渡す
        let library = TempDir::new("library");
        std::fs::create_dir_all(library.0.join("atcoder")).unwrap();
        std::fs::write(
            library.0.join("atcoder/add"),
            "#pragma once\nnamespace atcoder { inline long long add(long long a, long long b) { return a + b; } }\n",
        )
        .unwrap();
        assert_eq!(ac_library_dir(&library.0.join("none")), None);
        let settings = CppSettings {
            compiler: String::new(),
            ac_library: Some(library.0.clone()),
            library: None,
        };
        std::fs::write(
            dir.0.join(SOURCE),
            "#include <bits/stdc++.h>\n#include <atcoder/add>\nusing namespace std;\nint main(){long long a,b;cin>>a>>b;\n#ifdef ATCODER\ncout<<atcoder::add(a,b)<<endl;\n#endif\n}\n",
        )
        .unwrap();
        let output = output_path(&dir.0, true);
        std::fs::create_dir_all(output.parent().unwrap()).unwrap();
        let status = Command::new(&compiler)
            .current_dir(&dir.0)
            .args(build_args(true, &output, &settings))
            .status()
            .unwrap();
        assert!(status.success());
        let mut child = Command::new(&output)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child.stdin.take().unwrap().write_all(b"2 40\n").unwrap();
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        // MinGW の g++ で作った exe は \r\n を出す（段階 2 S6・S8）
        #[cfg(windows)]
        let stdout = stdout.replace("\r\n", "\n");
        assert_eq!(stdout, "42\n");
        // エラーのあるソース
        std::fs::write(dir.0.join(SOURCE), "int main() { x = 1; }\n").unwrap();
        let failed = Command::new(&compiler)
            .current_dir(&dir.0)
            .args(build_args(true, &output, &settings))
            .output()
            .unwrap();
        assert!(!failed.status.success());
        let items = parse_diagnostics(&String::from_utf8_lossy(&failed.stderr));
        assert!(
            items
                .iter()
                .any(|item| item.level == "error" && item.line == Some(1)),
            "{items:?}"
        );
    }

    // Phase 27：libraries/cpp があれば、その場所（なければ None）
    #[test]
    fn finds_the_library_dir() {
        let app = TempDir::new("library-dir");
        assert_eq!(library_dir(&app.0), None);
        std::fs::create_dir_all(app.0.join("libraries/cpp")).unwrap();
        assert_eq!(library_dir(&app.0), Some(app.0.join(LIBRARY_DIR)));
    }

    // Phase 27（AC27-01）：「ライブラリのフォルダを開く」の前に、なければ作る（あっても失敗しない。中身は消さない）
    #[test]
    fn makes_the_library_dir_when_opening() {
        let app = TempDir::new("library-make");
        let dir = ensure_library_dir(&app.0).unwrap();
        assert_eq!(dir, app.0.join(LIBRARY_DIR));
        assert!(dir.is_dir());
        std::fs::write(dir.join("seg.hpp"), "int seg();\n").unwrap();
        assert_eq!(ensure_library_dir(&app.0).unwrap(), dir);
        assert!(dir.join("seg.hpp").is_file());
    }

    // Phase 27：実行ログの最初の行（あれば場所、なければ置き場所の案内）
    #[test]
    fn notes_the_library_in_the_run_log() {
        assert_eq!(
            library_note(Some(Path::new("/app/libraries/cpp"))),
            format!(
                "自作のライブラリ：{}（提出と「コードをコピー」のときに展開します）",
                Path::new("/app/libraries/cpp").display()
            )
        );
        assert_eq!(
            library_note(None),
            "自作のライブラリ：なし（使うときは、アプリのフォルダの libraries/cpp/ にヘッダーを置いてください）"
        );
    }

    // Phase 27：新しく作る問題の compile_flags.txt に、libraries/cpp の -I を AC Library のあとに書く（F10 の 2・12）
    #[test]
    fn writes_the_library_into_compile_flags() {
        assert_eq!(
            compile_flags(Some(Path::new("/app/acl")), Some(Path::new("/app/lib"))),
            "-std=gnu++23\n-Wall\n-Wextra\n-DATCODER\n-DONLINE_JUDGE\n-I/app/acl\n-I/app/lib\n"
        );
        assert_eq!(
            compile_flags(None, Some(Path::new("/app/lib"))),
            "-std=gnu++23\n-Wall\n-Wextra\n-DATCODER\n-DONLINE_JUDGE\n-I/app/lib\n"
        );
    }

    // Phase 27（F10 の 11）：定義へのジャンプで読み取り専用で開ける場所に、libraries/cpp を足す（AC Library のあと）
    #[test]
    fn lists_the_library_as_a_header_dir() {
        let app = TempDir::new("library-headers");
        let acl = app.0.join("libraries/ac-library");
        let lib = app.0.join("libraries/cpp");
        std::fs::create_dir_all(acl.join("atcoder")).unwrap();
        std::fs::create_dir_all(&lib).unwrap();
        // コンパイラは起動できないもの（標準ヘッダーの場所は空になる）
        let dirs = header_dirs(&app.0.join("no-gcc"), Some(&acl), Some(&lib));
        let position = |dir: &Path| {
            let real = dir.canonicalize().unwrap();
            dirs.iter().position(|found| *found == real)
        };
        let (Some(ac_at), Some(lib_at)) = (position(&acl), position(&lib)) else {
            panic!("{dirs:?}");
        };
        assert!(ac_at < lib_at, "{dirs:?}");
        // ないフォルダは載せない
        let none = header_dirs(&app.0.join("no-gcc"), None, Some(&app.0.join("none")));
        assert!(!none.iter().any(|dir| dir.ends_with("none")), "{none:?}");
    }

    // Phase 27：libraries/cpp の -I は、AC Library のあと（F10 の 2）。ビルド（提出用・デバッグ用）と clangd の命令に付ける
    #[test]
    fn adds_the_library_after_ac_library() {
        let output = Path::new("/p/target/main");
        let acl = Path::new("/app/acl");
        let lib = Path::new("/app/lib");
        for release in [true, false] {
            let args = build_args_with(release, output, SOURCE, None, Some(acl), Some(lib));
            let position = |flag: &str| args.iter().position(|arg| arg == flag);
            let (Some(ac_at), Some(lib_at)) = (position("-I/app/acl"), position("-I/app/lib"))
            else {
                panic!("-I がない：{args:?}");
            };
            assert!(ac_at < lib_at, "{args:?}");
        }
        let analysis = analysis_command_with(
            Path::new("/gcc/g++"),
            Path::new("/p/main.cpp"),
            None,
            None,
            Some(lib),
        );
        assert!(
            analysis.iter().any(|arg| arg == "-I/app/lib"),
            "{analysis:?}"
        );
        // libraries/cpp がなければ付けない
        let args = build_args_with(true, output, SOURCE, None, None, None);
        assert!(!args.iter().any(|arg| arg.starts_with("-I")), "{args:?}");
    }

    // 足す条件 a：文法の確かめの引数は、提出用のビルドと同じ（-std・定義・警告の扱い・AC Library の -I）。
    // 違うのは、libraries/cpp の -I がないこと・出力とソースの代わりに `-fsyntax-only -x c++ -` であること・
    // Windows のスタックの大きさ（リンクの引数）がないことだけ
    #[test]
    fn checks_syntax_with_the_build_options() {
        let output = Path::new("/p/target/main");
        let settings = CppSettings {
            compiler: String::new(),
            ac_library: Some(PathBuf::from("/app/acl")),
            library: Some(PathBuf::from("/app/lib")),
        };
        let lib_flag = format!("-I{}", Path::new("/app/lib").to_string_lossy());
        let build = build_args(true, output, &settings);
        assert!(build.contains(&lib_flag), "{build:?}");
        let mut expected: Vec<String> = build
            .into_iter()
            .filter(|arg| *arg != lib_flag && !arg.starts_with("-Wl,--stack"))
            .collect();
        let tail = expected.split_off(expected.len() - 3);
        assert_eq!(
            tail,
            ["-o", "/p/target/main", SOURCE].map(|arg| {
                if arg == "/p/target/main" {
                    output.to_string_lossy().into_owned()
                } else {
                    arg.to_string()
                }
            })
        );
        expected.extend(["-fsyntax-only", "-x", "c++", "-"].map(String::from));
        let syntax = syntax_args(&settings);
        assert_eq!(syntax, expected);
        assert!(
            syntax
                .iter()
                .any(|arg| *arg == format!("-I{}", Path::new("/app/acl").to_string_lossy()))
        );
        assert!(!syntax.contains(&lib_flag));
        // 中の関数でも同じ（SDK を渡したとき）
        let with_sdk = syntax_args_with(Some("/sdk"), Some(Path::new("/app/acl")));
        assert!(
            with_sdk
                .windows(2)
                .any(|pair| pair == ["-isysroot", "/sdk"])
        );
        assert_eq!(
            with_sdk[with_sdk.len() - 4..],
            ["-fsyntax-only", "-x", "c++", "-"]
        );
    }

    // 文法の確かめ：起動できないコンパイラは、送らなかった理由になる
    #[test]
    fn refuses_when_the_syntax_checker_cannot_start() {
        let dir = TempDir::new("syntax-missing");
        let error = check_syntax_with(
            &dir.0.join("no-such-gcc"),
            &dir.0,
            "int main() { return 0; }\n",
            vec!["-fsyntax-only".into()],
            SYNTAX_LIMIT,
        )
        .unwrap_err();
        assert!(error.contains("起動できません"), "{error}");
        // 標準入力に使った一時的なファイルは残さない
        assert!(!dir.0.join("target").join(SYNTAX_INPUT).exists());
    }

    // 手元に g++ があるときだけ、本当に文法を確かめる（足す条件 b：g++ だけのヘッダーは使わない小さな中身）
    #[test]
    fn checks_syntax_with_local_gcc() {
        let Ok(compiler) = find_compiler(&CppSettings::default()) else {
            eprintln!("g++ がないので飛ばします");
            return;
        };
        if let Err(reason) = version(&compiler) {
            eprintln!("GCC ではないので飛ばします（{reason}）");
            return;
        }
        let package = TempDir::new("syntax-package");
        let app = TempDir::new("syntax-app");
        let lib = app.0.join("libraries/cpp");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(
            lib.join("seg.hpp"),
            "#pragma once\ninline int seg(int x) { return x + 1; }\n",
        )
        .unwrap();
        let settings = CppSettings {
            compiler: String::new(),
            ac_library: None,
            library: Some(lib.clone()),
        };
        // ふつうのもの・展開したもの
        assert_eq!(
            check_syntax(
                &compiler,
                &package.0,
                "int main() { return 0; }\n",
                &settings
            ),
            Ok(())
        );
        let source = "#include \"seg.hpp\"\nint main() { return seg(1) - 2; }\n";
        std::fs::write(package.0.join(SOURCE), source).unwrap();
        let places = crate::cpp_bundle::Places {
            root: package.0.clone(),
            ac_library: None,
            library: Some(lib.clone()),
        };
        let bundled = crate::cpp_bundle::bundle(&package.0.join(SOURCE), source, &places);
        assert!(!bundled.headers.is_empty());
        assert_eq!(
            check_syntax(&compiler, &package.0, &bundled.source, &settings),
            Ok(())
        );
        // 展開していないもの：libraries/cpp の -I を外しているので、見つからないエラーになる
        let error = check_syntax(&compiler, &package.0, source, &settings).unwrap_err();
        assert!(error.contains("seg.hpp"), "{error}");
        // 文法の誤り：<stdin> の行番号で、頭の 30 行と「ほか …行」
        let broken: String = (1..=40)
            .map(|i| format!("int f{i}() {{ return x{i}; }}\n"))
            .collect();
        let error = check_syntax(&compiler, &package.0, &broken, &settings).unwrap_err();
        assert!(error.contains("<stdin>:1:"), "{error}");
        assert!(error.contains("ほか "), "{error}");
        // 1 行目は説明の文。そのあとが g++ の標準エラーの頭の 30 行と「ほか …行」
        let shown = error
            .lines()
            .skip(1)
            .filter(|line| line.contains("<stdin>"))
            .count();
        assert!(shown <= SYNTAX_LINES, "{shown} 行：{error}");
        assert!(!package.0.join("target").join(SYNTAX_INPUT).exists());
        // 改行が CRLF のもの（小さな作業 1 の件 2。S1-02）：Windows の g++ が標準入力を読むときの
        // 「is shorter than expected」を出さない。行番号は LF のときと同じ
        let crlf = broken.replace('\n', "\r\n");
        let error = check_syntax(&compiler, &package.0, &crlf, &settings).unwrap_err();
        assert!(!error.contains("shorter than expected"), "{error}");
        assert!(error.contains("<stdin>:1:"), "{error}");
        assert!(error.contains("ほか "), "{error}");
        let crlf_source = "int main() {\r\n    return 0;\r\n}\r\n";
        assert_eq!(
            check_syntax(&compiler, &package.0, crlf_source, &settings),
            Ok(())
        );
        // 足す条件 b：提出するもの（展開したもの）と利用者のファイルは変えない
        let crlf_user = source.replace('\n', "\r\n");
        std::fs::write(package.0.join(SOURCE), &crlf_user).unwrap();
        let bundled = crate::cpp_bundle::bundle(&package.0.join(SOURCE), &crlf_user, &places);
        let submitted = bundled.source.clone();
        assert!(submitted.contains("\r\n"), "{submitted:?}");
        assert_eq!(
            check_syntax(&compiler, &package.0, &bundled.source, &settings),
            Ok(())
        );
        assert_eq!(bundled.source, submitted);
        assert_eq!(
            std::fs::read_to_string(package.0.join(SOURCE)).unwrap(),
            crlf_user
        );
    }

    // 文法の確かめで g++ に渡す中身（小さな作業 1 の件 2。足す条件 b）。Windows でだけ CRLF を LF にそろえ、
    // 行の数は変えない。もとの文字列は変えない。macOS などでは今までどおり、そのまま渡す
    #[test]
    fn writes_syntax_input_with_lf_on_windows() {
        let source = "int main() {\r\n    return 0;\r\n}\r\n// \r だけ\r";
        let input = syntax_input(source);
        assert_eq!(input.lines().count(), source.lines().count());
        assert!(source.contains("\r\n"));
        if cfg!(windows) {
            assert_eq!(input, "int main() {\n    return 0;\n}\n// \r だけ\r");
        } else {
            assert_eq!(input, source);
        }
        // LF だけのものは、そのまま（写さない）
        assert!(matches!(
            syntax_input("int main() {}\n"),
            std::borrow::Cow::Borrowed(_)
        ));
    }
}
