// AtCoder への提出と判定（Phase 6 作業 2。D-147・D-148。docs/phase6/02-pre-start.md §2.4〜§2.6・§2.8）
//
// - 提出は、コンテストの開催期間中だけ IDE から送る。期間の外（開始前を含む）は送らず、
//   「コードをコピーして公式の提出ページを開く」を画面に出してもらう
// - 送るかどうかは、Rust 側が出す OS のダイアログで決まる。画面（WebView）からは「提出したい」と頼むだけ。
//   ダイアログを省けるのは、settings.json の submit.confirmDialog が false で、実行履歴で今のソースのサンプルテストが
//   すべて AC と確かめたときだけ（Phase 9 作業 2。D-162）。submit.testBeforeSubmit が true なら、通っていなければ送らない
// - 提出の前の検査（展開できない別のファイルのモジュール・ジャッジにないクレート・版の違い・bin と問題の記号）は、注意として出し、止めない。
//   展開できる `mod x;` は、提出と「コードをコピー」のときに展開する（Phase 28。D-250。rust_bundle.rs）
// - 判定は、公式の提出の一覧と同じ状態の JSON を、同じ間隔（最初は 5 秒後、あとはサーバーの Interval、1 秒より短くしない）で読む
// - 送る処理と、判定を追う処理は分ける（原典 §9.2）。判定を追う間も、ほかの処理や次の提出はできる
//
// 通信は session.rs の curl（Cookie は Keychain から標準入力で渡す）。ソースの写し・セッションは記録に残さない
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dom_query::Document;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::confirm;
use crate::cpp;
use crate::cpp_bundle;
use crate::history;
use crate::language::Language;
use crate::python::{self, Interpreter, PythonSettings};
use crate::python_bundle;
use crate::run::{Finish, SubmittedRecord};
use crate::rust_bundle;
use crate::session::{
    self, Client, Keychain, LargeLimits, NOT_LOGGED_IN, SessionState, SessionView,
};
use crate::standings::{self, ContestInfo, FollowTable, StandingsSummary};
use crate::storage::SubmitSettings;
use crate::toolchain::Target;

pub const BASE: &str = "https://atcoder.jp";
// 判定が変わったことを main の窓に知らせるイベント
pub const SUBMISSION_EVENT: &str = "atcoder-submission";
// 提出できるコードの大きさの上限（AtCoder の提出のページの「at most 512 KiB」）
const SOURCE_LIMIT: usize = 512 * 1024;
// 自分の提出の一覧から提出の ID を決めるとき、送った時刻よりこれだけ前の提出まで認める（手元の時計のずれ）
const CLOCK_SLACK_SECS: i64 = 120;

// ---- ジャッジのクレート（提出の前の検査） ----

// AtCoder の 2025/10 版の言語の Rust（`088-1-82-0_rustc.toml` の Cargo.toml、68 個。すべて `=` の版）。
// 出典：https://img.atcoder.jp/file/language-update/2025-10/088-1-82-0_rustc.toml （2026-10-14 に確認。
// docs/phase0/03a-atcoder-environment.md §3）。AtCoder の言語の更新のときに直す
pub const JUDGE_CRATES_NOTE: &str =
    "ジャッジのクレートは、AtCoder の 2025/10 版の言語の一覧（2026-10-14 に確認）のものです";
const JUDGE_CRATES: &[(&str, &str)] = &[
    // 202411 から
    ("rpds", "1.1.1"),
    ("rand_xorshift", "0.4.0"),
    ("rand_xoshiro", "0.7.0"),
    ("statrs", "0.18.0"),
    ("primal", "0.3.3"),
    ("thiserror", "2.0.16"),
    // 202301 から
    ("ac-library-rs", "0.2.0"),
    ("once_cell", "1.21.3"),
    ("static_assertions", "1.1.0"),
    ("varisat", "0.2.2"),
    ("memoise", "0.3.2"),
    ("argio", "0.2.0"),
    ("bitvec", "1.0.1"),
    ("counter", "0.7.0"),
    ("hashbag", "0.1.12"),
    ("pathfinding", "4.14.0"),
    ("recur-fn", "2.2.0"),
    ("indexing", "0.4.1"),
    ("amplify", "4.9.0"),
    ("amplify_derive", "4.0.1"),
    ("amplify_num", "0.5.3"),
    ("easy-ext", "1.0.2"),
    ("multimap", "0.10.1"),
    ("btreemultimap", "0.1.1"),
    ("bstr", "1.12.0"),
    ("az", "1.2.1"),
    ("glidesort", "0.1.2"),
    ("tap", "1.0.1"),
    ("omniswap", "0.1.0"),
    ("multiversion", "0.8.0"),
    // 202004 から続投
    ("num", "0.4.3"),
    ("num-bigint", "0.4.6"),
    ("num-complex", "0.4.6"),
    ("num-integer", "0.1.46"),
    ("num-iter", "0.1.45"),
    ("num-rational", "0.4.2"),
    ("num-traits", "0.2.19"),
    ("num-derive", "0.4.2"),
    ("ndarray", "0.16.1"),
    ("nalgebra", "0.34.0"),
    ("alga", "0.9.3"),
    ("libm", "0.2.15"),
    ("rand", "0.9.2"),
    ("getrandom", "0.3.3"),
    ("rand_chacha", "0.9.0"),
    ("rand_core", "0.9.3"),
    ("rand_hc", "0.4.0"),
    ("rand_pcg", "0.9.0"),
    ("rand_distr", "0.5.1"),
    ("petgraph", "0.8.2"),
    ("indexmap", "2.11.0"),
    ("regex", "1.11.2"),
    ("lazy_static", "1.5.0"),
    ("ordered-float", "5.0.0"),
    ("ascii", "1.1.0"),
    ("permutohedron", "0.2.4"),
    ("superslice", "1.0.0"),
    ("itertools", "0.14.0"),
    ("itertools-num", "0.1.3"),
    ("maplit", "1.0.2"),
    ("either", "1.15.0"),
    ("im-rc", "15.1.0"),
    ("fixedbitset", "0.5.7"),
    ("bitset-fixed", "0.1.0"),
    ("proconio", "0.5.0"),
    ("text_io", "0.1.13"),
    ("rustc-hash", "2.1.1"),
    ("smallvec", "1.15.1"),
];

// crates.io では `-` と `_` を同じ名前として扱う
fn same_crate(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .all(|(x, y)| x == y || (matches!(x, b'-' | b'_') && matches!(y, b'-' | b'_')))
}

fn judge_version(name: &str) -> Option<&'static str> {
    JUDGE_CRATES
        .iter()
        .find(|(judge, _)| same_crate(judge, name))
        .map(|(_, version)| *version)
}

// `cargo metadata --no-deps` の出力のうち、使うところだけ
#[derive(Deserialize)]
struct Metadata {
    packages: Vec<MetaPackage>,
    workspace_root: PathBuf,
}

#[derive(Deserialize)]
struct MetaPackage {
    manifest_path: PathBuf,
    targets: Vec<MetaTarget>,
    dependencies: Vec<MetaDependency>,
}

#[derive(Deserialize)]
struct MetaTarget {
    name: String,
    kind: Vec<String>,
    src_path: PathBuf,
}

#[derive(Deserialize)]
struct MetaDependency {
    name: String,
    // crates.io なら `registry+…`、git なら `git+…`、パスなら null
    source: Option<String>,
    // 通常の依存は null、`dev`・`build`
    kind: Option<String>,
    // 入れたライブラリの依存なら、そのライブラリの名前（注意の文に出す。Phase 29）。cargo metadata の欄ではない
    #[serde(skip)]
    owner: Option<String>,
}

// Cargo.lock の、クレートの名前ごとの版
fn locked_versions(lock: &str) -> HashMap<String, Vec<String>> {
    let unquote = |text: &str| text.trim().trim_matches('"').to_string();
    let mut versions: HashMap<String, Vec<String>> = HashMap::new();
    let mut name = None;
    for line in lock.lines().map(str::trim) {
        if line == "[[package]]" {
            name = None;
        } else if let Some(value) = line.strip_prefix("name = ") {
            name = Some(unquote(value));
        } else if let Some(value) = line.strip_prefix("version = ")
            && let Some(name) = name.take()
        {
            versions.entry(name).or_default().push(unquote(value));
        }
    }
    versions
}

// 通常の依存（dev・build を除く）についての注意
fn crate_warnings(dependencies: &[MetaDependency], lock: Option<&str>) -> Vec<String> {
    let locked = lock.map(locked_versions);
    let mut warnings = Vec::new();
    let mut missing_lock = false;
    for dependency in dependencies.iter().filter(|d| d.kind.is_none()) {
        let name = &dependency.name;
        // 入れたライブラリの依存なら「クレート「x」（ライブラリ mylib の依存）」（Phase 29。AC29-07）
        let crate_label = match &dependency.owner {
            Some(owner) => format!("クレート「{name}」（ライブラリ {owner} の依存）"),
            None => format!("クレート「{name}」"),
        };
        let from_registry = dependency
            .source
            .as_deref()
            .is_some_and(|source| source.starts_with("registry+"));
        if !from_registry {
            warnings.push(format!(
                "{crate_label}は crates.io ではなく、パスか git から読んでいます。ジャッジでは使えません"
            ));
            continue;
        }
        let Some(judge) = judge_version(name) else {
            warnings.push(format!("{crate_label}は、ジャッジにありません"));
            continue;
        };
        let Some(locked) = &locked else {
            missing_lock = true;
            continue;
        };
        let versions = locked
            .iter()
            .filter(|(locked_name, _)| same_crate(locked_name, name))
            .flat_map(|(_, versions)| versions.iter().cloned())
            .collect::<Vec<_>>();
        if !versions.is_empty() && !versions.iter().any(|version| version == judge) {
            warnings.push(format!(
                "{crate_label}の版が、ジャッジと違います（手元は {}、ジャッジは {judge}）",
                versions.join("・")
            ));
        }
    }
    if missing_lock {
        warnings.push(
            "Cargo.lock がないので、クレートの版をジャッジと比べられませんでした".to_string(),
        );
    }
    warnings
}

// 1 つのパッケージに問題ごとの bin を置く形で、bin の名前の末尾（例：`a`、`abc480-a` の `a`）と問題の記号（例：`_b`）が違う
fn bin_task_warning(bins: &[String], bin: &str, task: &str) -> Option<String> {
    if bins.len() < 2 {
        return None;
    }
    let (_, letter) = task.rsplit_once('_')?;
    let tail = bin.rsplit(['-', '_']).next().unwrap_or(bin);
    if tail.is_empty() || tail.len() > 2 || !tail.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    (!tail.eq_ignore_ascii_case(letter)).then(|| {
        format!("bin「{bin}」と、選んでいる問題「{task}」の記号（{letter}）が違います。別の問題のファイルかもしれません")
    })
}

// パッケージのフォルダから決まる問題（D-155）と、送る問題が違う（画面で紐付けを外して選んだとき。D-178）。
// 画面からの値に頼らず、呼び出し元がフォルダ名から決め直した問題を渡す
pub fn folder_problem_warning(
    folder: Option<&crate::problem::ProblemId>,
    chosen: &crate::problem::ProblemId,
) -> Option<String> {
    let folder = folder?;
    (folder != chosen).then(|| {
        format!(
            "このパッケージのフォルダは問題「{}」（{}）のものです。選んでいる問題「{}」（{}）に提出します。提出の前のサンプルテストは、このパッケージのテストのケースで動きます",
            folder.task, folder.contest, chosen.task, chosen.contest
        )
    })
}

// 提出するコードと、提出の前の検査の結果
#[derive(Debug, Clone)]
pub struct Prepared {
    // 提出の言語（D-204）
    pub language: Language,
    pub source: String,
    // 作業領域のルートからのパス
    pub file: String,
    pub warnings: Vec<String>,
    // Python の処理系（提出の言語の選択肢を決める。Phase 19 作業 4。D-224）。ほかの言語は None
    pub python: Option<Interpreter>,
    // 展開したもの（C++ のヘッダー〔Phase 27。D-248〕・Rust のモジュール〔Phase 28。D-250〕・Python のモジュール〔Phase 30。D-252〕）。
    // 展開しなかったときは空
    pub expanded: Vec<Expanded>,
    // Rust の送る前のビルドの確かめに使うもの（Phase 29。D-251）。Rust のときだけ
    pub rust_check: Option<crate::rust_check::Plan>,
}

// 展開した 1 つのファイル（確認のダイアログの表示と、サンプルテストのあとに変わったかに使う）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expanded {
    // 表示の名前（C++ は「segtree.hpp（libraries/cpp）」、Rust は「src/geo.rs」、Python は「util（util.py）」の形。フルパスは入れない）
    pub label: String,
    // 更新時刻（UNIX 時間のミリ秒）。読めなければ None
    pub modified_ms: Option<u64>,
    // Rust のライブラリのファイルなら、そのライブラリの名前（Phase 29。label はライブラリのフォルダからの相対の名前）。ほかは None
    pub library: Option<String>,
}

// 確認のダイアログの、展開したものの行の名前
pub fn expanded_title(language: Language) -> &'static str {
    match language {
        Language::Rust | Language::Python => "展開したモジュール",
        Language::Cpp => "展開したヘッダー",
    }
}

impl Prepared {
    // 確認のダイアログに出す、展開したもの（ライブラリのファイルを除く）の表示の名前
    pub fn expanded_labels(&self) -> Vec<String> {
        self.expanded
            .iter()
            .filter(|e| e.library.is_none())
            .map(|e| e.label.clone())
            .collect()
    }

    // 確認のダイアログに出す、展開したライブラリ（Phase 29。F13 の 14）。「mylib（src/lib.rs・src/seg.rs）」の形
    pub fn library_labels(&self) -> Vec<String> {
        let mut libraries: Vec<(&str, Vec<&str>)> = Vec::new();
        for file in &self.expanded {
            let Some(library) = file.library.as_deref() else {
                continue;
            };
            match libraries.iter_mut().find(|(name, _)| *name == library) {
                Some((_, files)) => files.push(&file.label),
                None => libraries.push((library, vec![&file.label])),
            }
        }
        libraries
            .into_iter()
            .map(|(name, files)| format!("{name}（{}）", files.join("・")))
            .collect()
    }

    // サンプルテストのあとに変わったかを見る更新時刻（提出するファイルと、展開したヘッダーのいちばん新しいもの。C-10・D-248）
    // 提出するファイルの更新時刻が分からなければ None のまま（sample_gate は「変わった」とみなす）
    pub fn newest_modified_ms(&self, source_modified_ms: Option<u64>) -> Option<u64> {
        let source = source_modified_ms?;
        let expanded = self.expanded.iter().filter_map(|file| file.modified_ms);
        Some(expanded.fold(source, u64::max))
    }
}

// bin のソースを読み、提出の前の検査をする。metadata は、パッケージのディレクトリ（dir）での `cargo metadata --no-deps` の出力
pub fn prepare(
    root: &Path,
    dir: &Path,
    metadata: &str,
    bin: &str,
    task: &str,
    libraries: Option<&Path>,
) -> Result<Prepared, String> {
    let metadata_text = metadata;
    let metadata: Metadata = serde_json::from_str(metadata)
        .map_err(|_| "cargo metadata の出力を読めません".to_string())?;
    let package = metadata
        .packages
        .iter()
        .find(|package| {
            package
                .manifest_path
                .parent()
                .and_then(|parent| parent.canonicalize().ok())
                .is_some_and(|parent| parent == dir)
        })
        .ok_or_else(|| "Cargo パッケージが見つかりません".to_string())?;
    let bins: Vec<String> = package
        .targets
        .iter()
        .filter(|target| target.kind.iter().any(|kind| kind == "bin"))
        .map(|target| target.name.clone())
        .collect();
    let target = package
        .targets
        .iter()
        .find(|target| target.name == bin && target.kind.iter().any(|kind| kind == "bin"))
        .ok_or_else(|| format!("バイナリ「{bin}」が見つかりません"))?;
    // ソースが、リンクなどで作業領域の外を指していないことを確かめる
    let path = target
        .src_path
        .canonicalize()
        .map_err(|_| format!("バイナリ「{bin}」のソースが見つかりません"))?;
    let file = path
        .strip_prefix(root)
        .map_err(|_| "提出するファイルが作業領域の外にあります".to_string())?
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    // `mod x;` を展開する（Phase 28。D-250）。両方の形がある・リンクで輪になるときは Err（ネットワークの前に止まる）
    let bundle = bundle_rust(&path, &file, dir)?;
    // libraries/rust の中の、main から使っているライブラリを入れる（Phase 29。D-249）
    let manifest = crate::rust_library::package_in(metadata_text, dir)?;
    let attached = attach_rust_libraries(&bundle.source, &file, &manifest, libraries)?;
    // 注意は、展開できないモジュールと、展開したファイルの中の include! などだけ（展開できるものは、ジャッジに 1 ファイルで届く）。
    // 入れたライブラリの中のものも同じ（Phase 29）
    let unexpanded: Vec<rust_bundle::Unexpanded> = bundle
        .unexpanded
        .iter()
        .chain(&attached.unexpanded)
        .cloned()
        .collect();
    let includes: Vec<String> = bundle
        .includes
        .iter()
        .chain(&attached.includes)
        .cloned()
        .collect();
    let mut warnings: Vec<String> = unexpanded_module_warning(&unexpanded)
        .into_iter()
        .chain(include_warning(&includes))
        .collect();
    warnings.extend(excluded_library_warnings(&attached.excluded));
    let lock_path = metadata.workspace_root.join("Cargo.lock");
    let lock = std::fs::read_to_string(&lock_path).ok();
    // libraries/rust の中のパスの依存は、使っていなくても「ジャッジでは使えません」を出さない（入れたものはジャッジに届く。
    // 入れられないものは excluded_library_warnings で知らせる）。入れたライブラリの依存も、ジャッジにあるかを確かめる（AC29-07）
    let mut dependencies: Vec<MetaDependency> = package
        .dependencies
        .iter()
        .filter(|d| !attached.inside.contains(&d.name))
        .map(|d| MetaDependency {
            name: d.name.clone(),
            source: d.source.clone(),
            kind: d.kind.clone(),
            owner: None,
        })
        .collect();
    for item in &attached.dependencies {
        let name = &item.dependency.name;
        let known = package
            .dependencies
            .iter()
            .any(|d| same_crate(&d.name, name))
            || dependencies.iter().any(|d| same_crate(&d.name, name));
        if !known {
            dependencies.push(MetaDependency {
                name: name.clone(),
                source: item.dependency.source.clone(),
                kind: item.dependency.kind.clone(),
                owner: Some(item.library.clone()),
            });
        }
    }
    warnings.extend(crate_warnings(&dependencies, lock.as_deref()));
    warnings.extend(bin_task_warning(&bins, bin, task));
    // 送る前のビルドの確かめに使うもの（Phase 29。D-251）。相対パスの依存は、絶対パスにする（足す条件 d）。
    // 入れたライブラリは依存から除き、入れたライブラリの依存を足す
    let manifest_dir = manifest.manifest_path.parent().map(Path::to_path_buf);
    let included: Vec<&Path> = attached.libraries.iter().map(|l| l.dir.as_path()).collect();
    let dependencies = manifest
        .dependencies
        .iter()
        .filter_map(|dependency| {
            let mut dependency = dependency.clone();
            if let Some(path) = &dependency.path {
                let path = match &manifest_dir {
                    Some(base) if path.is_relative() => base.join(path),
                    _ => path.clone(),
                };
                let path = path.canonicalize().unwrap_or(path);
                if included.contains(&path.as_path()) {
                    return None;
                }
                dependency.path = Some(path);
            }
            Some(dependency)
        })
        .chain(attached.dependencies.iter().map(|d| d.dependency.clone()))
        .collect();
    let rust_check = crate::rust_check::Plan {
        package_dir: dir.to_path_buf(),
        edition: manifest.edition.clone(),
        dependencies,
        lock: lock.is_some().then_some(lock_path),
        libraries: libraries.and_then(|dir| dir.canonicalize().ok()),
    };
    let mut expanded: Vec<Expanded> = bundle
        .modules
        .iter()
        .map(|module| Expanded {
            label: module.name.clone(),
            modified_ms: module.modified_ms,
            library: None,
        })
        .collect();
    // 入れたライブラリのファイル（確認のダイアログの「展開したライブラリ」と、C-10 の更新時刻）
    for library in &attached.libraries {
        expanded.extend(library.files.iter().map(|module| Expanded {
            label: module.name.clone(),
            modified_ms: module.modified_ms,
            library: Some(library.name.clone()),
        }));
    }
    Ok(Prepared {
        language: Language::Rust,
        source: attached.source,
        file,
        warnings,
        python: None,
        expanded,
        rust_check: Some(rust_check),
    })
}

// main（Phase 28 で `mod x;` を展開したもの）の後ろに、libraries/rust の中の、使っているライブラリを入れる（Phase 29。D-249）。
// manifest は問題のパッケージ。libraries は libraries/rust（なければ None）。入れたあとが 512 KiB を超えるなら Err
fn attach_rust_libraries(
    main: &str,
    file: &str,
    manifest: &crate::rust_library::Package,
    libraries: Option<&Path>,
) -> Result<crate::rust_library::Attached, String> {
    // ライブラリのフォルダの `cargo metadata --no-deps --offline`。エラーの文の libraries/rust の絶対パスは隠す
    let read_package = |dir: &Path| -> Result<crate::rust_library::Package, String> {
        let cargo =
            crate::toolchain::find_cargo().ok_or_else(|| "cargo が見つかりません".to_string())?;
        crate::toolchain::metadata_json(&cargo, dir)
            .and_then(|metadata| crate::rust_library::package_in(&metadata, dir))
            .map_err(|error| match libraries {
                Some(libraries) => crate::rust_check::mask_paths(
                    &error,
                    &[(libraries, "<アプリのフォルダ>/libraries/rust")],
                ),
                None => error,
            })
    };
    let attached =
        crate::rust_library::attach(main, &manifest.dependencies, libraries, read_package)?;
    if attached.source.len() > SOURCE_LIMIT {
        return Err(format!(
            "モジュールとライブラリを展開したあとの「{file}」は {} KiB あり、AtCoder の上限（512 KiB）を超えています",
            attached.source.len().div_ceil(1024)
        ));
    }
    Ok(attached)
}

// 使っているが入れなかったライブラリの注意（Phase 29。AC29-11）。場所は libraries/rust からの相対の形
fn excluded_library_warnings(items: &[crate::rust_library::ExcludedLibrary]) -> Vec<String> {
    use crate::rust_library::LibraryProblem;
    items
        .iter()
        .map(|item| {
            let reason = match item.problem {
                LibraryProblem::ProcMacro => "proc-macro のクレートなので",
                LibraryProblem::BuildScript => "build.rs があるので",
                LibraryProblem::NoLibraryTarget => "lib の対象がないので",
            };
            format!(
                "ライブラリ「{}」（{}）は、{reason}展開しませんでした。ジャッジでは使えません",
                item.name, item.place
            )
        })
        .collect()
}

// bin のソース（path。作業領域の中と確かめたもの）を読み、`mod x;` を展開する（Phase 28。D-250）。
// package はパッケージのフォルダ。展開したあとが 512 KiB を超えるなら Err
fn bundle_rust(path: &Path, file: &str, package: &Path) -> Result<rust_bundle::Bundle, String> {
    let source = read_source(path, file)?;
    let bundle = rust_bundle::bundle(path, &source, package)?;
    if bundle.source.len() > SOURCE_LIMIT {
        return Err(format!(
            "モジュールを展開したあとの「{file}」は {} KiB あり、AtCoder の上限（512 KiB）を超えています",
            bundle.source.len().div_ceil(1024)
        ));
    }
    Ok(bundle)
}

// 展開できない `mod x;` の注意（なければ None。AC28-05）。名前は書いたまま、場所はパッケージのフォルダからの相対の名前
fn unexpanded_module_warning(items: &[rust_bundle::Unexpanded]) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    let listed = items
        .iter()
        .map(|item| {
            let problem = match item.problem {
                rust_bundle::Problem::NotFound => "見つからない",
                rust_bundle::Problem::PathAttribute => "#[path] 付き",
                rust_bundle::Problem::Outside => "パッケージのフォルダの外",
                rust_bundle::Problem::Unreadable => "読めない",
            };
            format!("mod {};（{} の中・{problem}）", item.module, item.from)
        })
        .collect::<Vec<_>>()
        .join("、");
    Some(format!(
        "展開できないモジュール（{listed}）があります。ジャッジには、このファイルだけが置かれます"
    ))
}

// 展開したファイルの中の include!・include_str!・include_bytes! の注意（なければ None。F12 の 4）
fn include_warning(files: &[String]) -> Option<String> {
    (!files.is_empty()).then(|| {
        format!(
            "展開したモジュール（{}）の中に include! などがあります。読むファイルの場所がずれるうえ、ジャッジにはそのファイルがありません",
            files.join("、")
        )
    })
}

// path（canonicalize 済み）が Rust のパッケージの bin のソースなら、そのパッケージのフォルダと `cargo metadata --no-deps` の出力（Phase 28。Phase 29 で出力も返す）
fn rust_bin_package(root: &Path, path: &Path) -> Result<Option<(PathBuf, String)>, String> {
    if path.extension() != Some(std::ffi::OsStr::new("rs")) {
        return Ok(None);
    }
    let Some(dir) = crate::toolchain::nearest_manifest_dir(root, path) else {
        return Ok(None);
    };
    let cargo =
        crate::toolchain::find_cargo().ok_or_else(|| "cargo が見つかりません".to_string())?;
    let text = crate::toolchain::metadata_json(&cargo, &dir)?;
    let metadata: Metadata =
        serde_json::from_str(&text).map_err(|_| "cargo metadata の出力を読めません".to_string())?;
    let is_bin = metadata
        .packages
        .iter()
        .filter(|package| {
            package
                .manifest_path
                .parent()
                .and_then(|parent| parent.canonicalize().ok())
                .is_some_and(|parent| parent == dir)
        })
        .flat_map(|package| &package.targets)
        .filter(|target| target.kind.iter().any(|kind| kind == "bin"))
        .any(|target| target.src_path.canonicalize().is_ok_and(|src| src == path));
    Ok(is_bin.then_some((dir, text)))
}

// C++ の main.cpp を読み、提出の前の検査をする（Phase 16 作業 4。D-209）。dir はパッケージのディレクトリ。
// gcc_version は手元の g++ の版（`-dumpfullversion`）。分からなければ None（版の注意は出さない）。
// `#include "…"` のヘッダーは、AC Library と libraries/cpp（settings）を使って展開する（Phase 27。D-237・D-248）
pub fn prepare_cpp(
    root: &Path,
    dir: &Path,
    gcc_version: Option<&str>,
    settings: &cpp::CppSettings,
) -> Result<Prepared, String> {
    // ソースが、リンクなどで作業領域の外を指していないことを確かめる
    let path = dir
        .join(cpp::SOURCE)
        .canonicalize()
        .map_err(|_| format!("{} が見つかりません", cpp::SOURCE))?;
    let file = path
        .strip_prefix(root)
        .map_err(|_| "提出するファイルが作業領域の外にあります".to_string())?
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    let bundle = bundle_cpp(root, &path, &file, settings)?;
    if bundle.source.len() > SOURCE_LIMIT {
        return Err(format!(
            "ヘッダーを展開したあとの「{file}」は {} KiB あり、AtCoder の上限（512 KiB）を超えています",
            bundle.source.len().div_ceil(1024)
        ));
    }
    // 注意は、展開できないヘッダーだけ（展開できるものは、ジャッジに 1 ファイルで届く。D-237 の影響・足す条件 g）
    let mut warnings: Vec<String> = unexpanded_warning(&bundle.unexpanded).into_iter().collect();
    if let Some(version) = gcc_version
        && version != cpp::JUDGE_VERSION
    {
        warnings.push(format!(
            "手元の GCC（{version}）は、ジャッジ（{}）と版が違います",
            cpp::JUDGE_VERSION
        ));
    }
    Ok(Prepared {
        language: Language::Cpp,
        source: bundle.source,
        file,
        warnings,
        python: None,
        expanded: bundle
            .headers
            .iter()
            .map(|header| Expanded {
                label: header.label(),
                modified_ms: header.modified_ms,
                library: None,
            })
            .collect(),
        rust_check: None,
    })
}

// main.cpp（path。作業領域の中と確かめたもの）を読み、`#include "…"` を展開する（Phase 27。D-248）
fn bundle_cpp(
    root: &Path,
    path: &Path,
    file: &str,
    settings: &cpp::CppSettings,
) -> Result<cpp_bundle::Bundle, String> {
    let source = read_source(path, file)?;
    let places = cpp_bundle::Places {
        root: root.to_path_buf(),
        ac_library: settings.ac_library.clone(),
        library: settings.library.clone(),
    };
    Ok(cpp_bundle::bundle(path, &source, &places))
}

// 展開できない `#include "…"` の注意（なければ None）。名前は書いたまま（絶対パスで書いたものは「（絶対パス）」）
fn unexpanded_warning(items: &[cpp_bundle::Unexpanded]) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    let listed = items
        .iter()
        .map(|item| {
            let problem = match item.problem {
                cpp_bundle::Problem::NotFound => "見つからない",
                cpp_bundle::Problem::Outside => "作業領域・libraries/cpp・AC Library の外",
                cpp_bundle::Problem::Unreadable => "読めない",
            };
            match &item.from {
                Some(from) => format!("#include \"{}\"（{from} の中・{problem}）", item.name),
                None => format!("#include \"{}\"（{problem}）", item.name),
            }
        })
        .collect::<Vec<_>>()
        .join("、");
    Some(format!(
        "展開できないヘッダーを読む #include（{listed}）があります。ジャッジには、このファイルだけが置かれます"
    ))
}

// 「コードをコピー」の中身と、画面で知らせること（展開しなかった理由。Phase 30 の足す条件 f。なければ None）
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopySource {
    pub source: String,
    pub note: Option<String>,
}

// 「コードをコピー」で写すもの（Phase 27。計画書の F10 の 10）。file は作業領域からのパス（`/` 区切り）。
// C++ のパッケージの main.cpp なら、提出と同じく展開したもの（文法の確かめはしない）。Rust のパッケージの bin のソースなら、
// `mod x;` と libraries/rust の中の使っているライブラリを展開したもの（Phase 28・29。コンパイルの確かめはしない）。ほかはファイルのまま。
// rust_libraries は libraries/rust（なければ None）
// Python のパッケージの main.py なら、自作のモジュールを埋め込んだもの（Phase 30。構文の確かめはしない。python は処理系の設定と libraries/python）
pub fn copy_source(
    root: &Path,
    file: &str,
    settings: &cpp::CppSettings,
    rust_libraries: Option<&Path>,
    python: &PythonSettings,
) -> Result<CopySource, String> {
    let plain = |source: String| CopySource { source, note: None };
    let path = root
        .join(file)
        .canonicalize()
        .map_err(|_| format!("「{file}」が見つかりません"))?;
    if !path.starts_with(root) {
        return Err("コピーするファイルが作業領域の外にあります".to_string());
    }
    let is_main = |source: &str, wanted: Language| {
        path.file_name() == Some(std::ffi::OsStr::new(source))
            && path
                .parent()
                .and_then(crate::toolchain::package_language)
                .is_some_and(|language| language == wanted)
    };
    if is_main(cpp::SOURCE, Language::Cpp) {
        return Ok(plain(bundle_cpp(root, &path, file, settings)?.source));
    }
    if is_main(python::SOURCE, Language::Python) {
        let found = bundle_python(&path, file, python)?;
        let note = match (&found.interpreter, &found.bundle) {
            (None, _) => Some(format!(
                "手元に {} が見つからないので、自作のモジュールを展開していません",
                python.interpreter.label()
            )),
            (Some(_), None) => Some(format!(
                "{} に構文の誤りがあるので、自作のモジュールを展開していません",
                python::SOURCE
            )),
            (Some(_), Some(_)) => None,
        };
        return Ok(CopySource {
            source: found.source,
            note,
        });
    }
    // Rust のパッケージの bin のソースなら、提出と同じく `mod x;` を展開したもの（Phase 28。AC28-02。コンパイルの確かめはしない）
    // Phase 29：libraries/rust の中の、使っているライブラリも入れる（ビルドの確かめはしない。F13 の 18）
    if let Some((package, metadata)) = rust_bin_package(root, &path)? {
        let bundle = bundle_rust(&path, file, &package)?;
        let manifest = crate::rust_library::package_in(&metadata, &package)?;
        let attached = attach_rust_libraries(&bundle.source, file, &manifest, rust_libraries)?;
        return Ok(plain(attached.source));
    }
    read_source(&path, file).map(plain)
}

// 読んだ main.py と、自作のモジュールを埋め込んだ結果（Phase 30。D-252）
struct PythonSource {
    // 埋め込んだもの。埋め込むものがない・展開しなかったときは、ファイルのまま
    source: String,
    // 手元の処理系。見つからなければ None（展開しない。F15 の 9）
    interpreter: Option<PathBuf>,
    // 埋め込んだもの・埋め込まなかったもの。処理系がないときと、main.py そのものに構文の誤りがあるとき（F15 の 8）は None
    bundle: Option<python_bundle::Bundle>,
}

// main.py（path。作業領域の中と確かめたもの）を読み、自作のモジュールを埋め込む（Phase 30。D-252）。
// モジュールの誤り・道具の失敗（落ちた・終わらない・答えが読めない）・埋め込んだあとが 512 KiB を超えるときは Err
// （提出もコピーもしない。F15 の 8・足す条件 b）
fn bundle_python(
    path: &Path,
    file: &str,
    settings: &PythonSettings,
) -> Result<PythonSource, String> {
    let source = read_source(path, file)?;
    let Ok(interpreter) = python::find_interpreter(settings) else {
        return Ok(PythonSource {
            source,
            interpreter: None,
            bundle: None,
        });
    };
    let places = python_bundle::Places {
        interpreter: &interpreter,
        kind: settings.interpreter,
        dir: path
            .parent()
            .ok_or_else(|| format!("「{file}」のフォルダが分かりません"))?,
        library: settings.library.as_deref(),
    };
    let bundle = match python_bundle::bundle(places, &source)? {
        python_bundle::Found::Bundle(bundle) => Some(bundle),
        python_bundle::Found::MainError => None,
    };
    let source = bundle
        .as_ref()
        .and_then(|bundle| bundle.source.clone())
        .unwrap_or(source);
    if source.len() > SOURCE_LIMIT {
        return Err(format!(
            "モジュールを展開したあとの「{file}」は {} KiB あり、AtCoder の上限（512 KiB）を超えています",
            source.len().div_ceil(1024)
        ));
    }
    Ok(PythonSource {
        source,
        interpreter: Some(interpreter),
        bundle,
    })
}

// Python の main.py を読み、自作のモジュールを埋め込み（Phase 30）、提出の前の検査をする（Phase 19 作業 4。D-224）。
// dir はパッケージのディレクトリ。処理系が見つからなくても送れる（展開も、import と版の確かめもできないので、その旨を注意に出す）
pub fn prepare_python(
    root: &Path,
    dir: &Path,
    settings: &PythonSettings,
) -> Result<Prepared, String> {
    // ソースが、リンクなどで作業領域の外を指していないことを確かめる
    let path = dir
        .join(python::SOURCE)
        .canonicalize()
        .map_err(|_| format!("{} が見つかりません", python::SOURCE))?;
    let file = path
        .strip_prefix(root)
        .map_err(|_| "提出するファイルが作業領域の外にあります".to_string())?
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    let found = bundle_python(&path, &file, settings)?;
    let interpreter = settings.interpreter;
    let mut warnings = Vec::new();
    match &found.interpreter {
        Some(local) => {
            match &found.bundle {
                Some(bundle) => warnings.extend(python::submit_warnings(interpreter, bundle)),
                None => warnings
                    .push("import を読めません（構文の誤りがあるかもしれません）".to_string()),
            }
            match python::version(local) {
                Ok(version) => warnings.extend(python::version_warning(interpreter, &version)),
                Err(reason) => warnings.push(reason),
            }
        }
        None => warnings.push(format!(
            "手元に {} が見つからないので、import と版を確かめていません。自作のモジュールも展開していません",
            interpreter.label()
        )),
    }
    Ok(Prepared {
        language: Language::Python,
        source: found.source,
        file,
        warnings,
        python: Some(interpreter),
        expanded: found
            .bundle
            .unwrap_or_default()
            .modules
            .iter()
            .map(|module| Expanded {
                label: module.label(),
                modified_ms: module.modified_ms,
                library: None,
            })
            .collect(),
        rust_check: None,
    })
}

// 提出するファイルを読む（512 KiB まで、UTF-8）。file は知らせに使う名前
fn read_source(path: &Path, file: &str) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|_| format!("「{file}」を読めません"))?;
    if bytes.len() > SOURCE_LIMIT {
        return Err(format!(
            "「{file}」は {} KiB あり、AtCoder の上限（512 KiB）を超えています",
            bytes.len().div_ceil(1024)
        ));
    }
    String::from_utf8(bytes).map_err(|_| format!("「{file}」を読めません（UTF-8 ではない）"))
}

// ---- ページの読み取り ----

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// 「2026-10-26T20:00:00+09:00」「2026-10-17 21:00:30+0900」を UNIX 時間（秒）にする
fn parse_time(text: &str) -> Option<i64> {
    let text = text.trim();
    if !text.is_ascii() || text.len() < 22 || !matches!(text.as_bytes()[10], b'T' | b' ') {
        return None;
    }
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    let offset = &text[19..];
    let sign = match offset.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits = offset[1..].replace(':', "");
    if digits.len() != 4 {
        return None;
    }
    let offset_secs =
        sign * (digits[..2].parse::<i64>().ok()? * 3600 + digits[2..].parse::<i64>().ok()? * 60);
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    // 1970-01-01 からの日数（グレゴリオ暦）
    let (y, m) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let era = y.div_euclid(400);
    let year_of_era = y - era * 400;
    let day_of_year = (153 * m + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset_secs)
}

// 画面に出す形（例：2026-10-26 20:00:00+09:00）
fn display_time(text: &str) -> String {
    text.replacen('T', " ", 1)
}

// コンテストの開催期間（コンテストのページの `var startTime = moment("…")`・`var endTime = moment("…")`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Period {
    pub start: i64,
    pub end: i64,
    pub start_text: String,
    pub end_text: String,
}

impl Period {
    pub fn contains(&self, now: i64) -> bool {
        self.start <= now && now < self.end
    }
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = text.find(start)? + start.len();
    let to = text[from..].find(end)? + from;
    Some(&text[from..to])
}

pub fn parse_period(html: &str) -> Option<Period> {
    let start_text = between(html, "var startTime = moment(\"", "\")")?;
    let end_text = between(html, "var endTime = moment(\"", "\")")?;
    let (start, end) = (parse_time(start_text)?, parse_time(end_text)?);
    (start < end).then(|| Period {
        start,
        end,
        start_text: display_time(start_text),
        end_text: display_time(end_text),
    })
}

// 提出のフォーム（`/contests/{contest}/submit?taskScreenName={task}`）から読むもの
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub csrf: Option<String>,
    // 問題の選択肢（値、表示。例：`abc480_a`、`A - ADjacent`）
    pub tasks: Vec<(String, String)>,
    // その問題の言語の選択肢（値、表示。同じ値は 1 つだけ）
    pub languages: Vec<(String, String)>,
    // Cloudflare の確認（Turnstile）の部品がある
    pub turnstile: bool,
    pub user: Option<String>,
}

// フォームがなければ None（参加の登録が要るコンテストで、登録していないときなど【未確認】）
pub fn parse_form(html: &str, contest: &str, task: &str) -> Option<Form> {
    let document = Document::from(html);
    let action = format!("/contests/{contest}/submit");
    let form = document
        .select("form.form-code-submit")
        .iter()
        .find(|form| form.attr("action").as_deref() == Some(action.as_str()))?;
    let options = |selection: dom_query::Selection| -> Vec<(String, String)> {
        selection
            .iter()
            .filter_map(|option| {
                let value = option.attr("value")?.to_string();
                (!value.is_empty()).then(|| (value, squash(&option.text())))
            })
            .collect()
    };
    let tasks = options(form.select("select[name=\"data.TaskScreenName\"] option"));
    // 言語の選択肢は、問題ごとの `#select-lang-{task}` の中にある
    let mut languages = options(form.select(&format!("#select-lang-{task} select option")));
    if languages.is_empty() {
        languages = options(form.select("#select-lang select option"));
    }
    let mut unique: Vec<(String, String)> = Vec::new();
    for (value, label) in languages {
        if !unique.iter().any(|(seen, _)| *seen == value) {
            unique.push((value, label));
        }
    }
    let csrf = form
        .select("input[name=\"csrf_token\"]")
        .attr("value")
        .map(|value| value.to_string())
        .filter(|value| !value.is_empty());
    let turnstile = html.contains("challenges.cloudflare.com/turnstile")
        || document.select(".cf-challenge, .cf-turnstile").exists();
    Some(Form {
        csrf,
        tasks,
        languages: unique,
        turnstile,
        user: session::user_screen_name(html),
    })
}

// 送るのに使うもの
#[derive(Debug, Clone, PartialEq)]
pub struct Ready {
    pub task_title: String,
    pub language_id: String,
    pub language: String,
    pub csrf: String,
}

// フォームで送れるかを確かめる。言語の選択肢は、language に使うものの最初のもの（D-148・D-209）。送れなければ理由
pub fn check_form(
    form: Option<&Form>,
    task: &str,
    language: Language,
    python: Option<Interpreter>,
) -> Result<Ready, String> {
    let form = form.ok_or_else(|| {
        "提出のフォームが見つかりません（参加の登録が要るコンテストかもしれません）".to_string()
    })?;
    if form.turnstile {
        return Err(
            "提出のページに Cloudflare の確認（Turnstile）があるので、IDE からは送りません"
                .to_string(),
        );
    }
    let csrf = form
        .csrf
        .clone()
        .ok_or_else(|| "提出のフォームを読めません（csrf_token がありません）".to_string())?;
    let (_, task_title) = form
        .tasks
        .iter()
        .find(|(value, _)| value == task)
        .ok_or_else(|| format!("提出のフォームの問題の選択肢に「{task}」がありません"))?;
    let (language_id, language) = form
        .languages
        .iter()
        .find(|(_, label)| language.is_submit_option(label, python))
        .ok_or_else(|| {
            format!(
                "提出のフォームの言語の選択肢に {} がありません",
                python.map_or(language.label(), |interpreter| interpreter.submit_option())
            )
        })?;
    Ok(Ready {
        task_title: task_title.clone(),
        language_id: language_id.clone(),
        language: language.clone(),
        csrf,
    })
}

// 自分の提出の一覧から、その問題の提出のうち、since（UNIX 時間の秒）より後のいちばん新しいものの ID
pub fn newest_submission(html: &str, contest: &str, task: &str, since: i64) -> Option<u64> {
    let document = Document::from(html);
    let link = format!("a[href=\"/contests/{contest}/tasks/{task}\"]");
    document
        .select("table tbody tr")
        .iter()
        .filter_map(|row| {
            if !row.select(&link).exists() {
                return None;
            }
            let time = parse_time(&row.select("time").text())?;
            if time < since {
                return None;
            }
            row.select(".submission-score")
                .attr("data-id")?
                .parse()
                .ok()
        })
        .max()
}

// 提出の判定（状態の JSON の Html と Score から）
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Judge {
    // 判定中（`waiting-judge`）
    pub waiting: bool,
    // ページの表記（例：AC、WA、WJ。判定中は進み具合が入ることがある【未確認】）
    pub label: String,
    // 表記の英語名（例：Accepted）
    pub title: Option<String>,
    pub score: Option<String>,
    // AtCoder のジャッジの値（手元の実行の値とは違う）
    pub time_ms: Option<u64>,
    pub memory_kib: Option<u64>,
}

// 状態の JSON（`{"Result":{"<id>":{"Html":"<td…>","Score":"…"}},"Interval":…}`）を読む。
// 戻り値の 2 つ目は、次に読むまでの間隔（ミリ秒。判定中だけ入る）。形が違えば読めないと返す（推測で埋めない）
pub fn parse_status(body: &str, id: u64) -> Result<(Judge, Option<u64>), String> {
    let value: Value = serde_json::from_str(body)
        .map_err(|_| "判定の状態を読めません（JSON ではありません）".to_string())?;
    let entry = value
        .get("Result")
        .and_then(|result| result.get(id.to_string()))
        .ok_or_else(|| "判定の状態に、この提出がありません".to_string())?;
    let html = entry
        .get("Html")
        .and_then(Value::as_str)
        .ok_or_else(|| "判定の状態を読めません（Html がありません）".to_string())?;
    let score = match entry.get("Score") {
        Some(Value::String(score)) => Some(score.clone()),
        Some(Value::Number(score)) => Some(score.to_string()),
        _ => None,
    };
    let interval = value.get("Interval").and_then(Value::as_u64);
    let document =
        Document::from(format!("<table><tbody><tr>{html}</tr></tbody></table>").as_str());
    let cells: Vec<_> = document.select("td").iter().collect();
    let first = cells
        .first()
        .ok_or_else(|| "判定の状態を読めません（判定の欄がありません）".to_string())?;
    let span = first.select("span").first();
    let label = squash(&if span.exists() {
        span.text()
    } else {
        first.text()
    });
    if label.is_empty() || label.chars().count() > 40 {
        return Err("判定の状態を読めません（判定の表記がありません）".to_string());
    }
    let title = span
        .attr("title")
        .map(|title| squash(&title))
        .filter(|title| !title.is_empty());
    let number_with = |index: usize, unit: &str| {
        cells
            .get(index)
            .and_then(|cell| squash(&cell.text()).strip_suffix(unit)?.trim().parse().ok())
    };
    Ok((
        Judge {
            waiting: first.has_class("waiting-judge"),
            label,
            title,
            score,
            time_ms: number_with(1, " ms"),
            memory_kib: number_with(2, " KiB"),
        },
        interval,
    ))
}

// 受け付けられなかったときのページの知らせ（`.alert-danger` など）
fn alert_text(html: &str) -> Option<String> {
    let document = Document::from(html);
    let text = squash(&document.select(".alert-danger, .alert-warning").text());
    let text = text.trim_start_matches('×').trim().to_string();
    (!text.is_empty()).then(|| text.chars().take(200).collect())
}

fn page_title(html: &str) -> Option<String> {
    let document = Document::from(html);
    let title = squash(&document.select("title").text());
    (!title.is_empty()).then_some(title)
}

// 移動先のパス（`https://atcoder.jp/…` も `/…` も受け付ける。クエリは除く）
fn location_path(location: &str) -> &str {
    let path = location.strip_prefix(BASE).unwrap_or(location);
    path.split('?').next().unwrap_or(path)
}

// ---- 送る ----

// AtCoder とのやり取り。テストでは、手元の http の口と短い間隔を使う
pub struct Remote {
    client: Client,
    base: String,
    // 続けて読むときの間隔（D-111 と同じく 1 秒）
    spacing: Duration,
    // 送ってから、最初に判定を読むまで（公式のページと同じ 5 秒）
    first_wait: Duration,
    // 判定を読み直す間隔の下限（1 秒）
    min_interval: Duration,
    // 判定を追う時間の上限（10 分）
    cap: Duration,
    // 順位表を読むときの上限（Phase 21。D-233。受け取り 20 MB・展開したあと 50 MB）
    large: LargeLimits,
    last: Mutex<Option<Instant>>,
}

impl Remote {
    pub fn app() -> Self {
        Remote {
            client: Client::app(),
            base: BASE.to_string(),
            spacing: Duration::from_secs(1),
            first_wait: Duration::from_secs(5),
            min_interval: Duration::from_secs(1),
            cap: Duration::from_secs(600),
            large: session::STANDINGS_LIMITS,
            last: Mutex::new(None),
        }
    }

    fn pace(&self) {
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(at) = *last {
            let since = at.elapsed();
            if since < self.spacing {
                std::thread::sleep(self.spacing - since);
            }
        }
        *last = Some(Instant::now());
    }

    fn get(&self, path: &str) -> Result<session::Reply, String> {
        self.pace();
        self.client.request(&format!("{}{path}", self.base), &[])
    }

    // 大きい応答（順位表）を、セッションを付けて読む
    fn get_large(&self, path: &str) -> Result<session::Reply, String> {
        self.pace();
        self.client
            .request_large(&format!("{}{path}", self.base), self.large)
    }

    fn post(&self, path: &str, form: &[(&str, &str)]) -> Result<session::Reply, String> {
        self.pace();
        self.client.request(&format!("{}{path}", self.base), form)
    }

    fn public(&self, path: &str) -> Result<session::Reply, String> {
        self.pace();
        self.client.public(&format!("{}{path}", self.base))
    }

    fn logged_in(&self) -> Result<bool, String> {
        self.client.keychain().exists()
    }
}

pub fn submit_url(contest: &str, task: &str) -> String {
    format!("{BASE}/contests/{contest}/submit?taskScreenName={task}")
}

fn detail_url(contest: &str, id: u64) -> String {
    format!("{BASE}/contests/{contest}/submissions/{id}")
}

fn list_url(contest: &str) -> String {
    format!("{BASE}/contests/{contest}/submissions/me")
}

// 確認のダイアログに出すもの
#[derive(Debug, Clone)]
pub struct Confirmation {
    pub contest: String,
    pub task: String,
    pub task_title: String,
    pub end_text: String,
    pub file: String,
    pub size: usize,
    pub language: String,
    pub user: Option<String>,
    pub last_test: String,
    pub warnings: Vec<String>,
    // 注意に添える、ジャッジの環境の出どころ（言語ごと。D-209）
    pub judge_note: &'static str,
    // 展開したものの表示の名前（C++ のヘッダー〔Phase 27。D-248〕・Rust のモジュール〔Phase 28。D-250〕。フルパスは出さない）。
    // 展開しなければ空
    pub expanded: Vec<String>,
    // その行の名前（expanded_title）
    pub expanded_title: &'static str,
    // 展開した Rust のライブラリ（Phase 29。「mylib（src/lib.rs・src/seg.rs）」の形）。なければ空
    pub libraries: Vec<String>,
}

impl Confirmation {
    pub fn message(&self) -> String {
        let size = if self.size < 1024 {
            format!("{} バイト", self.size)
        } else {
            format!("{:.1} KiB", self.size as f64 / 1024.0)
        };
        // 展開したときは、大きさが展開したあとのものであることと、展開したもの（C++ のヘッダー・Rust のモジュール）を出す
        // （Phase 27。D-248。Phase 28。D-250）
        // Rust のライブラリは、別の行に出す（Phase 29。F13 の 14）
        let mut headers = String::new();
        if !self.expanded.is_empty() {
            headers.push_str(&format!(
                "\n{}：{}",
                self.expanded_title,
                self.expanded.join("、")
            ));
        }
        if !self.libraries.is_empty() {
            headers.push_str(&format!(
                "\n展開したライブラリ：{}",
                self.libraries.join("、")
            ));
        }
        let size = if headers.is_empty() {
            size
        } else {
            format!("展開したあと {size}")
        };
        let mut text = format!(
            "次の内容で AtCoder に提出します。提出は取り消せません。\n\n問題：{}「{}」\nコンテスト：{}（終了 {}）\nファイル：{}（{size}）{headers}\n言語：{}\nユーザー：{}\n最後のサンプルテスト：{}",
            self.task,
            self.task_title,
            self.contest,
            self.end_text,
            self.file,
            self.language,
            self.user.as_deref().unwrap_or("（分かりません）"),
            self.last_test,
        );
        if !self.warnings.is_empty() {
            text.push_str("\n\n注意：");
            for warning in &self.warnings {
                text.push_str(&format!("\n・{warning}"));
            }
            text.push_str(&format!("\n（{}）", self.judge_note));
        }
        text
    }
}

// 提出の状態（画面の「提出結果」の 1 行）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SubmissionState {
    // 送ったが、受け付けられなかった
    Rejected,
    // 受け付けられたが、提出の ID を決められなかった
    UnknownId,
    // 判定待ち（WJ）
    Waiting,
    // 判定中（進み具合が取れれば label に入る）
    Judging,
    // 判定が決まった
    Done,
    // 読めなかった（ネットワーク・形の違いなど）。「更新」で読み直せる
    Unreadable,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmissionView {
    // このアプリの中での番号（「更新」に使う）
    pub key: u64,
    pub contest: String,
    pub task: String,
    pub task_title: String,
    // 送った時刻（UNIX 時間のミリ秒）
    pub time_ms: u64,
    pub language: String,
    pub file: String,
    pub submission_id: Option<u64>,
    pub state: SubmissionState,
    // 判定を読み続けている
    pub tracking: bool,
    pub judge: Option<Judge>,
    pub message: Option<String>,
    pub detail_url: Option<String>,
    pub list_url: String,
}

// 提出の結果（画面に返す）
#[derive(Debug, Clone, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum SubmitOutcome {
    // 開催期間の外（開始前を含む）。送らない。「コードをコピーして公式の提出ページを開く」を出す
    OutOfPeriod {
        start: String,
        end: String,
        file: String,
        warnings: Vec<String>,
        submit_url: String,
    },
    // ログインしていない（切れた）。送らない
    NotLoggedIn {
        message: String,
        file: String,
        warnings: Vec<String>,
        submit_url: String,
    },
    // 送らなかった（開催期間・フォームを読めない、Turnstile があるなど）
    Refused {
        reason: String,
        file: String,
        warnings: Vec<String>,
        submit_url: String,
    },
    // ダイアログで「キャンセル」
    Cancelled,
    // 送った（受け付けられなかったときも含む。submission.state を見る）。dialog_skipped は、確認のダイアログを
    // 省いたときの、サンプルテストのケースの数（D-162）
    Sent {
        submission: Box<SubmissionView>,
        #[serde(skip_serializing_if = "Option::is_none")]
        dialog_skipped: Option<usize>,
    },
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

// 開催期間を確かめ、フォームを読み、確認のダイアログ（confirm）で「提出」なら送って、提出の ID を決める。
// on_user は、フォームから読んだユーザー名を知らせる。判定は追わない（track で追う）
#[allow(clippy::too_many_arguments)]
pub fn submit_flow(
    remote: &Remote,
    prepared: &Prepared,
    contest: &str,
    task: &str,
    key: u64,
    last_test: String,
    confirm: impl FnOnce(&Confirmation) -> bool,
    on_user: impl Fn(Option<String>),
) -> SubmitOutcome {
    let refused = |reason: String| {
        if reason == NOT_LOGGED_IN {
            SubmitOutcome::NotLoggedIn {
                message: reason,
                file: prepared.file.clone(),
                warnings: prepared.warnings.clone(),
                submit_url: submit_url(contest, task),
            }
        } else {
            SubmitOutcome::Refused {
                reason,
                file: prepared.file.clone(),
                warnings: prepared.warnings.clone(),
                submit_url: submit_url(contest, task),
            }
        }
    };
    // 1. 開催期間（ログインなしで読めるコンテストのページ。延長などに追いつくため、提出のたびに読む）
    let top = match remote.public(&format!("/contests/{contest}")) {
        Ok(reply) if reply.status == 200 => reply,
        Ok(reply) => {
            return refused(format!(
                "コンテストのページを読めません（HTTP {}）",
                reply.status
            ));
        }
        Err(error) => return refused(format!("コンテストのページを読めません：{error}")),
    };
    let Some(period) = parse_period(&top.body) else {
        return refused("コンテストのページから開催期間を読めません".to_string());
    };
    if !period.contains(now_secs()) {
        return SubmitOutcome::OutOfPeriod {
            start: period.start_text,
            end: period.end_text,
            file: prepared.file.clone(),
            warnings: prepared.warnings.clone(),
            submit_url: submit_url(contest, task),
        };
    }
    // 2. ログイン
    match remote.logged_in() {
        Ok(true) => {}
        Ok(false) => return refused(NOT_LOGGED_IN.to_string()),
        Err(error) => return refused(error),
    }
    // 3. 提出のフォーム
    let page = match remote.get(&format!("/contests/{contest}/submit?taskScreenName={task}")) {
        Ok(reply) if reply.status == 200 => reply,
        Ok(reply) => {
            return refused(format!("提出のページを読めません（HTTP {}）", reply.status));
        }
        Err(error) => return refused(error),
    };
    let form = parse_form(&page.body, contest, task);
    if let Some(form) = &form {
        on_user(form.user.clone());
    }
    let ready = match check_form(form.as_ref(), task, prepared.language, prepared.python) {
        Ok(ready) => ready,
        Err(reason) => return refused(reason),
    };
    // 4. 確認のダイアログ
    let confirmation = Confirmation {
        contest: contest.to_string(),
        task: task.to_string(),
        task_title: ready.task_title.clone(),
        end_text: period.end_text.clone(),
        file: prepared.file.clone(),
        size: prepared.source.len(),
        language: ready.language.clone(),
        user: form.as_ref().and_then(|form| form.user.clone()),
        last_test,
        warnings: prepared.warnings.clone(),
        judge_note: match prepared.language {
            Language::Rust => JUDGE_CRATES_NOTE,
            Language::Cpp => cpp::JUDGE_SUBMIT_NOTE,
            Language::Python => prepared
                .python
                .map_or("", |interpreter| interpreter.submit_note()),
        },
        expanded: prepared.expanded_labels(),
        expanded_title: expanded_title(prepared.language),
        libraries: prepared.library_labels(),
    };
    if !confirm(&confirmation) {
        return SubmitOutcome::Cancelled;
    }
    // ダイアログを待つ間に終わっていれば送らない
    if !period.contains(now_secs()) {
        return refused(format!(
            "開催期間が終わったので送りません（終了 {}）",
            period.end_text
        ));
    }
    // 5. 送る
    let sent_ms = now_ms();
    let mut view = SubmissionView {
        key,
        contest: contest.to_string(),
        task: task.to_string(),
        task_title: ready.task_title.clone(),
        time_ms: sent_ms,
        language: ready.language.clone(),
        file: prepared.file.clone(),
        submission_id: None,
        state: SubmissionState::Rejected,
        tracking: false,
        judge: None,
        message: None,
        detail_url: None,
        list_url: list_url(contest),
    };
    let posted = remote.post(
        &format!("/contests/{contest}/submit"),
        &[
            ("data.TaskScreenName", task),
            ("data.LanguageId", &ready.language_id),
            ("sourceCode", &prepared.source),
            ("csrf_token", &ready.csrf),
        ],
    );
    let posted = match posted {
        Ok(reply) => reply,
        Err(error) if error == NOT_LOGGED_IN => return refused(error),
        Err(error) => {
            // 届いたかどうか分からない。自動では送り直さない
            view.state = SubmissionState::Unreadable;
            view.message = Some(format!(
                "送った結果が分かりません（{error}）。公式の「自分の提出」で確かめてください"
            ));
            return SubmitOutcome::Sent {
                submission: Box::new(view),
                dialog_skipped: None,
            };
        }
    };
    let me = format!("/contests/{contest}/submissions/me");
    if posted.location.as_deref().map(location_path) != Some(me.as_str()) {
        // 受け付けられなかった。知らせのあるページ（移動先か、返ってきたページ）から理由を読む
        let reason = match posted.location.as_deref() {
            Some(location)
                if location_path(location).starts_with(&format!("/contests/{contest}/")) =>
            {
                remote
                    .get(location.strip_prefix(BASE).unwrap_or(location))
                    .ok()
                    .and_then(|reply| alert_text(&reply.body))
            }
            Some(_) => None,
            None => alert_text(&posted.body),
        };
        view.message = Some(match reason {
            Some(reason) => format!("提出が受け付けられませんでした：{reason}"),
            None => format!(
                "提出が受け付けられませんでした（HTTP {}{}）",
                posted.status,
                page_title(&posted.body)
                    .map(|title| format!("、{title}"))
                    .unwrap_or_default()
            ),
        });
        return SubmitOutcome::Sent {
            submission: Box::new(view),
            dialog_skipped: None,
        };
    }
    // 6. 提出の ID（自分の提出の一覧の、その問題のいちばん新しいもの）
    let since = (sent_ms / 1000) as i64 - CLOCK_SLACK_SECS;
    let id = remote
        .get(&me)
        .ok()
        .and_then(|reply| newest_submission(&reply.body, contest, task, since));
    match id {
        Some(id) => {
            view.submission_id = Some(id);
            view.state = SubmissionState::Waiting;
            view.tracking = true;
            view.detail_url = Some(detail_url(contest, id));
        }
        None => {
            view.state = SubmissionState::UnknownId;
            view.message = Some(
                "提出は受け付けられましたが、提出の ID を決められませんでした。公式の「自分の提出」で確かめてください"
                    .to_string(),
            );
        }
    }
    SubmitOutcome::Sent {
        submission: Box::new(view),
        dialog_skipped: None,
    }
}

// ---- 判定を追う ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    // 読めた。tracking が false なら、ここで読むのを止めた（message に理由）
    Judge {
        judge: Judge,
        tracking: bool,
        message: Option<String>,
    },
    // 読めなかった。読むのを止めた
    Unreadable(String),
}

// 次に読むまでの間隔：サーバーの Interval のとおり。ただし下限（1 秒）より短くしない
fn next_wait(interval_ms: u64, min: Duration) -> Duration {
    Duration::from_millis(interval_ms).max(min)
}

// 状態の JSON を、判定が決まるまで読む（first_wait なら、最初は 5 秒待つ）。読むたびに on で知らせる
pub fn track(
    remote: &Remote,
    contest: &str,
    id: u64,
    first_wait: bool,
    on: &mut dyn FnMut(Update),
) {
    let deadline = Instant::now() + remote.cap;
    let mut wait = if first_wait {
        remote.first_wait
    } else {
        Duration::ZERO
    };
    let path = format!("/contests/{contest}/submissions/me/status/json?reload=true&sids[]={id}");
    loop {
        std::thread::sleep(wait);
        let reply = match remote.get(&path) {
            Ok(reply) if reply.status == 200 => reply,
            Ok(reply) => {
                on(Update::Unreadable(format!(
                    "判定の状態を読めません（HTTP {}）",
                    reply.status
                )));
                return;
            }
            Err(error) => {
                on(Update::Unreadable(error));
                return;
            }
        };
        let (judge, interval) = match parse_status(&reply.body, id) {
            Ok(parsed) => parsed,
            Err(error) => {
                on(Update::Unreadable(error));
                return;
            }
        };
        if !judge.waiting {
            on(Update::Judge {
                judge,
                tracking: false,
                message: None,
            });
            return;
        }
        let Some(interval) = interval else {
            on(Update::Judge {
                judge,
                tracking: false,
                message: Some(
                    "判定中ですが、読み直す間隔が届かなかったので止めました。「更新」で読めます"
                        .to_string(),
                ),
            });
            return;
        };
        wait = next_wait(interval, remote.min_interval);
        if Instant::now() + wait > deadline {
            on(Update::Judge {
                judge,
                tracking: false,
                message: Some(format!(
                    "{} 分たっても判定が決まらないので、読むのを止めました。「更新」で読めます",
                    remote.cap.as_secs() / 60
                )),
            });
            return;
        }
        on(Update::Judge {
            judge,
            tracking: true,
            message: None,
        });
    }
}

// 読んだ結果を、画面の 1 行に当てはめる
pub fn apply(view: &mut SubmissionView, update: Update) {
    match update {
        Update::Judge {
            judge,
            tracking,
            message,
        } => {
            view.state = if !judge.waiting {
                SubmissionState::Done
            } else if judge.label.contains('/') {
                SubmissionState::Judging
            } else {
                SubmissionState::Waiting
            };
            view.judge = Some(judge);
            view.tracking = tracking;
            view.message = message;
        }
        Update::Unreadable(error) => {
            view.state = SubmissionState::Unreadable;
            view.tracking = false;
            view.message = Some(format!("判定を取得できませんでした：{error}"));
        }
    }
}

// ---- アプリの中の状態 ----

// このアプリを起動してから IDE で出した提出（保存しない）。送る処理は 1 つずつ
#[derive(Default)]
pub struct SubmitState {
    sending: AtomicBool,
    next_key: AtomicU64,
    list: Mutex<Vec<SubmissionView>>,
    // 実行履歴に残す先（提出ごと。判定が決まったら書き足す）
    places: Mutex<HashMap<u64, HistoryPlace>>,
    tracking: Mutex<HashSet<u64>>,
}

// 送る処理の間だけ持つ印
struct Sending<'a>(&'a AtomicBool);

impl Drop for Sending<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl SubmitState {
    fn begin(&self) -> Result<Sending<'_>, String> {
        if self.sending.swap(true, Ordering::SeqCst) {
            return Err("提出を送っているところです".to_string());
        }
        Ok(Sending(&self.sending))
    }

    fn lock_list(&self) -> std::sync::MutexGuard<'_, Vec<SubmissionView>> {
        self.list
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // 新しい順
    pub fn views(&self) -> Vec<SubmissionView> {
        self.lock_list().iter().rev().cloned().collect()
    }

    fn update(&self, key: u64, change: impl FnOnce(&mut SubmissionView)) -> Option<SubmissionView> {
        let mut list = self.lock_list();
        let view = list.iter_mut().find(|view| view.key == key)?;
        change(view);
        Some(view.clone())
    }

    fn place(&self, key: u64) -> Option<HistoryPlace> {
        self.places
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&key)
            .cloned()
    }

    // 追い始める。すでに追っていれば false
    fn start_tracking(&self, key: u64) -> bool {
        self.tracking
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(key)
    }

    fn stop_tracking(&self, key: u64) {
        self.tracking
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&key);
    }
}

// 実行履歴に残す先（アプリのフォルダと作業領域のルート）
#[derive(Clone)]
pub struct HistoryPlace {
    pub dir: PathBuf,
    pub workspace: String,
}

// 最後のサンプルテストの結果（実行履歴から）。例：「全 4 件中 AC 4 件（10/26 20:12）」
pub fn last_test_summary(
    place: Option<&HistoryPlace>,
    target: &Target,
    source_path: Option<&Path>,
) -> String {
    let none = "このファイルではまだ行っていません".to_string();
    let Some(place) = place else {
        return none;
    };
    let Ok(entries) = history::entries_for(&place.dir, &place.workspace) else {
        return none;
    };
    let Some(entry) = entries.iter().find(|entry| {
        entry.package == target.package
            && entry.bin == target.bin
            && matches!(entry.kind, history::Kind::Test | history::Kind::PartialTest)
    }) else {
        return none;
    };
    let Finish::Tested {
        total,
        accepted,
        failed,
        unjudged,
        interrupted,
        ..
    } = entry.finish
    else {
        return none;
    };
    let mut text = format!("全 {total} 件中 AC {accepted} 件");
    if failed > 0 {
        text.push_str(&format!("、AC 以外 {failed} 件"));
    }
    if unjudged > 0 {
        text.push_str(&format!("、目視確認 {unjudged} 件"));
    }
    if entry.kind == history::Kind::PartialTest {
        text.push_str("、一部のケースだけ");
    }
    if interrupted {
        text.push_str("、中断");
    }
    text.push_str(&format!("（{}）", local_time(entry.time_ms)));
    let modified_after = source_path
        .and_then(|path| std::fs::metadata(path).ok()?.modified().ok())
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .is_some_and(|modified| modified.as_millis() as u64 > entry.time_ms);
    if modified_after {
        text.push_str("。そのあとでファイルが変わっています");
    }
    text
}

// Windows：例：10/26 20:12（手元の時刻）。Unix の localtime_r の代わりに Windows の API で変える
#[cfg(windows)]
fn local_time(ms: u64) -> String {
    match crate::win::local_month_day_time(ms) {
        Some((month, day, hour, minute)) => format!("{month:02}/{day:02} {hour:02}:{minute:02}"),
        None => String::new(),
    }
}

// 例：10/26 20:12（手元の時刻）
#[cfg(unix)]
fn local_time(ms: u64) -> String {
    let secs = (ms / 1000) as libc::time_t;
    // SAFETY: localtime_r は、渡した tm に書くだけ（スレッドごとの領域を使わない）
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
        return String::new();
    }
    format!(
        "{:02}/{:02} {:02}:{:02}",
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min
    )
}

fn emit<R: Runtime>(app: &AppHandle<R>, view: &SubmissionView) {
    let _ = app.emit_to("main", SUBMISSION_EVENT, view);
}

// 判定の通知：settings.json の notify.judge がオンで、IDE の窓が手前にないときだけ（設定は出すときに読み直す）
fn notify_judge<R: Runtime>(app: &AppHandle<R>, task: &str, task_title: &str, judge: &Judge) {
    let Ok(dir) = app.path().app_config_dir() else {
        return;
    };
    let enabled = crate::storage::notify_settings(&dir).judge;
    if crate::notify::should_notify(enabled, crate::notify::main_window_focused(app)) {
        crate::notify::show(app, crate::notify::judge_message(task, task_title, judge));
    }
}

// 判定を追う処理を、別のスレッドで動かす。決まったら実行履歴に判定を書き足す
fn spawn_tracker<R: Runtime>(
    app: AppHandle<R>,
    key: u64,
    contest: String,
    id: u64,
    first_wait: bool,
) {
    if !app.state::<SubmitState>().start_tracking(key) {
        return;
    }
    std::thread::spawn(move || {
        let remote = Remote::app();
        let state = app.state::<SubmitState>();
        let place = state.place(key);
        // 判定の通知（Phase 22。元の版の D-239）は、この追跡で判定が決まったときに 1 回だけ。
        // すでに決まっていた提出を「更新」したときは出さない
        let mut notified = state
            .views()
            .iter()
            .any(|view| view.key == key && view.state == SubmissionState::Done);
        track(&remote, &contest, id, first_wait, &mut |update| {
            let Some(view) = state.update(key, |view| apply(view, update)) else {
                return;
            };
            if view.state == SubmissionState::Done
                && let (Some(place), Some(judge)) = (&place, &view.judge)
            {
                let _ = history::set_submission_verdict(
                    &place.dir,
                    &place.workspace,
                    id,
                    &judge.label,
                    judge.score.as_deref(),
                );
            }
            emit(&app, &view);
            if view.state == SubmissionState::Done
                && !notified
                && let Some(judge) = &view.judge
            {
                notified = true;
                notify_judge(&app, &view.task, &view.task_title, judge);
            }
        });
        state.stop_tracking(key);
    });
}

// 提出の前のサンプルテストの確かめ（Phase 9 作業 2。D-162）
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SampleGate {
    // 最後のサンプルテスト（全ケース）が、今のソースで、すべて AC
    Passed { total: usize },
    // 通っていない（まだ・一部だけ・AC 以外・中断・ビルドできない・そのあとでソースが変わった）
    Failed { reason: String },
    // 確かめられない（ケースがない・目視確認のケースがある）。ダイアログを出し、止めはしない
    Unconfirmed,
}

// entries は実行履歴（新しい順）。source_modified_ms は提出するソースの更新日時
pub fn sample_gate(
    entries: &[history::EntryView],
    target: &Target,
    source_modified_ms: Option<u64>,
    has_cases: bool,
) -> SampleGate {
    let failed = |reason: &str| SampleGate::Failed {
        reason: reason.to_string(),
    };
    if !has_cases {
        return SampleGate::Unconfirmed;
    }
    let Some(entry) = entries.iter().find(|entry| {
        entry.package == target.package
            && entry.bin == target.bin
            && matches!(entry.kind, history::Kind::Test | history::Kind::PartialTest)
    }) else {
        return failed("このファイルではまだサンプルテストを行っていません");
    };
    if entry.kind == history::Kind::PartialTest {
        return failed("最後のサンプルテストが、一部のケースだけでした");
    }
    let Finish::Tested {
        total,
        accepted,
        failed: wrong,
        unjudged,
        interrupted,
        ..
    } = entry.finish
    else {
        return failed("最後のサンプルテストが、ビルドの失敗などで終わっています");
    };
    if interrupted {
        return failed("最後のサンプルテストを止めました");
    }
    if wrong > 0 || total == 0 {
        return SampleGate::Failed {
            reason: format!("全 {total} 件中 AC {accepted} 件"),
        };
    }
    if unjudged > 0 {
        return SampleGate::Unconfirmed;
    }
    if source_modified_ms.is_none_or(|modified| modified > entry.time_ms) {
        return failed("サンプルテストのあとで、ファイルが変わっています");
    }
    SampleGate::Passed { total }
}

// 確認のダイアログを省くか（D-162）。省くなら、サンプルテストのケースの数。
// 提出の前の検査の注意（別の問題のファイルかもしれない・展開できない別ファイルの mod・ジャッジにないクレートなど）があるときは、
// 省かない（Phase 10 作業 2。D-165）
fn dialog_skip(gate: &SampleGate, settings: &SubmitSettings, warnings: &[String]) -> Option<usize> {
    match gate {
        SampleGate::Passed { total } if !settings.confirm_dialog && warnings.is_empty() => {
            Some(*total)
        }
        _ => None,
    }
}

// 展開したものの送る前の確かめ（C++ は文法の確かめ〔Phase 27。D-248〕、Rust はビルドの確かめ〔Phase 29。D-251〕、
// Python は構文の確かめ〔Phase 30。D-252〕）。
// 展開したものを受け取り、通らなければ送らなかった理由を返す
pub type ExpandedCheck = Box<dyn FnOnce(&str) -> Result<(), String> + Send>;

// ネットワークに出る前に止めるか。止めるなら、送らなかった理由。
// 1. サンプルテストが通っていない（submit.testBeforeSubmit のとき。D-162）
// 2. 展開したのに、確かめが通らない・できない（C++ は Phase 27・F10 の 9、Rust は Phase 29・F13、Python は Phase 30・D-252。
//    展開しなければ確かめない）
pub fn refusal_before_network(
    gate: &SampleGate,
    settings: &SubmitSettings,
    prepared: &Prepared,
    expanded_check: Option<ExpandedCheck>,
) -> Option<String> {
    if let SampleGate::Failed { reason } = gate
        && settings.test_before_submit
    {
        return Some(format!(
            "サンプルテストが通っていないので、提出しません（{reason}）"
        ));
    }
    // 確かめを求めるのは、展開したとき（Phase 28 の「Rust は確かめずに送る」〔F12 の 1〕を、Phase 29 で変えた。Phase 30 で Python も）
    if prepared.expanded.is_empty() {
        return None;
    }
    let missing = match prepared.language {
        Language::Cpp => "ヘッダーを展開したものの文法を確かめられないので、提出しません",
        Language::Rust => {
            "モジュール・ライブラリを展開したもののビルドを確かめられないので、提出しません"
        }
        Language::Python => "モジュールを展開したものの構文を確かめられないので、提出しません",
    };
    match expanded_check {
        Some(check) => check(&prepared.source).err(),
        None => Some(missing.to_string()),
    }
}

// 提出の前の確かめに使うもの（commands.rs が settings.json とテストのフォルダから決める。画面からは受け取らない）
pub struct SubmitChecks {
    pub settings: SubmitSettings,
    pub has_cases: bool,
    // 展開したときの確かめ（C++ は文法〔Phase 27〕、Rust はビルド〔Phase 29〕、Python は構文〔Phase 30〕）
    pub expanded_check: Option<ExpandedCheck>,
}

// 「提出」を押したとき（commands.rs から、メインスレッドの外で呼ぶ）
#[allow(clippy::too_many_arguments)]
pub fn submit<R: Runtime>(
    app: &AppHandle<R>,
    prepared: Prepared,
    source_path: Option<PathBuf>,
    target: &Target,
    contest: &str,
    task: &str,
    place: Option<HistoryPlace>,
    checks: SubmitChecks,
) -> Result<SubmitOutcome, String> {
    let state = app.state::<SubmitState>();
    let _sending = state.begin()?;
    let key = state.next_key.fetch_add(1, Ordering::SeqCst) + 1;
    let remote = Remote::app();
    let last_test = last_test_summary(place.as_ref(), target, source_path.as_deref());
    // 提出の前のサンプルテスト（D-162）。通っていなければ、ネットワークに出る前に止める
    let entries = place
        .as_ref()
        .and_then(|place| history::entries_for(&place.dir, &place.workspace).ok())
        .unwrap_or_default();
    let source_modified_ms = source_path
        .as_deref()
        .and_then(|path| std::fs::metadata(path).ok()?.modified().ok())
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map(|modified| modified.as_millis() as u64);
    // C++ で展開したヘッダーの更新時刻も見る（Phase 27。AC27-09）
    let source_modified_ms = prepared.newest_modified_ms(source_modified_ms);
    let gate = sample_gate(&entries, target, source_modified_ms, checks.has_cases);
    if let Some(reason) =
        refusal_before_network(&gate, &checks.settings, &prepared, checks.expanded_check)
    {
        return Ok(SubmitOutcome::Refused {
            reason,
            file: prepared.file.clone(),
            warnings: prepared.warnings.clone(),
            submit_url: submit_url(contest, task),
        });
    }
    let skip_dialog = dialog_skip(&gate, &checks.settings, &prepared.warnings);
    let sessions = app.state::<SessionState>();
    let outcome = submit_flow(
        &remote,
        &prepared,
        contest,
        task,
        key,
        last_test,
        |confirmation| {
            if skip_dialog.is_some() {
                return true;
            }
            // 既定（Enter）は「提出しない」、Esc・× は「キャンセル」。「提出する」を押したときだけ送る（小さな作業 2 の件 1。F28）
            let result = app
                .dialog()
                .message(confirmation.message())
                .title("AtCoder に提出しますか")
                .kind(MessageDialogKind::Warning)
                .buttons(confirm::SUBMIT.buttons())
                .blocking_show_with_result();
            confirm::SUBMIT.accepted(&result)
        },
        |user| {
            if user.is_some() && user != sessions.user() {
                sessions.set_user(user.clone());
                session::notify(
                    app,
                    SessionView {
                        logged_in: true,
                        user_name: user,
                        error: None,
                    },
                );
            }
        },
    );
    let outcome = match outcome {
        SubmitOutcome::Sent { submission, .. } => SubmitOutcome::Sent {
            submission,
            dialog_skipped: skip_dialog,
        },
        other => other,
    };
    match &outcome {
        SubmitOutcome::NotLoggedIn { .. } => {
            sessions.set_user(None);
            if let Ok(view) = sessions.view(&Keychain::app()) {
                session::notify(app, view);
            }
        }
        SubmitOutcome::Sent { submission, .. } => {
            if let Some(place) = &place {
                let entry = history::Entry {
                    time_ms: submission.time_ms,
                    workspace: place.workspace.clone(),
                    package: target.package.clone(),
                    bin: target.bin.clone(),
                    kind: history::Kind::Submit,
                    finish: Finish::Submitted(Box::new(SubmittedRecord {
                        contest: contest.to_string(),
                        task: task.to_string(),
                        submission_id: submission.submission_id,
                        verdict: None,
                        score: None,
                        error: matches!(
                            submission.state,
                            SubmissionState::Rejected | SubmissionState::Unreadable
                        )
                        .then(|| submission.message.clone())
                        .flatten(),
                    })),
                };
                let _ = history::record(&place.dir, entry);
            }
            state.lock_list().push(submission.as_ref().clone());
            if let Some(place) = place {
                state
                    .places
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .insert(submission.key, place);
            }
            emit(app, submission);
            if let Some(id) = submission.submission_id {
                spawn_tracker(app.clone(), submission.key, contest.to_string(), id, true);
            }
        }
        _ => {}
    }
    Ok(outcome)
}

// 「更新」：判定を読み直す。まだ判定中なら、また追う（上限は読み直したときから数える）
pub fn refresh<R: Runtime>(app: &AppHandle<R>, key: u64) -> Result<SubmissionView, String> {
    let state = app.state::<SubmitState>();
    let view = state
        .views()
        .into_iter()
        .find(|view| view.key == key)
        .ok_or_else(|| {
            "その提出は、このアプリを起動してから出したものではありません".to_string()
        })?;
    let id = view
        .submission_id
        .ok_or_else(|| "提出の ID が分からないので、読み直せません".to_string())?;
    let view = state
        .update(key, |view| {
            view.tracking = true;
            view.message = None;
        })
        .unwrap_or(view);
    emit(app, &view);
    spawn_tracker(app.clone(), key, view.contest.clone(), id, false);
    Ok(view)
}

// 公式の提出のページを、既定のブラウザで開く（期間の外・送れなかったときの「コピーして開く」）
pub fn open_submit_page(contest: &str, task: &str) -> Result<(), String> {
    crate::problem::ProblemId::new(contest, task)?;
    crate::open::url(&submit_url(contest, task))
}

// 提出の詳細（id があるとき）か、自分の提出の一覧を、既定のブラウザで開く（「提出結果」・「履歴」の「詳細」「自分の提出」）。
// URL は、ID を確かめてから IDE が組み立てる（画面から URL は受け取らない）
pub fn open_submission_page(contest: &str, id: Option<u64>) -> Result<(), String> {
    crate::problem::ProblemId::new(contest, "x")?;
    crate::open::url(&match id {
        Some(id) => detail_url(contest, id),
        None => list_url(contest),
    })
}

// ---- コンテストの提出状況（Phase 18 作業 4。D-218。docs/phase18/05-contest-plan.md） ----

// 読む「自分の提出」のページの上限（1 ページ 20 件なら 200 件【推測】）
const MAX_STATUS_PAGES: u32 = 10;

// 「自分の提出」の表の 1 行
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MineRow {
    pub id: u64,
    pub task: String,
    // 判定の欄の文字（例：AC、WA、WJ、3/15 WA）
    pub verdict: String,
}

// 「自分の提出」の 1 ページ（`/contests/<コンテスト>/submissions/me?page=<page>`）の行と、次のページへのリンクがあるか。
// 問題のリンク・提出の ID が読めない行は飛ばす
pub fn parse_mine_page(html: &str, contest: &str, page: u32) -> (Vec<MineRow>, bool) {
    let document = Document::from(html);
    let tasks = format!("/contests/{contest}/tasks/");
    let details = format!("/contests/{contest}/submissions/");
    let rows = document
        .select("table tbody tr")
        .iter()
        .filter_map(|row| {
            let task = row.select("a").iter().find_map(|link| {
                let href = link.attr("href")?;
                let task = href.strip_prefix(tasks.as_str())?;
                (!task.is_empty()
                    && task
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
                .then(|| task.to_string())
            })?;
            let id = row
                .select(".submission-score")
                .attr("data-id")
                .and_then(|id| id.parse().ok())
                .or_else(|| {
                    row.select("a").iter().find_map(|link| {
                        link.attr("href")?
                            .strip_prefix(details.as_str())?
                            .parse()
                            .ok()
                    })
                })?;
            let verdict = squash(&row.select("span.label").first().text());
            Some(MineRow {
                id,
                task,
                verdict: if verdict.is_empty() {
                    "?".to_string()
                } else {
                    verdict
                },
            })
        })
        .collect();
    // ページ送りのリンク（`…/submissions/me?page=<次>`。ほかのクエリが付いていてもよい）
    let me = format!("/contests/{contest}/submissions/me");
    let next = format!("page={}", page + 1);
    let has_next = document.select("a").iter().any(|link| {
        link.attr("href").is_some_and(|href| {
            location_path(&href) == me
                && href
                    .split(['?', '&'])
                    .skip(1)
                    .any(|part| part == next.as_str())
        })
    });
    (rows, has_next)
}

// 問題ごとの提出状況
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStatus {
    // 問題 ID（例：abc480_a）
    pub task: String,
    // 例：「A」。問題の一覧にない問題は空
    pub label: String,
    pub title: String,
    // AC の提出がある
    pub accepted: bool,
    // いちばん新しい提出の判定と ID（提出がなければ None）
    pub last: Option<String>,
    pub last_id: Option<u64>,
    // 読んだ提出の数
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContestStatus {
    pub contest: String,
    pub tasks: Vec<TaskStatus>,
    // 読んだ時刻（UNIX 時間のミリ秒）
    pub read_at_ms: u64,
    // 上限のページまで読んでも続きがあった（新しいものだけを数えた）
    pub truncated: bool,
    pub pages: u32,
    // 順位表の結果（Phase 21。D-230）。contest_overview のときだけ。contest_status だけでは None
    pub standings: Option<StandingsOutcome>,
}

// 順位表の結果（Phase 21。D-230・D-233）
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum StandingsOutcome {
    // 読んで計算した。read_at_ms は順位表を読んだ時刻（UNIX 時間のミリ秒）
    // follow は、同じ順位表から作った「追跡」の表（Phase 31。AC31-03。自分の行には自分の ID が入る。13 章の決めたこと 3）
    Read {
        summary: StandingsSummary,
        // Box は、StatusOutcome が大きくなりすぎないため（画面に渡す形は同じ）
        follow: Box<FollowTable>,
        read_at_ms: u64,
    },
    // コンテストが始まる前なので、読まなかった
    NotStarted,
    // 順位表だけ読めなかった（画面は前の結果を残す）
    Failed {
        message: String,
    },
}

// 右下の「追跡」の「更新」の結果（Phase 31。元の版の D-253）
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum FollowOutcome {
    // 読んで取り出した。read_at_ms は順位表を読んだ時刻（UNIX 時間のミリ秒）
    Read { table: FollowTable, read_at_ms: u64 },
    // コンテストが始まる前なので、読まなかった（AC31-06）
    NotStarted,
    // ログインしていない（AC31-05）
    NotLoggedIn,
    Failed { message: String },
}

// コンテストのトップから読んだもの（開始の時刻・Rated の範囲・名前）。アプリを起動している間、
// コンテストごとに 1 回だけ読み、メモリに覚える（ディスクには書かない。Phase 21 の決めたこと 12）。
// Phase 22（5 章の決めたこと 3）：始まる前に読んだものも、読んだ時刻（read_at）を付けて覚える。
// 順位表のためには、始まったあと 1 回だけ読み直す（始まってからのページで Rated の範囲を見る）
#[derive(Debug, Clone)]
struct CachedTop {
    info: ContestInfo,
    // 読んだ時刻（UNIX 時間の秒）
    read_at: i64,
}

#[derive(Default, Clone)]
pub struct TopCache(std::sync::Arc<Mutex<HashMap<String, CachedTop>>>);

impl TopCache {
    fn get(&self, contest: &str) -> Option<CachedTop> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(contest)
            .cloned()
    }

    fn put(&self, contest: &str, info: ContestInfo, read_at: i64) -> CachedTop {
        let top = CachedTop { info, read_at };
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(contest.to_string(), top.clone());
        top
    }
}

// コンテストのトップをログインなしで読む（覚えない）
fn read_top(remote: &Remote, contest: &str) -> Result<ContestInfo, String> {
    let reply = remote.public(&format!("/contests/{contest}?lang=ja"))?;
    if reply.status != 200 {
        return Err(format!(
            "コンテストのページを読めません（HTTP {}）",
            reply.status
        ));
    }
    standings::parse_contest_top(&reply.body).ok_or_else(|| {
        "コンテストのページから開催期間が分かりません（ページの作りが変わったのかもしれません）"
            .to_string()
    })
}

// トップを読んで覚える
fn read_and_remember(remote: &Remote, contest: &str, tops: &TopCache) -> Result<CachedTop, String> {
    let info = read_top(remote, contest)?;
    Ok(tops.put(contest, info, now_secs()))
}

// ツールバーの残り時間（Phase 22。元の版の D-238）に渡す、コンテストの開催期間
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContestPeriod {
    pub contest: String,
    pub name: String,
    // UNIX 時間（秒）
    pub start: i64,
    pub end: i64,
}

// 覚えている開催期間（読まない）。開始の通知の待ち（Phase 22）が使う
pub fn remembered_period(tops: &TopCache, contest: &str) -> Option<ContestPeriod> {
    tops.get(contest).map(|top| ContestPeriod {
        contest: contest.to_string(),
        name: top.info.name,
        start: top.info.start,
        end: top.info.end,
    })
}

// コンテストの開催期間。覚えていればそれを返し、なければトップを 1 回読んで覚える（ログインなし）。
// refresh（残り時間が 0 になったとき）は、覚えている終了の時刻を過ぎていて、終わる前に読んだものだけを 1 回読み直す
// （延長に備える。読んだときにもう終わっていたものは読み直さない。5 章の決めたこと 5）
pub fn contest_period(
    remote: &Remote,
    contest: &str,
    tops: &TopCache,
    refresh: bool,
) -> Result<ContestPeriod, String> {
    crate::problem::ProblemId::new(contest, "x")?;
    let top = match tops.get(contest) {
        Some(top) if refresh && top.read_at < top.info.end && top.info.end <= now_secs() => {
            read_and_remember(remote, contest, tops)?
        }
        Some(top) => top,
        None => read_and_remember(remote, contest, tops)?,
    };
    Ok(ContestPeriod {
        contest: contest.to_string(),
        name: top.info.name,
        start: top.info.start,
        end: top.info.end,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum StatusOutcome {
    Read { status: ContestStatus },
    // ログインしていない（Keychain にない、ログインのページへ移された）
    NotLoggedIn,
    Failed { message: String },
}

// 問題の一覧と、読んだ行から、問題ごとの状況を作る。一覧にない問題の提出は、後ろに足す
pub fn summarize(tasks: &[crate::problem::TaskEntry], rows: &[MineRow]) -> Vec<TaskStatus> {
    let mut list: Vec<TaskStatus> = tasks
        .iter()
        .map(|entry| TaskStatus {
            task: entry.task.clone(),
            label: entry.label.clone(),
            title: entry.title.clone(),
            accepted: false,
            last: None,
            last_id: None,
            count: 0,
        })
        .collect();
    for row in rows {
        let index = match list.iter().position(|status| status.task == row.task) {
            Some(index) => index,
            None => {
                list.push(TaskStatus {
                    task: row.task.clone(),
                    label: String::new(),
                    title: row.task.clone(),
                    accepted: false,
                    last: None,
                    last_id: None,
                    count: 0,
                });
                list.len() - 1
            }
        };
        let status = &mut list[index];
        status.count += 1;
        status.accepted |= row.verdict == "AC";
        if status.last_id.is_none_or(|last| row.id > last) {
            status.last = Some(row.verdict.clone());
            status.last_id = Some(row.id);
        }
    }
    list
}

// 「自分の提出」のページを 1 ページ目から読む。次のページへのリンクがない・新しい行がないところで止める。
// 上限まで読んでも続きがあれば truncated。同じ提出が 2 つのページに出ても（読む間に提出が増えたとき）1 つと数える。
// 1 ページ目の userScreenName（自分の ID）も返す（Phase 21。順位表の自分の行を探すため。メモリの中だけで使う）
struct Mine {
    rows: Vec<MineRow>,
    truncated: bool,
    pages: u32,
    user: Option<String>,
}

fn read_mine(remote: &Remote, contest: &str) -> Result<Mine, String> {
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    let mut user = None;
    for page in 1..=MAX_STATUS_PAGES {
        let reply = remote.get(&format!("/contests/{contest}/submissions/me?page={page}"))?;
        if reply.status != 200 {
            let reason = alert_text(&reply.body)
                .or_else(|| page_title(&reply.body))
                .map(|text| format!("、{text}"))
                .unwrap_or_default();
            return Err(format!(
                "「自分の提出」のページを読めません（HTTP {}{reason}）。コンテストが始まる前か、参加していないのかもしれません",
                reply.status
            ));
        }
        if page == 1 {
            user = session::user_screen_name(&reply.body);
        }
        let (found, has_next) = parse_mine_page(&reply.body, contest, page);
        let before = rows.len();
        for row in found {
            if seen.insert(row.id) {
                rows.push(row);
            }
        }
        if !has_next || rows.len() == before {
            return Ok(Mine {
                rows,
                truncated: false,
                pages: page,
                user,
            });
        }
    }
    Ok(Mine {
        rows,
        truncated: true,
        pages: MAX_STATUS_PAGES,
        user,
    })
}

// 提出状況を読めなかったとき（StatusOutcome の Read でないもの）
enum NotRead {
    NotLoggedIn,
    Failed(String),
}

impl From<NotRead> for StatusOutcome {
    fn from(not_read: NotRead) -> Self {
        match not_read {
            NotRead::NotLoggedIn => StatusOutcome::NotLoggedIn,
            NotRead::Failed(message) => StatusOutcome::Failed { message },
        }
    }
}

// 提出状況を読み、自分の ID と一緒に返す
fn read_status(
    remote: &Remote,
    app_dir: &Path,
    contest: &str,
) -> Result<(ContestStatus, Option<String>), NotRead> {
    crate::problem::ProblemId::new(contest, "x").map_err(NotRead::Failed)?;
    match remote.logged_in() {
        Ok(true) => {}
        Ok(false) => return Err(NotRead::NotLoggedIn),
        Err(message) => return Err(NotRead::Failed(message)),
    }
    let tasks = crate::problem::load_task_list(app_dir, contest, false).map_err(NotRead::Failed)?;
    match read_mine(remote, contest) {
        Ok(mine) => Ok((
            ContestStatus {
                contest: contest.to_string(),
                tasks: summarize(&tasks, &mine.rows),
                read_at_ms: now_ms(),
                truncated: mine.truncated,
                pages: mine.pages,
                standings: None,
            },
            mine.user,
        )),
        Err(message) if message == NOT_LOGGED_IN => Err(NotRead::NotLoggedIn),
        Err(message) => Err(NotRead::Failed(message)),
    }
}

// コンテストの提出状況だけ（Phase 18 の形）。問題の一覧は覚えてあるもの（なければ読む）。
// 画面からは contest_overview を使う（Phase 21）。これは、提出状況だけを確かめる今までのテストのために残す
#[cfg(test)]
pub fn contest_status(remote: &Remote, app_dir: &Path, contest: &str) -> StatusOutcome {
    match read_status(remote, app_dir, contest) {
        Ok((status, _)) => StatusOutcome::Read { status },
        Err(not_read) => not_read.into(),
    }
}

// サイドバーの「コンテスト」（Phase 21。D-230・D-233）：「自分の提出」を読んだあと、続けて順位表を 1 回読み、
// 自分の順位・予想 perf・予想 diff を計算する。コンテストのトップは tops に覚える（ログインなしで読む）。
// 順位表の中身はメモリの中だけで使い、ディスクに書かない。自分の ID（userScreenName）は、順位・予想 perf の所には返さない。
// Phase 31（AC31-03）：同じ順位表から「追跡」の表も作る（follow は設定の追跡するユーザー。読む回数は増えない）。
// 追跡の表の自分の行には、自分の ID が入る（13 章の決めたこと 3。画面に出すため）
pub fn contest_overview(
    remote: &Remote,
    app_dir: &Path,
    contest: &str,
    tops: &TopCache,
    follow: &[String],
) -> StatusOutcome {
    let (mut status, user) = match read_status(remote, app_dir, contest) {
        Ok(read) => read,
        Err(not_read) => return not_read.into(),
    };
    status.standings = Some(
        match read_standings(remote, contest, user.as_deref(), tops, follow) {
            Ok(outcome) => outcome,
            // 順位表でログインのページへ移された（Keychain の値も消えている）
            Err(message) if message == NOT_LOGGED_IN => return StatusOutcome::NotLoggedIn,
            Err(message) => StandingsOutcome::Failed { message },
        },
    );
    StatusOutcome::Read { status }
}

// コンテストのトップ（覚えていればそれ）を見て、始まっていれば、その中身を返す。始まる前なら None（順位表は読まない）
fn started_top(
    remote: &Remote,
    contest: &str,
    tops: &TopCache,
) -> Result<Option<ContestInfo>, String> {
    let mut top = match tops.get(contest) {
        Some(top) => top,
        None => read_and_remember(remote, contest, tops)?,
    };
    if now_secs() < top.info.start {
        return Ok(None);
    }
    // 始まる前に読んだものは、始まったあと 1 回だけ読み直す（5 章の決めたこと 3）
    if top.read_at < top.info.start {
        top = read_and_remember(remote, contest, tops)?;
        if now_secs() < top.info.start {
            return Ok(None);
        }
    }
    Ok(Some(top.info))
}

// 順位表を 1 回読む（セッション付き。大きさの上限は D-233）
fn standings_body(remote: &Remote, contest: &str) -> Result<String, String> {
    let reply = remote.get_large(&format!("/contests/{contest}/standings/json"))?;
    if reply.status != 200 {
        return Err(format!("順位表を読めません（HTTP {}）", reply.status));
    }
    Ok(reply.body)
}

// 始まっていれば順位表を 1 回読み、計算する（Phase 31：追跡の表も作る）
fn read_standings(
    remote: &Remote,
    contest: &str,
    user: Option<&str>,
    tops: &TopCache,
    follow: &[String],
) -> Result<StandingsOutcome, String> {
    let Some(info) = started_top(remote, contest, tops)? else {
        return Ok(StandingsOutcome::NotStarted);
    };
    let body = standings_body(remote, contest)?;
    let (summary, follow) = standings::summarize_with_follow(&body, user, contest, &info, follow)?;
    Ok(StandingsOutcome::Read {
        summary,
        follow: Box::new(follow),
        read_at_ms: now_ms(),
    })
}

// 右下の「追跡」の「更新」（Phase 31。元の版の D-253。AC31-02・05・06）：順位表だけを 1 回読み、
// 自分と追跡するユーザー（follow）の行を取り出す。ログインしていなければ読まない。始まる前なら順位表を読まない。
// me は自分の ID を返す（アプリでは session::login_user。メモリの中の ID か、なければ /home を 1 回読む）。
// 追跡する ID は AtCoder に送らない（順位表全体から手元で取り出す）。順位表の中身はディスクに書かない
pub fn contest_standings(
    remote: &Remote,
    contest: &str,
    tops: &TopCache,
    follow: &[String],
    me: impl FnOnce() -> Result<Option<String>, String>,
) -> FollowOutcome {
    let failed = |message: String| {
        if message == NOT_LOGGED_IN {
            FollowOutcome::NotLoggedIn
        } else {
            FollowOutcome::Failed { message }
        }
    };
    if let Err(message) = crate::problem::ProblemId::new(contest, "x") {
        return failed(message);
    }
    match remote.logged_in() {
        Ok(true) => {}
        Ok(false) => return FollowOutcome::NotLoggedIn,
        Err(message) => return failed(message),
    }
    // トップの Rated の範囲・開始の時刻は、予想 perf に使う（小さな作業 3。読む回数は増えない）
    let info = match started_top(remote, contest, tops) {
        Ok(Some(info)) => info,
        Ok(None) => return FollowOutcome::NotStarted,
        Err(message) => return failed(message),
    };
    let me = match me() {
        Ok(me) => me,
        Err(message) => return failed(message),
    };
    let body = match standings_body(remote, contest) {
        Ok(body) => body,
        Err(message) => return failed(message),
    };
    match standings::follow_table(&body, me.as_deref(), contest, &info, follow) {
        Ok(table) => FollowOutcome::Read {
            table,
            read_at_ms: now_ms(),
        },
        Err(message) => failed(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{TestKeychain, decode};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    const SUBMIT_PAGE: &str = include_str!("../testdata/phase6/submit-ended.html");
    const MINE_PAGE: &str = include_str!("../testdata/phase6/submissions-me.html");
    const STATUS_AC: &str = include_str!("../testdata/phase6/status-ac.json");
    // 判定中の状態の JSON は、まだ手に入っていない（P3 で確かめる）。公式の contest.js の読み方（td に waiting-judge）に合わせて作ったもの
    const STATUS_JUDGING: &str = r#"{"Result":{"123":{"Html":"<td class='text-center waiting-judge' data-id='123'><span class='label label-default' data-toggle='tooltip' data-placement='top' title=\"Judging\">3/20</span></td>","Score":"0"}},"Interval":5}"#;

    // 期間中のフォーム：終わったコンテストのページから、Turnstile の部品を外したもの
    fn open_form(contest: &str) -> String {
        SUBMIT_PAGE
            .replace("abc480", contest)
            .replace(
                "challenges.cloudflare.com/turnstile",
                "example.invalid/removed",
            )
            .replace("cf-challenge", "removed")
    }

    // UNIX 時間（秒）を「2026-10-26T20:00:00+09:00」（sep が T）・「2026-10-26 20:00:00+0900」（sep が空白）にする
    fn jst(unix: i64, sep: char) -> String {
        let local = unix + 9 * 3600;
        let (days, secs) = (local.div_euclid(86_400), local.rem_euclid(86_400));
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        let offset = if sep == 'T' { "+09:00" } else { "+0900" };
        format!(
            "{year:04}-{month:02}-{day:02}{sep}{:02}:{:02}:{:02}{offset}",
            secs / 3600,
            secs % 3600 / 60,
            secs % 60
        )
    }

    fn top_page(start: i64, end: i64) -> String {
        format!(
            "<script>var startTime = moment(\"{}\");\nvar endTime = moment(\"{}\");</script>",
            jst(start, 'T'),
            jst(end, 'T')
        )
    }

    fn mine_page(contest: &str, rows: &[(&str, u64, i64)]) -> String {
        let rows: String = rows
            .iter()
            .map(|(task, id, time)| {
                format!(
                    "<tr><td><time class='fixtime fixtime-second'>{}</time></td><td><a href=\"/contests/{contest}/tasks/{task}\">A</a></td><td class=\"text-right submission-score\" data-id=\"{id}\">0</td></tr>",
                    jst(*time, ' ')
                )
            })
            .collect();
        format!("<table><thead><tr><th>t</th></tr></thead><tbody>{rows}</tbody></table>")
    }

    // 受け取った要求（方法、パスとクエリ、見出し、本文）
    #[derive(Debug, Clone)]
    struct Request {
        method: String,
        target: String,
        head: String,
        body: String,
    }

    type Route = dyn Fn(&Request, usize) -> String + Send + Sync;

    // 手元の http の口。route は、要求と、同じ方法・パスの何回目か（0 から）から、応答の全体を返す
    fn fake(route: Arc<Route>) -> (String, Arc<Mutex<Vec<Request>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let seen = Arc::new(Mutex::new(Vec::<Request>::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let target = parts.next().unwrap_or("").to_string();
                let (mut head, mut length, mut expect) = (String::new(), 0, false);
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let lower = line.to_ascii_lowercase();
                    if let Some(value) = lower.strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    expect |= lower.starts_with("expect: 100-continue");
                    if line == "\r\n" {
                        break;
                    }
                    head.push_str(&line);
                }
                if expect {
                    reader
                        .get_mut()
                        .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
                        .unwrap();
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let request = Request {
                    method,
                    target,
                    head,
                    body: String::from_utf8(body).unwrap(),
                };
                let nth = {
                    let mut seen = log.lock().unwrap();
                    let nth = seen
                        .iter()
                        .filter(|r| r.method == request.method && r.target == request.target)
                        .count();
                    seen.push(request.clone());
                    nth
                };
                let response = route(&request, nth);
                let _ = reader.get_mut().write_all(response.as_bytes());
            }
        });
        (base, seen)
    }

    fn ok(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn redirect(location: &str, cookie: Option<&str>) -> String {
        let cookie = cookie
            .map(|value| format!("Set-Cookie: REVEL_SESSION={value}; Path=/; HttpOnly\r\n"))
            .unwrap_or_default();
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {location}\r\n{cookie}Content-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    fn not_found() -> String {
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
    }

    fn remote(keychain: &TestKeychain, base: &str) -> Remote {
        Remote {
            client: keychain.client(),
            base: base.to_string(),
            spacing: Duration::ZERO,
            first_wait: Duration::ZERO,
            min_interval: Duration::from_millis(1),
            cap: Duration::from_secs(5),
            large: session::STANDINGS_LIMITS,
            last: Mutex::new(None),
        }
    }

    fn prepared() -> Prepared {
        Prepared {
            language: Language::Rust,
            source: "fn main() {\n    println!(\"a\\\\b \\\" あ\");\n}\n".to_string(),
            file: "src/bin/a.rs".to_string(),
            warnings: vec!["注意の例".to_string()],
            python: None,
            expanded: Vec::new(),
            rust_check: None,
        }
    }

    fn form_fields(body: &str) -> Vec<(String, String)> {
        body.split('&')
            .map(|pair| {
                let (key, value) = pair.split_once('=').unwrap();
                (decode(key), decode(value))
            })
            .collect()
    }

    // 期間中のコンテスト x の、ふつうの応答
    fn contest_routes(post: fn(usize) -> String) -> Arc<Route> {
        Arc::new(move |request: &Request, nth: usize| {
            let now = now_secs();
            match (request.method.as_str(), request.target.as_str()) {
                ("GET", "/contests/x") => ok(&top_page(now - 3600, now + 3600)),
                ("GET", "/contests/x/submit?taskScreenName=x_a") => ok(&open_form("x")),
                ("POST", "/contests/x/submit") => post(nth),
                ("GET", "/contests/x/submissions/me") => ok(&mine_page(
                    "x",
                    &[
                        ("x_a", 100, now - 4000),
                        ("x_b", 124, now),
                        ("x_a", 123, now),
                    ],
                )),
                ("GET", "/contests/x/submissions/me/status/json?reload=true&sids[]=123") => {
                    ok(if nth == 0 {
                        STATUS_JUDGING
                    } else {
                        STATUS_AC_123
                    })
                }
                _ => not_found(),
            }
        })
    }

    const STATUS_AC_123: &str = r#"{"Result":{"123":{"Html":"<td class='text-center'><span class='label label-success' data-toggle='tooltip' data-placement='top' title=\"Accepted\">AC</span></td><td class='text-right'>30 ms</td><td class='text-right'>4000 KiB</td>","Score":"400"}}}"#;

    #[test]
    fn lists_the_68_judge_crates() {
        assert_eq!(JUDGE_CRATES.len(), 68);
        let mut names: Vec<&str> = JUDGE_CRATES.iter().map(|(name, _)| *name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 68);
        assert_eq!(judge_version("proconio"), Some("0.5.0"));
        assert_eq!(judge_version("ac_library_rs"), Some("0.2.0"));
        assert_eq!(judge_version("serde"), None);
    }

    #[test]
    fn warns_when_bin_and_task_letters_differ() {
        let two = ["a".to_string(), "b".to_string()];
        assert!(bin_task_warning(&two, "a", "abc480_b").is_some());
        assert_eq!(bin_task_warning(&two, "a", "abc480_a"), None);
        assert_eq!(bin_task_warning(&two, "A", "abc480_a"), None);
        assert_eq!(bin_task_warning(&["a".to_string()], "a", "abc480_b"), None);
        let compete = ["abc480-a".to_string(), "abc480-b".to_string()];
        assert!(bin_task_warning(&compete, "abc480-a", "abc480_b").is_some());
        assert_eq!(bin_task_warning(&compete, "abc480-b", "abc480_b"), None);
        // 記号の形でない名前は比べない
        let named = ["main".to_string(), "tool".to_string()];
        assert_eq!(bin_task_warning(&named, "main", "abc480_b"), None);
    }

    #[test]
    fn warns_when_folder_problem_differs() {
        let id = |contest: &str, task: &str| crate::problem::ProblemId::new(contest, task).unwrap();
        let folder = id("abc480", "abc480_a");
        assert_eq!(
            folder_problem_warning(Some(&folder), &id("abc480", "abc480_a")),
            None
        );
        assert_eq!(
            folder_problem_warning(None, &id("abc480", "abc480_b")),
            None
        );
        let other = folder_problem_warning(Some(&folder), &id("abc480", "abc480_b")).unwrap();
        assert!(other.contains("abc480_a") && other.contains("abc480_b"));
        // 問題 ID が同じでもコンテストが違えば知らせる（ABC と ARC の同時開催の問題など）
        assert!(
            folder_problem_warning(Some(&id("arc058", "arc058_a")), &id("abc042", "arc058_a"))
                .is_some()
        );
    }

    fn dependency(name: &str, source: Option<&str>, kind: Option<&str>) -> MetaDependency {
        MetaDependency {
            name: name.to_string(),
            source: source.map(str::to_string),
            kind: kind.map(str::to_string),
            owner: None,
        }
    }

    #[test]
    fn compares_crates_with_the_judge() {
        let registry = Some("registry+https://github.com/rust-lang/crates.io-index");
        let dependencies = [
            dependency("proconio", registry, None),
            dependency("ac-library-rs", registry, None),
            dependency("serde", registry, None),
            dependency("mylib", None, None),
            dependency("gitlib", Some("git+https://example.com/x"), None),
            dependency("criterion", registry, Some("dev")),
        ];
        let lock = "version = 4\n\n[[package]]\nname = \"proconio\"\nversion = \"0.4.5\"\nsource = \"registry+…\"\n\n[[package]]\nname = \"ac-library-rs\"\nversion = \"0.2.0\"\n";
        let warnings = crate_warnings(&dependencies, Some(lock));
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        assert!(
            warnings[0].contains("proconio")
                && warnings[0].contains("0.4.5")
                && warnings[0].contains("0.5.0")
        );
        assert!(warnings[1].contains("serde") && warnings[1].contains("ジャッジにありません"));
        assert!(warnings[2].contains("mylib") && warnings[2].contains("パスか git"));
        assert!(warnings[3].contains("gitlib"));
        // Cargo.lock がなければ、版は比べられないと出す
        let warnings = crate_warnings(&dependencies[..2], None);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("Cargo.lock"));
    }

    #[test]
    fn parses_times_and_the_contest_period() {
        assert_eq!(parse_time("2026-10-26T20:00:00+09:00"), Some(1_793_012_400));
        assert_eq!(parse_time("2026-10-26 20:00:00+0900"), Some(1_793_012_400));
        assert_eq!(parse_time("2026-10-26T11:00:00+00:00"), Some(1_793_012_400));
        assert_eq!(parse_time("1970-01-01T09:00:00+09:00"), Some(0));
        for bad in [
            "",
            "2026-10-26",
            "2026-13-01T00:00:00+09:00",
            "2026-10-26T20:00:00Z",
            "２０２６-10-26T20:00:00+09:00",
        ] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
        let period = parse_period(SUBMIT_PAGE).unwrap();
        assert_eq!(
            period.start,
            parse_time("2026-10-17T21:00:00+09:00").unwrap()
        );
        assert_eq!(period.end - period.start, 100 * 60);
        assert_eq!(period.end_text, "2026-10-17 22:40:00+09:00");
        assert!(period.contains(period.start) && !period.contains(period.end));
        assert_eq!(parse_period("<html></html>"), None);
        assert_eq!(jst(1_793_012_400, 'T'), "2026-10-26T20:00:00+09:00");
    }

    #[cfg(unix)]
    #[test]
    fn prepares_a_cpp_submission() {
        let base =
            std::env::temp_dir().join(format!("atcoder-studio-submit-cpp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("abc480/abc480_a")).unwrap();
        let root = base.canonicalize().unwrap();
        let dir = root.join("abc480/abc480_a");
        let source = "#include <bits/stdc++.h>\n  # include \"lib/x.hpp\"\n// #include \"y.hpp\" も行ごとに見る\n#include<atcoder/all>\nint main() {}\n";
        std::fs::write(dir.join("main.cpp"), source).unwrap();
        let prepared =
            prepare_cpp(&root, &dir, Some("15.2.0"), &cpp::CppSettings::default()).unwrap();
        assert_eq!(prepared.language, Language::Cpp);
        assert_eq!(prepared.file, "abc480/abc480_a/main.cpp");
        assert_eq!(prepared.source, source);
        assert_eq!(
            prepared.warnings,
            [
                "展開できないヘッダーを読む #include（#include \"lib/x.hpp\"（見つからない））があります。ジャッジには、このファイルだけが置かれます"
            ]
        );
        // 手元の GCC の版が違うと知らせる
        std::fs::write(dir.join("main.cpp"), "int main() {}\n").unwrap();
        assert_eq!(
            prepare_cpp(&root, &dir, Some("14.2.0"), &cpp::CppSettings::default())
                .unwrap()
                .warnings,
            ["手元の GCC（14.2.0）は、ジャッジ（15.2.0）と版が違います"]
        );
        assert!(
            prepare_cpp(&root, &dir, None, &cpp::CppSettings::default())
                .unwrap()
                .warnings
                .is_empty()
        );
        // 大きすぎる・作業領域の外を指すリンク・ない
        std::fs::write(dir.join("main.cpp"), vec![b'a'; SOURCE_LIMIT + 1]).unwrap();
        assert!(
            prepare_cpp(&root, &dir, None, &cpp::CppSettings::default())
                .unwrap_err()
                .contains("512 KiB")
        );
        let outside = std::env::temp_dir().join(format!(
            "atcoder-studio-submit-cpp-outside-{}",
            std::process::id()
        ));
        std::fs::write(&outside, "int main() {}\n").unwrap();
        std::fs::remove_file(dir.join("main.cpp")).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("main.cpp")).unwrap();
        assert!(
            prepare_cpp(&root, &dir, None, &cpp::CppSettings::default())
                .unwrap_err()
                .contains("作業領域の外")
        );
        std::fs::remove_file(dir.join("main.cpp")).unwrap();
        assert!(
            prepare_cpp(&root, &dir, None, &cpp::CppSettings::default())
                .unwrap_err()
                .contains("main.cpp が見つかりません")
        );
        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir_all(&base);
    }

    // prepares_a_cpp_submission の Windows 版（段階 5 T2）。作業領域の外を指すリンクは、ファイルのシンボリックリンクの
    // 代わりに、フォルダのジャンクション（win.rs の TestJunction）で作る。値は Unix 版と同じ偽のもの
    #[cfg(windows)]
    #[test]
    fn prepares_a_cpp_submission_on_windows() {
        let base = std::env::temp_dir().join(format!(
            "atcoder-studio-submit-cpp-win-{}",
            std::process::id()
        ));
        let outside = std::env::temp_dir().join(format!(
            "atcoder-studio-submit-cpp-win-outside-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(base.join("abc480/abc480_a")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let root = base.canonicalize().unwrap();
        let dir = root.join("abc480/abc480_a");
        let source = "#include <bits/stdc++.h>\n  # include \"lib/x.hpp\"\n// #include \"y.hpp\" も行ごとに見る\n#include<atcoder/all>\nint main() {}\n";
        std::fs::write(dir.join("main.cpp"), source).unwrap();
        let prepared =
            prepare_cpp(&root, &dir, Some("15.2.0"), &cpp::CppSettings::default()).unwrap();
        assert_eq!(prepared.language, Language::Cpp);
        // Windows でも、作業領域からのパスは `/` でつなぐ
        assert_eq!(prepared.file, "abc480/abc480_a/main.cpp");
        assert_eq!(prepared.source, source);
        assert_eq!(
            prepared.warnings,
            [
                "展開できないヘッダーを読む #include（#include \"lib/x.hpp\"（見つからない））があります。ジャッジには、このファイルだけが置かれます"
            ]
        );
        // 手元の GCC の版が違うと知らせる
        std::fs::write(dir.join("main.cpp"), "int main() {}\n").unwrap();
        assert_eq!(
            prepare_cpp(&root, &dir, Some("14.2.0"), &cpp::CppSettings::default())
                .unwrap()
                .warnings,
            ["手元の GCC（14.2.0）は、ジャッジ（15.2.0）と版が違います"]
        );
        assert!(
            prepare_cpp(&root, &dir, None, &cpp::CppSettings::default())
                .unwrap()
                .warnings
                .is_empty()
        );
        // 大きすぎる
        std::fs::write(dir.join("main.cpp"), vec![b'a'; SOURCE_LIMIT + 1]).unwrap();
        assert!(
            prepare_cpp(&root, &dir, None, &cpp::CppSettings::default())
                .unwrap_err()
                .contains("512 KiB")
        );
        // 作業領域の外を指すリンク：abc480_b を、外のフォルダへのジャンクションにする
        std::fs::write(outside.join("main.cpp"), "int main() {}\n").unwrap();
        let linked = root.join("abc480/abc480_b");
        let junction = crate::win::TestJunction::new(&linked, &outside);
        assert!(
            prepare_cpp(&root, &linked, None, &cpp::CppSettings::default())
                .unwrap_err()
                .contains("作業領域の外")
        );
        // 先にジャンクションだけを消す（あとの remove_dir_all が、指す先をたどらないように）
        drop(junction);
        // ない
        std::fs::remove_file(dir.join("main.cpp")).unwrap();
        assert!(
            prepare_cpp(&root, &dir, None, &cpp::CppSettings::default())
                .unwrap_err()
                .contains("main.cpp が見つかりません")
        );
        let _ = std::fs::remove_dir_all(&outside);
        let _ = std::fs::remove_dir_all(&base);
    }

    // Phase 27：C++ の展開の試しの場所（作業領域とアプリのフォルダの libraries/cpp）。値は偽のもの、中身は小さなもの
    struct CppPlace {
        base: PathBuf,
        root: PathBuf,
        dir: PathBuf,
        lib: PathBuf,
    }

    impl CppPlace {
        fn new(name: &str) -> CppPlace {
            let base = std::env::temp_dir().join(format!(
                "atcoder-studio-submit-bundle-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join("ws/abc480/abc480_a")).unwrap();
            std::fs::create_dir_all(base.join("app/libraries/cpp")).unwrap();
            let root = base.join("ws").canonicalize().unwrap();
            let dir = root.join("abc480/abc480_a");
            let lib = base.join("app/libraries/cpp").canonicalize().unwrap();
            CppPlace {
                base,
                root,
                dir,
                lib,
            }
        }

        fn settings(&self) -> cpp::CppSettings {
            cpp::CppSettings {
                compiler: String::new(),
                ac_library: None,
                library: Some(self.lib.clone()),
            }
        }
    }

    impl Drop for CppPlace {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    // Phase 27（AC27-02・04・07）：提出するのは展開したもの。注意は展開できないものだけ。展開したヘッダーを持つ
    #[test]
    fn prepares_an_expanded_cpp_submission() {
        let place = CppPlace::new("expanded");
        std::fs::write(place.lib.join("seg.hpp"), "#pragma once\nint seg();\n").unwrap();
        let source = "#include <vector>\n#include \"seg.hpp\"\n#include \"none.hpp\"\nint main() { return 0; }\n";
        std::fs::write(place.dir.join("main.cpp"), source).unwrap();
        let prepared = prepare_cpp(&place.root, &place.dir, None, &place.settings()).unwrap();
        assert_eq!(prepared.file, "abc480/abc480_a/main.cpp");
        assert_eq!(
            prepared.source,
            "#include <vector>\n// ---- 展開：seg.hpp ----\nint seg();\n// ---- ここまで：seg.hpp ----\n#include \"none.hpp\"\nint main() { return 0; }\n"
        );
        assert_eq!(prepared.expanded_labels(), ["seg.hpp（libraries/cpp）"]);
        assert_eq!(
            prepared.warnings,
            [
                "展開できないヘッダーを読む #include（#include \"none.hpp\"（見つからない））があります。ジャッジには、このファイルだけが置かれます"
            ]
        );
        // 展開できるものだけなら、注意は出ない（確認のダイアログを省ける。足す条件 g）
        std::fs::write(place.dir.join("main.cpp"), "#include \"seg.hpp\"\n").unwrap();
        let prepared = prepare_cpp(&place.root, &place.dir, None, &place.settings()).unwrap();
        assert!(prepared.warnings.is_empty(), "{:?}", prepared.warnings);
        assert_eq!(prepared.expanded.len(), 1);
        // libraries/cpp がなければ、見つからないと知らせる
        let none = cpp::CppSettings::default();
        let prepared = prepare_cpp(&place.root, &place.dir, None, &none).unwrap();
        assert!(prepared.expanded.is_empty());
        assert_eq!(prepared.warnings.len(), 1);
        assert!(prepared.warnings[0].contains("seg.hpp\"（見つからない）"));
    }

    // Phase 27：展開したあとが 512 KiB を超えるなら送らない（D-248）
    #[test]
    fn refuses_an_expanded_source_over_the_limit() {
        let place = CppPlace::new("limit");
        let half = format!("// {}\n", "a".repeat(300 * 1024));
        std::fs::write(place.lib.join("a.hpp"), &half).unwrap();
        std::fs::write(place.lib.join("b.hpp"), &half).unwrap();
        std::fs::write(
            place.dir.join("main.cpp"),
            "#include \"a.hpp\"\n#include \"b.hpp\"\n",
        )
        .unwrap();
        let error = prepare_cpp(&place.root, &place.dir, None, &place.settings()).unwrap_err();
        assert!(error.contains("展開したあと"), "{error}");
        assert!(error.contains("512 KiB"), "{error}");
    }

    // 足す条件 c：注意・確認のダイアログに、絶対パスが入らない（展開したヘッダーは相対の名前だけ）
    #[test]
    fn keeps_absolute_paths_out_of_the_dialog() {
        let place = CppPlace::new("dialog");
        std::fs::create_dir_all(place.lib.join("graph")).unwrap();
        std::fs::write(place.lib.join("graph/d.hpp"), "int d();\n").unwrap();
        std::fs::write(place.dir.join("near.hpp"), "int near();\n").unwrap();
        let absolute = place.lib.join("graph/d.hpp");
        std::fs::write(
            place.dir.join("main.cpp"),
            format!(
                "#include \"graph/d.hpp\"\n#include \"near.hpp\"\n#include \"{}\"\nint main() {{ return 0; }}\n",
                absolute.display()
            ),
        )
        .unwrap();
        let prepared = prepare_cpp(&place.root, &place.dir, None, &place.settings()).unwrap();
        assert_eq!(
            prepared.warnings,
            [
                "展開できないヘッダーを読む #include（#include \"（絶対パス）\"（作業領域・libraries/cpp・AC Library の外））があります。ジャッジには、このファイルだけが置かれます"
            ]
        );
        let confirmation = Confirmation {
            contest: "abc480".into(),
            task: "abc480_a".into(),
            task_title: "A - 例".into(),
            end_text: "2026-10-26 21:00:00+09:00".into(),
            file: prepared.file.clone(),
            size: prepared.source.len(),
            language: "C++23 (GCC 15.2.0)".into(),
            user: None,
            last_test: "なし".into(),
            warnings: prepared.warnings.clone(),
            judge_note: cpp::JUDGE_SUBMIT_NOTE,
            expanded: prepared.expanded_labels(),
            expanded_title: expanded_title(Language::Cpp),
            libraries: Vec::new(),
        };
        let message = confirmation.message();
        assert!(
            message.contains(
                "展開したヘッダー：graph/d.hpp（libraries/cpp）、near.hpp（main.cpp の隣）"
            ),
            "{message}"
        );
        assert!(message.contains("main.cpp（展開したあと "), "{message}");
        let base = place.base.to_string_lossy().into_owned();
        for bad in [base.as_str(), ":\\", ":/", "/Users/", "\\\\?\\"] {
            assert!(!message.contains(bad), "{bad:?}：{message}");
        }
        // ヘッダーを展開しなければ、今までどおり（展開の行も「展開したあと」もない。AC27-10）
        let plain = Confirmation {
            expanded: Vec::new(),
            warnings: Vec::new(),
            ..confirmation
        };
        let message = plain.message();
        assert!(!message.contains("展開"), "{message}");
    }

    // Phase 27（AC27-09）：サンプルテストのあとに変わったかは、展開したヘッダーの更新時刻も見る
    #[test]
    fn checks_the_header_times_after_the_sample_test() {
        let header = |modified_ms| Expanded {
            label: "seg.hpp（libraries/cpp）".into(),
            modified_ms,
            library: None,
        };
        let mut prepared = prepared();
        assert_eq!(prepared.newest_modified_ms(Some(500)), Some(500));
        prepared.expanded = vec![header(Some(1500)), header(None), header(Some(700))];
        assert_eq!(prepared.newest_modified_ms(Some(500)), Some(1500));
        assert_eq!(prepared.newest_modified_ms(Some(2000)), Some(2000));
        // 提出するファイルの更新時刻が分からなければ、分からないまま（sample_gate は「変わった」とみなす）
        assert_eq!(prepared.newest_modified_ms(None), None);
        let target = Target {
            package: "abc480_a".to_string(),
            bin: "main".to_string(),
            language: Language::Cpp,
        };
        let entry = history::EntryView {
            time_ms: 1000,
            package: "abc480_a".to_string(),
            bin: "main".to_string(),
            kind: history::Kind::Test,
            finish: Finish::Tested {
                total: 2,
                accepted: 2,
                failed: 0,
                unjudged: 0,
                interrupted: false,
                max_elapsed_ms: None,
            },
        };
        assert_eq!(
            sample_gate(
                std::slice::from_ref(&entry),
                &target,
                prepared.newest_modified_ms(Some(500)),
                true
            ),
            SampleGate::Failed {
                reason: "サンプルテストのあとで、ファイルが変わっています".to_string()
            }
        );
        prepared.expanded = vec![header(Some(900))];
        assert_eq!(
            sample_gate(
                std::slice::from_ref(&entry),
                &target,
                prepared.newest_modified_ms(Some(500)),
                true
            ),
            SampleGate::Passed { total: 2 }
        );
    }

    // Phase 27（AC27-08・F10 の 9）：ネットワークに出る前に止めるもの。サンプルテストの確かめが先で、
    // 文法の確かめはヘッダーを展開したときだけ
    #[test]
    fn refuses_before_the_network() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicUsize;
        let header = Expanded {
            label: "seg.hpp（libraries/cpp）".into(),
            modified_ms: None,
            library: None,
        };
        let plain = prepared();
        let expanded = Prepared {
            language: Language::Cpp,
            source: "// ---- 展開：seg.hpp ----\n".into(),
            expanded: vec![header],
            ..prepared()
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let check = |result: Result<(), String>| -> Option<ExpandedCheck> {
            let calls = calls.clone();
            Some(Box::new(move |source: &str| {
                assert!(source.contains("展開：seg.hpp"));
                calls.fetch_add(1, Ordering::SeqCst);
                result
            }))
        };
        let on = SubmitSettings {
            test_before_submit: true,
            confirm_dialog: true,
        };
        let off = SubmitSettings {
            test_before_submit: false,
            confirm_dialog: true,
        };
        let failed = SampleGate::Failed {
            reason: "全 2 件中 AC 1 件".into(),
        };
        let passed = SampleGate::Passed { total: 2 };
        // サンプルテストが通っていなければ、文法の確かめはしない
        assert_eq!(
            refusal_before_network(&failed, &on, &expanded, check(Ok(()))),
            Some("サンプルテストが通っていないので、提出しません（全 2 件中 AC 1 件）".into())
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        // 展開していなければ、文法の確かめはしない（AC27-10）
        assert_eq!(
            refusal_before_network(&passed, &on, &plain, check(Err("x".into()))),
            None
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        // 展開したら確かめる。通らなければ、その理由で止める
        assert_eq!(
            refusal_before_network(&passed, &on, &expanded, check(Err("文法のエラー".into()))),
            Some("文法のエラー".into())
        );
        assert_eq!(
            refusal_before_network(&passed, &on, &expanded, check(Ok(()))),
            None
        );
        // 提出の前のサンプルテストがオフで通っていないときも、文法は確かめる
        assert_eq!(
            refusal_before_network(&failed, &off, &expanded, check(Ok(()))),
            None
        );
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        // 確かめる手段がなければ送らない
        assert!(
            refusal_before_network(&passed, &on, &expanded, None)
                .is_some_and(|reason| reason.contains("文法"))
        );
    }

    // Phase 27（AC27-04・F10 の 10）：「コードをコピー」は、C++ の main.cpp なら展開したもの、ほかはファイルのまま
    #[test]
    fn copies_the_expanded_source() {
        let place = CppPlace::new("copy");
        std::fs::write(place.lib.join("seg.hpp"), "int seg();\n").unwrap();
        std::fs::write(
            place.dir.join("main.cpp"),
            "#include \"seg.hpp\"\nint main() { return 0; }\n",
        )
        .unwrap();
        let copy = |file: &str| {
            let python = PythonSettings::default();
            copy_source(&place.root, file, &place.settings(), None, &python)
        };
        let copied = copy("abc480/abc480_a/main.cpp").unwrap();
        assert_eq!(copied.note, None);
        assert_eq!(
            copied.source,
            "// ---- 展開：seg.hpp ----\nint seg();\n// ---- ここまで：seg.hpp ----\nint main() { return 0; }\n"
        );
        // C++ のパッケージの main.cpp でないもの（ヘッダーなど）は、そのまま
        std::fs::write(place.dir.join("note.hpp"), "#include \"seg.hpp\"\n").unwrap();
        assert_eq!(
            copy("abc480/abc480_a/note.hpp").unwrap().source,
            "#include \"seg.hpp\"\n"
        );
        // ないファイル・作業領域の外
        assert!(copy("abc480/none.cpp").is_err());
        std::fs::write(place.base.join("outside.cpp"), "int x;\n").unwrap();
        assert!(copy("../outside.cpp").is_err());
    }

    // Phase 28：Rust のパッケージ（作業領域の abc480/abc480_a。src/main.rs の bin が 1 つ）。値は偽のもの、中身は std だけの小さなもの
    struct RustPlace {
        base: PathBuf,
        root: PathBuf,
        dir: PathBuf,
        libraries: PathBuf,
    }

    impl RustPlace {
        fn new(name: &str) -> RustPlace {
            let base = std::env::temp_dir().join(format!(
                "atcoder-studio-submit-rust-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join("ws/abc480/abc480_a/src")).unwrap();
            let root = base.join("ws").canonicalize().unwrap();
            let dir = root.join("abc480/abc480_a");
            std::fs::write(
                dir.join("Cargo.toml"),
                "[package]\nname = \"abc480_a\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n",
            )
            .unwrap();
            // Phase 29：アプリのフォルダの libraries/rust の代わり（作業領域の外）
            let libraries = base.join("app/libraries/rust");
            std::fs::create_dir_all(&libraries).unwrap();
            let libraries = libraries.canonicalize().unwrap();
            RustPlace {
                base,
                root,
                dir,
                libraries,
            }
        }

        fn write(&self, relative: &str, text: &str) {
            let path = self.dir.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        // Phase 29：place の下（libraries/rust か、base からの相対の場所）に偽のクレートを作る（std だけ）。files は（相対の名前、中身）
        fn crate_at(&self, place: &Path, name: &str, extra: &str, files: &[(&str, &str)]) {
            std::fs::create_dir_all(place.join("src")).unwrap();
            std::fs::write(
                place.join("Cargo.toml"),
                format!(
                    "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{extra}"
                ),
            )
            .unwrap();
            for (relative, text) in files {
                let path = place.join(relative);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
        }

        // 問題の Cargo.toml の [dependencies] に、パスの依存を足す（`/` 区切りの絶対パス）
        fn depend_on(&self, key: &str, place: &Path) {
            let manifest = self.dir.join("Cargo.toml");
            let mut text = std::fs::read_to_string(&manifest).unwrap();
            text.push_str(&format!(
                "{key} = {{ path = \"{}\" }}\n",
                crate::rust_check::plain_path(place)
            ));
            std::fs::write(manifest, text).unwrap();
        }

        fn prepare(&self) -> Result<Prepared, String> {
            let cargo = crate::toolchain::find_cargo().unwrap();
            let metadata = crate::toolchain::metadata_json(&cargo, &self.dir).unwrap();
            prepare(
                &self.root,
                &self.dir,
                &metadata,
                "abc480_a",
                "abc480_a",
                Some(&self.libraries),
            )
        }

        fn copy(&self, relative: &str) -> Result<String, String> {
            copy_source(
                &self.root,
                &format!("abc480/abc480_a/{relative}"),
                &cpp::CppSettings::default(),
                Some(&self.libraries),
                &PythonSettings::default(),
            )
            .map(|copied| copied.source)
        }

        fn confirmation(&self, prepared: &Prepared) -> Confirmation {
            Confirmation {
                contest: "abc480".into(),
                task: "abc480_a".into(),
                task_title: "A - 例".into(),
                end_text: "2026-10-26 21:00:00+09:00".into(),
                file: prepared.file.clone(),
                size: prepared.source.len(),
                language: "Rust (rustc 1.89.0)".into(),
                user: None,
                last_test: "なし".into(),
                warnings: prepared.warnings.clone(),
                judge_note: JUDGE_CRATES_NOTE,
                expanded: prepared.expanded_labels(),
                expanded_title: expanded_title(prepared.language),
                libraries: prepared.library_labels(),
            }
        }

        // 足す条件 d：絶対パス（一時フォルダ・ドライブ文字・`\\?\`・/Users/）が入らない
        fn assert_no_absolute_path(&self, text: &str) {
            let base = self.base.to_string_lossy().into_owned();
            let root = self.root.to_string_lossy().into_owned();
            for bad in [
                base.as_str(),
                root.as_str(),
                ":\\",
                ":/",
                "/Users/",
                "\\\\?\\",
            ] {
                assert!(!text.contains(bad), "{bad:?}：{text}");
            }
        }
    }

    impl Drop for RustPlace {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    fn set_modified_secs(path: &Path, secs: u64) {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(secs))
            .unwrap();
    }

    // Phase 29（AC29-03〜06・09）：libraries/rust の中の、main から使っているライブラリ（ライブラリ同士も）を入れる。
    // パスの依存の注意は出ず、確認のダイアログを省ける。ダイアログには「展開したライブラリ」。絶対パスは入らない。
    // 送る前のビルドの確かめが通る（入れたライブラリは作業用のパッケージの依存から除く）。「コードをコピー」も同じもの。
    // ライブラリのファイルの更新時刻も、サンプルテストのあとに変わったかに使う
    #[test]
    fn prepares_a_submission_with_rust_libraries() {
        let place = RustPlace::new("libraries");
        let geo = place.libraries.join("acd_fake_geo");
        let base = place.libraries.join("acd_fake_base");
        let unused = place.libraries.join("acd_fake_unused");
        place.crate_at(
            &geo,
            "acd_fake_geo",
            "\n[dependencies]\nacd_fake_base = { path = \"../acd_fake_base\" }\n",
            &[
                (
                    "src/lib.rs",
                    "pub mod seg;\n#[macro_export]\nmacro_rules! acd_twice {\n    ($x:expr) => {\n        $crate::seg::double($x)\n    };\n}\npub fn three() -> i64 {\n    acd_fake_base::one() + crate::seg::double(1)\n}\n",
                ),
                ("src/seg.rs", "pub fn double(x: i64) -> i64 {\n    x * 2\n}\n"),
            ],
        );
        place.crate_at(
            &base,
            "acd_fake_base",
            "",
            &[("src/lib.rs", "pub fn one() -> i64 {\n    1\n}\n")],
        );
        place.crate_at(
            &unused,
            "acd_fake_unused",
            "",
            &[("src/lib.rs", "pub fn four() -> i64 {\n    4\n}\n")],
        );
        place.depend_on("acd_fake_geo", &geo);
        place.depend_on("acd_fake_unused", &unused);
        place.write("src/geo.rs", "pub fn one() -> i64 {\n    1\n}\n");
        place.write(
            "src/main.rs",
            "mod geo;\nuse acd_fake_geo::three;\nfn main() {\n    println!(\"{} {}\", three() + geo::one(), acd_fake_geo::acd_twice!(5));\n}\n",
        );
        let prepared = place.prepare().unwrap();
        assert!(prepared.warnings.is_empty(), "{:?}", prepared.warnings);
        assert_eq!(prepared.expanded_labels(), ["src/geo.rs"]);
        assert_eq!(
            prepared.library_labels(),
            [
                "acd_fake_geo（src/lib.rs・src/seg.rs）",
                "acd_fake_base（src/lib.rs）"
            ]
        );
        let source = &prepared.source;
        assert!(
            source.contains("use crate::acd_fake_geo::three;"),
            "{source}"
        );
        assert!(
            source.contains(
                "// ---- 展開：ライブラリ acd_fake_geo（libraries/rust/acd_fake_geo/src/lib.rs）----\nmod acd_fake_geo {\n"
            ),
            "{source}"
        );
        assert!(source.contains("\nmod acd_fake_base {\n"), "{source}");
        assert!(!source.contains("acd_fake_unused"), "{source}");
        let skip = SubmitSettings {
            test_before_submit: true,
            confirm_dialog: false,
        };
        assert_eq!(
            dialog_skip(&SampleGate::Passed { total: 1 }, &skip, &prepared.warnings),
            Some(1)
        );
        let message = place.confirmation(&prepared).message();
        assert!(
            message.contains(
                "\n展開したモジュール：src/geo.rs\n展開したライブラリ：acd_fake_geo（src/lib.rs・src/seg.rs）、acd_fake_base（src/lib.rs）\n"
            ),
            "{message}"
        );
        assert!(message.contains("main.rs（展開したあと "), "{message}");
        place.assert_no_absolute_path(&message);
        place.assert_no_absolute_path(source);
        // 送る前のビルドの確かめ：入れたライブラリは依存から除く（入れなかった acd_fake_unused は残す）
        let plan = prepared.rust_check.clone().unwrap();
        let names: Vec<&str> = plan.dependencies.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["acd_fake_unused"]);
        assert_eq!(plan.libraries.as_deref(), Some(place.libraries.as_path()));
        let cargo = crate::toolchain::find_cargo().unwrap();
        crate::rust_check::check_build(&cargo, &plan, source).unwrap();
        // 「コードをコピー」は、提出と同じもの（AC29-04）
        assert_eq!(&place.copy("src/main.rs").unwrap(), source);
        // ライブラリのファイルが新しければ、その更新時刻（C-10。AC29-09）
        set_modified_secs(&geo.join("src/seg.rs"), 4_000_000_000);
        let prepared = place.prepare().unwrap();
        assert_eq!(
            prepared.newest_modified_ms(Some(1_000_000_000)),
            Some(4_000_000_000_000)
        );
        // ライブラリだけを展開したときも「展開したあと」と、ライブラリの行だけ
        let only = Confirmation {
            expanded: Vec::new(),
            libraries: vec!["acd_fake_base（src/lib.rs）".into()],
            ..place.confirmation(&prepared)
        };
        let message = only.message();
        assert!(
            message.contains("（展開したあと ")
                && message.contains("\n展開したライブラリ：acd_fake_base（src/lib.rs）\n")
                && !message.contains("展開したモジュール"),
            "{message}"
        );
    }

    // Phase 29（AC29-07・11）：入れられないライブラリ（build.rs のあるもの）は入れずに注意。入れたライブラリが使う、
    // ジャッジにないクレートにも注意（ダイアログは省かない）。libraries/rust の外のパスの依存は今までどおり注意。
    // libraries/rust の中のものは、使っていなくても「ジャッジでは使えません」を出さない
    #[test]
    fn warns_about_rust_libraries_that_cannot_be_attached() {
        let place = RustPlace::new("library-warnings");
        let build = place.libraries.join("acd_fake_build");
        let crates = place.libraries.join("acd_fake_crates");
        let quiet = place.libraries.join("acd_fake_quiet");
        let outside = place.base.join("outside/acd_fake_outside");
        place.crate_at(
            &build,
            "acd_fake_build",
            "",
            &[
                ("src/lib.rs", "pub fn f() {}\n"),
                ("build.rs", "fn main() {}\n"),
            ],
        );
        place.crate_at(
            &crates,
            "acd_fake_crates",
            "\n[dependencies]\nacd_fake_missing = \"1\"\n",
            &[("src/lib.rs", "pub fn g() {}\n")],
        );
        place.crate_at(&quiet, "acd_fake_quiet", "", &[("src/lib.rs", "")]);
        place.crate_at(
            &outside,
            "acd_fake_outside",
            "",
            &[("src/lib.rs", "pub fn h() {}\n")],
        );
        for (key, dir) in [
            ("acd_fake_build", &build),
            ("acd_fake_crates", &crates),
            ("acd_fake_quiet", &quiet),
            ("acd_fake_outside", &outside),
        ] {
            place.depend_on(key, dir);
        }
        place.write(
            "src/main.rs",
            "fn main() {\n    acd_fake_build::f();\n    acd_fake_crates::g();\n    acd_fake_outside::h();\n}\n",
        );
        let prepared = place.prepare().unwrap();
        let warnings = prepared.warnings.join("\n");
        assert!(
            warnings.contains(
                "ライブラリ「acd_fake_build」（libraries/rust/acd_fake_build）は、build.rs があるので展開しませんでした。ジャッジでは使えません"
            ),
            "{warnings}"
        );
        assert!(
            warnings.contains(
                "クレート「acd_fake_missing」（ライブラリ acd_fake_crates の依存）は、ジャッジにありません"
            ),
            "{warnings}"
        );
        assert!(
            warnings.contains("クレート「acd_fake_outside」は crates.io ではなく"),
            "{warnings}"
        );
        for name in ["acd_fake_build", "acd_fake_crates", "acd_fake_quiet"] {
            assert!(
                !warnings.contains(&format!("クレート「{name}」は crates.io ではなく")),
                "{warnings}"
            );
        }
        assert!(!warnings.contains("acd_fake_quiet"), "{warnings}");
        assert_eq!(prepared.warnings.len(), 3, "{warnings}");
        let skip = SubmitSettings {
            test_before_submit: true,
            confirm_dialog: false,
        };
        assert_eq!(
            dialog_skip(&SampleGate::Passed { total: 1 }, &skip, &prepared.warnings),
            None
        );
        assert_eq!(prepared.library_labels(), ["acd_fake_crates（src/lib.rs）"]);
        assert!(prepared.source.contains("    acd_fake_build::f();\n"));
        assert!(
            prepared
                .source
                .contains("    crate::acd_fake_crates::g();\n")
        );
        let plan = prepared.rust_check.clone().unwrap();
        let mut names: Vec<&str> = plan.dependencies.iter().map(|d| d.name.as_str()).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "acd_fake_build",
                "acd_fake_missing",
                "acd_fake_outside",
                "acd_fake_quiet"
            ]
        );
        place.assert_no_absolute_path(&warnings);
        place.assert_no_absolute_path(&place.confirmation(&prepared).message());
    }

    // Phase 31 の決めたこと 9：アプリのフォルダに libraries/rust がない（作っていない・消した）ときも、
    // パスの依存には今までどおり「ジャッジでは使えません」を出す（元の版の Phase 29 で見つかった不具合が、こちらにないことの見張り）
    #[test]
    fn warns_about_path_dependencies_without_the_library_folder() {
        let place = RustPlace::new("no-library-folder");
        let outside = place.base.join("outside/acd_fake_outside");
        place.crate_at(
            &outside,
            "acd_fake_outside",
            "",
            &[("src/lib.rs", "pub fn h() {}\n")],
        );
        place.depend_on("acd_fake_outside", &outside);
        place.write(
            "src/main.rs",
            "fn main() {\n    acd_fake_outside::h();\n}\n",
        );
        let cargo = crate::toolchain::find_cargo().unwrap();
        let metadata = crate::toolchain::metadata_json(&cargo, &place.dir).unwrap();
        let missing = place.base.join("app/libraries/not_made");
        for (label, libraries) in [("なし", None), ("ないフォルダ", Some(missing.as_path()))]
        {
            let prepared = prepare(
                &place.root,
                &place.dir,
                &metadata,
                "abc480_a",
                "abc480_a",
                libraries,
            )
            .unwrap();
            let warnings = prepared.warnings.join("\n");
            assert!(
                warnings.contains(
                    "クレート「acd_fake_outside」は crates.io ではなく、パスか git から読んでいます。ジャッジでは使えません"
                ),
                "{label} {warnings}"
            );
            assert!(prepared.library_labels().is_empty(), "{label}");
            place.assert_no_absolute_path(&warnings);
        }
    }

    // Phase 29（AC29-10）：Rust の提出には、送る前のビルドの確かめに使うもの（パッケージのフォルダ・edition・依存・Cargo.lock）が付く。
    // mod だけを展開したものが、作業用のパッケージでビルドでき、問題のパッケージのファイルは変わらない（足す条件 a）
    #[test]
    fn prepares_the_rust_check_plan() {
        let place = RustPlace::new("plan");
        place.write("src/geo.rs", "pub fn one() -> i32 {\n    1\n}\n");
        place.write(
            "src/main.rs",
            "mod geo;\nfn main() {\n    println!(\"{}\", geo::one());\n}\n",
        );
        let plan = place.prepare().unwrap().rust_check.unwrap();
        assert_eq!(plan.package_dir, place.dir);
        assert_eq!(plan.edition, "2024");
        assert!(plan.dependencies.is_empty() && plan.lock.is_none());
        place.write("Cargo.lock", "version = 4\n");
        let prepared = place.prepare().unwrap();
        let plan = prepared.rust_check.clone().unwrap();
        assert_eq!(
            plan.lock
                .as_deref()
                .and_then(|lock| lock.canonicalize().ok()),
            place.dir.join("Cargo.lock").canonicalize().ok()
        );
        let files = ["Cargo.toml", "Cargo.lock", "src/main.rs", "src/geo.rs"];
        let before: Vec<Vec<u8>> = files
            .iter()
            .map(|f| std::fs::read(place.dir.join(f)).unwrap())
            .collect();
        let cargo = crate::toolchain::find_cargo().unwrap();
        crate::rust_check::check_build(&cargo, &plan, &prepared.source).unwrap();
        let after: Vec<Vec<u8>> = files
            .iter()
            .map(|f| std::fs::read(place.dir.join(f)).unwrap())
            .collect();
        assert_eq!(before, after);
    }

    // Phase 28（AC28-01・02・08）：提出するのは展開したもの。展開できるものだけなら注意は出ず、確認のダイアログを省ける。
    // ダイアログには「展開したモジュール」と展開したあとの大きさ。mod のないものは今までどおり
    #[test]
    fn prepares_an_expanded_rust_submission() {
        let place = RustPlace::new("expanded");
        place.write("src/geo.rs", "pub fn one() -> i32 {\n    1\n}\n");
        place.write(
            "src/main.rs",
            "mod geo;\nfn main() {\n    println!(\"{}\", geo::one());\n}\n",
        );
        let prepared = place.prepare().unwrap();
        assert_eq!(prepared.file, "abc480/abc480_a/src/main.rs");
        assert_eq!(
            prepared.source,
            "mod geo {\n// ---- 展開：src/geo.rs ----\npub fn one() -> i32 {\n    1\n}\n// ---- ここまで：src/geo.rs ----\n}\nfn main() {\n    println!(\"{}\", geo::one());\n}\n"
        );
        assert!(prepared.warnings.is_empty(), "{:?}", prepared.warnings);
        assert_eq!(prepared.expanded_labels(), ["src/geo.rs"]);
        assert!(prepared.expanded[0].modified_ms.is_some());
        let skip = SubmitSettings {
            test_before_submit: true,
            confirm_dialog: false,
        };
        assert_eq!(
            dialog_skip(&SampleGate::Passed { total: 1 }, &skip, &prepared.warnings),
            Some(1)
        );
        let message = place.confirmation(&prepared).message();
        assert!(
            message.contains("\n展開したモジュール：src/geo.rs\n"),
            "{message}"
        );
        assert!(message.contains("main.rs（展開したあと "), "{message}");
        place.assert_no_absolute_path(&message);
        place.assert_no_absolute_path(&prepared.source);
        // mod のない main.rs は今までどおり（AC28-08）
        place.write("src/main.rs", "fn main() {}\n");
        let prepared = place.prepare().unwrap();
        assert_eq!(prepared.source, "fn main() {}\n");
        assert!(prepared.expanded.is_empty() && prepared.warnings.is_empty());
        let message = place.confirmation(&prepared).message();
        assert!(!message.contains("展開"), "{message}");
    }

    // Phase 28（AC28-05・F12 の 4）：展開できない mod と、展開したファイルの中の include! などは注意を出す（確認のダイアログを省かない）
    #[test]
    fn warns_about_unexpandable_rust_modules() {
        let place = RustPlace::new("unexpandable");
        place.write("src/x.rs", "pub fn x() {}\n");
        place.write(
            "src/geo.rs",
            "pub const T: &str = include_str!(\"t.txt\");\n",
        );
        place.write(
            "src/main.rs",
            "mod nothing;\n#[path = \"x.rs\"]\nmod x;\nmod geo;\nfn main() {}\n",
        );
        let prepared = place.prepare().unwrap();
        assert_eq!(
            prepared.warnings,
            [
                "展開できないモジュール（mod nothing;（src/main.rs の中・見つからない）、mod x;（src/main.rs の中・#[path] 付き））があります。ジャッジには、このファイルだけが置かれます",
                "展開したモジュール（src/geo.rs）の中に include! などがあります。読むファイルの場所がずれるうえ、ジャッジにはそのファイルがありません",
            ]
        );
        assert!(
            prepared
                .source
                .contains("mod nothing;\n#[path = \"x.rs\"]\nmod x;\nmod geo {\n")
        );
        let skip = SubmitSettings {
            test_before_submit: true,
            confirm_dialog: false,
        };
        assert_eq!(
            dialog_skip(&SampleGate::Passed { total: 1 }, &skip, &prepared.warnings),
            None
        );
        for warning in &prepared.warnings {
            place.assert_no_absolute_path(warning);
        }
    }

    // Phase 28（AC28-04・足す条件 b）：geo.rs と geo/mod.rs の両方があれば、提出もコピーもネットワークの前に止まる
    #[test]
    fn refuses_both_rust_module_forms_before_the_network() {
        let place = RustPlace::new("both");
        place.write("src/geo.rs", "pub fn a() {}\n");
        place.write("src/geo/mod.rs", "pub fn b() {}\n");
        place.write("src/main.rs", "mod geo;\nfn main() {}\n");
        for error in [
            place.prepare().unwrap_err(),
            place.copy("src/main.rs").unwrap_err(),
        ] {
            assert!(
                error.contains("src/geo.rs") && error.contains("src/geo/mod.rs"),
                "{error}"
            );
            place.assert_no_absolute_path(&error);
        }
    }

    // Phase 28：展開したあとが 512 KiB を超えるなら送らない（D-250）
    #[test]
    fn refuses_an_expanded_rust_source_over_the_limit() {
        let place = RustPlace::new("limit");
        let half = format!("// {}\n", "a".repeat(300 * 1024));
        place.write("src/a.rs", &half);
        place.write("src/b.rs", &half);
        place.write("src/main.rs", "mod a;\nmod b;\nfn main() {}\n");
        let error = place.prepare().unwrap_err();
        assert!(error.contains("展開したあと"), "{error}");
        assert!(error.contains("512 KiB"), "{error}");
    }

    // Phase 28（AC28-07）：サンプルテストのあとに変わったかは、展開したモジュール（入れ子も）の更新時刻も見る
    #[test]
    fn checks_the_module_times_after_the_sample_test() {
        let place = RustPlace::new("times");
        place.write("src/geo.rs", "pub mod point;\n");
        place.write("src/geo/point.rs", "pub struct P;\n");
        place.write("src/main.rs", "mod geo;\nfn main() {}\n");
        let main = place.dir.join("src/main.rs");
        set_modified_secs(&main, 1_000_000);
        set_modified_secs(&place.dir.join("src/geo.rs"), 1_100_000);
        set_modified_secs(&place.dir.join("src/geo/point.rs"), 1_100_000);
        let target = Target {
            package: "abc480_a".to_string(),
            bin: "abc480_a".to_string(),
            language: Language::Rust,
        };
        let entry = history::EntryView {
            time_ms: 1_500_000_000,
            package: "abc480_a".to_string(),
            bin: "abc480_a".to_string(),
            kind: history::Kind::Test,
            finish: Finish::Tested {
                total: 2,
                accepted: 2,
                failed: 0,
                unjudged: 0,
                interrupted: false,
                max_elapsed_ms: None,
            },
        };
        let gate = || {
            let prepared = place.prepare().unwrap();
            sample_gate(
                std::slice::from_ref(&entry),
                &target,
                prepared.newest_modified_ms(Some(1_000_000_000)),
                true,
            )
        };
        assert_eq!(gate(), SampleGate::Passed { total: 2 });
        // 入れ子のモジュールを、サンプルテストのあとに変えた
        set_modified_secs(&place.dir.join("src/geo/point.rs"), 2_000_000);
        assert_eq!(
            gate(),
            SampleGate::Failed {
                reason: "サンプルテストのあとで、ファイルが変わっています".to_string()
            }
        );
    }

    // Phase 29（AC29-08・10。F12 の 1 を変える）：展開したものの確かめを求めるのは、C++ と Rust で展開したとき。
    // サンプルテストで止めるのは、言語に依らず今までどおり（Phase 28 の足す条件 a の (2)・(3)）
    #[test]
    fn requires_the_check_for_expanded_cpp_and_rust() {
        let rust = Prepared {
            language: Language::Rust,
            expanded: vec![Expanded {
                label: "src/geo.rs".into(),
                modified_ms: None,
                library: None,
            }],
            ..prepared()
        };
        let cpp = Prepared {
            language: Language::Cpp,
            expanded: vec![Expanded {
                label: "seg.hpp（libraries/cpp）".into(),
                modified_ms: None,
                library: None,
            }],
            ..prepared()
        };
        let on = SubmitSettings {
            test_before_submit: true,
            confirm_dialog: true,
        };
        let passed = SampleGate::Passed { total: 2 };
        let failed = SampleGate::Failed {
            reason: "全 2 件中 AC 1 件".into(),
        };
        // (1) Rust で展開したものは、ビルドの確かめがなければ止める（Phase 28 では止めなかった）
        assert_eq!(
            refusal_before_network(&passed, &on, &rust, None),
            Some(
                "モジュール・ライブラリを展開したもののビルドを確かめられないので、提出しません"
                    .into()
            )
        );
        // ビルドの確かめが通れば送る（AC29-10）。通らなければ、その理由で止める（AC29-08）
        let built = |result: Result<(), String>| -> Option<ExpandedCheck> {
            Some(Box::new(move |source: &str| {
                assert_eq!(source, prepared().source);
                result
            }))
        };
        assert_eq!(
            refusal_before_network(&passed, &on, &rust, built(Ok(()))),
            None
        );
        assert_eq!(
            refusal_before_network(&passed, &on, &rust, built(Err("ビルドのエラー".into()))),
            Some("ビルドのエラー".into())
        );
        // 展開していない Rust は確かめない（今までどおり）
        assert_eq!(
            refusal_before_network(&passed, &on, &prepared(), built(Err("x".into()))),
            None
        );
        // (2) C++ で展開したものは、今までどおり止める
        assert!(
            refusal_before_network(&passed, &on, &cpp, None)
                .is_some_and(|reason| reason.contains("文法"))
        );
        // (3) サンプルテストが通っていなければ、言語に依らず止める
        for prepared in [&rust, &cpp, &prepared()] {
            assert_eq!(
                refusal_before_network(&failed, &on, prepared, None),
                Some("サンプルテストが通っていないので、提出しません（全 2 件中 AC 1 件）".into())
            );
        }
    }

    // Phase 28（AC28-02）：「コードをコピー」は、Rust の bin のソースなら展開したもの。モジュールのファイルなどはそのまま
    #[test]
    fn copies_the_expanded_rust_source() {
        let place = RustPlace::new("copy");
        place.write("src/geo.rs", "pub fn one() -> i32 {\n    1\n}\n");
        place.write("src/main.rs", "mod geo;\nfn main() {}\n");
        let copied = place.copy("src/main.rs").unwrap();
        assert_eq!(
            copied,
            "mod geo {\n// ---- 展開：src/geo.rs ----\npub fn one() -> i32 {\n    1\n}\n// ---- ここまで：src/geo.rs ----\n}\nfn main() {}\n"
        );
        place.assert_no_absolute_path(&copied);
        assert_eq!(
            place.copy("src/geo.rs").unwrap(),
            "pub fn one() -> i32 {\n    1\n}\n"
        );
        // mod のないものはそのまま
        place.write("src/main.rs", "fn main() {}\n");
        assert_eq!(place.copy("src/main.rs").unwrap(), "fn main() {}\n");
    }

    #[test]
    fn chooses_the_cpp_option_and_note() {
        // 言語の選択肢に C++ を足したフォーム。C++ は C++23 (GCC 15.2.0) だけを選ぶ
        let page = open_form("abc480").replace(
            "<option value=\"6088\" data-ace-mode=\"rust\">Rust (rustc 1.89.0)",
            "<option value=\"6017\" data-ace-mode=\"c_cpp\">C++23 (Clang 21.1.0)</option><option value=\"6018\" data-ace-mode=\"c_cpp\">C++23 (GCC 15.2.0)</option><option value=\"6088\" data-ace-mode=\"rust\">Rust (rustc 1.89.0)",
        );
        let form = parse_form(&page, "abc480", "abc480_a").unwrap();
        let ready = check_form(Some(&form), "abc480_a", Language::Cpp, None).unwrap();
        assert_eq!(
            (ready.language_id.as_str(), ready.language.as_str()),
            ("6018", "C++23 (GCC 15.2.0)")
        );
        assert_eq!(
            check_form(Some(&form), "abc480_a", Language::Rust, None)
                .unwrap()
                .language_id,
            "6088"
        );
        // C++ の選択肢がなければ送らない
        let open = parse_form(&open_form("abc480"), "abc480", "abc480_a").unwrap();
        assert_eq!(
            check_form(Some(&open), "abc480_a", Language::Cpp, None).unwrap_err(),
            "提出のフォームの言語の選択肢に C++ がありません"
        );
        // 確認のダイアログの注意には、C++ のジャッジの出どころを添える
        let confirmation = Confirmation {
            contest: "abc480".into(),
            task: "abc480_a".into(),
            task_title: "A - 例".into(),
            end_text: "2026-10-26 21:00:00+09:00".into(),
            file: "abc480/abc480_a/main.cpp".into(),
            size: 10,
            language: "C++23 (GCC 15.2.0)".into(),
            user: None,
            last_test: "なし".into(),
            warnings: vec!["注意".into()],
            judge_note: cpp::JUDGE_SUBMIT_NOTE,
            expanded: Vec::new(),
            expanded_title: expanded_title(Language::Cpp),
            libraries: Vec::new(),
        };
        let message = confirmation.message();
        assert!(message.contains("言語：C++23 (GCC 15.2.0)"));
        assert!(message.contains(cpp::JUDGE_SUBMIT_NOTE));
        assert!(!message.contains(JUDGE_CRATES_NOTE));
    }

    // Python は設定の処理系の選択肢を選ぶ（Phase 19 作業 4。D-224）。選択肢の値は見本のもので、本物のページの値ではない
    #[test]
    fn chooses_the_python_option() {
        let page = open_form("abc480").replace(
            "<option value=\"6088\" data-ace-mode=\"rust\">Rust (rustc 1.89.0)",
            "<option value=\"9001\" data-ace-mode=\"python\">Python (CPython 3.13.7)</option><option value=\"9002\" data-ace-mode=\"python\">Python (PyPy 3.11-v7.3.20)</option><option value=\"9003\" data-ace-mode=\"python\">Python (Codon 0.19.3)</option><option value=\"6088\" data-ace-mode=\"rust\">Rust (rustc 1.89.0)",
        );
        let form = parse_form(&page, "abc480", "abc480_a").unwrap();
        let choose = |python| {
            let ready = check_form(Some(&form), "abc480_a", Language::Python, python).unwrap();
            (ready.language_id, ready.language)
        };
        assert_eq!(
            choose(Some(Interpreter::Cpython)),
            ("9001".to_string(), "Python (CPython 3.13.7)".to_string())
        );
        assert_eq!(
            choose(Some(Interpreter::Pypy)),
            ("9002".to_string(), "Python (PyPy 3.11-v7.3.20)".to_string())
        );
        // 処理系が分からない・選択肢がなければ送らない
        assert!(check_form(Some(&form), "abc480_a", Language::Python, None).is_err());
        let open = parse_form(&open_form("abc480"), "abc480", "abc480_a").unwrap();
        assert_eq!(
            check_form(
                Some(&open),
                "abc480_a",
                Language::Python,
                Some(Interpreter::Pypy)
            )
            .unwrap_err(),
            "提出のフォームの言語の選択肢に Python (PyPy 3.11-v7.3.20) がありません"
        );
    }

    #[test]
    fn prepares_a_python_submission() {
        let base = std::env::temp_dir().join(format!(
            "atcoder-studio-submit-python-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("abc480/abc480_a")).unwrap();
        let root = base.canonicalize().unwrap();
        let dir = root.join("abc480/abc480_a");
        let source = "import sys\nimport lib\nimport requests\nprint(1)\n";
        std::fs::write(dir.join("main.py"), source).unwrap();
        std::fs::write(dir.join("lib.py"), "").unwrap();
        // 見つからない処理系：送れるが、確かめていないことを注意に出す
        let missing = PythonSettings {
            interpreter: Interpreter::Pypy,
            pypy: root.join("no-pypy").display().to_string(),
            ..PythonSettings::default()
        };
        let prepared = prepare_python(&root, &dir, &missing).unwrap();
        assert_eq!(prepared.language, Language::Python);
        assert_eq!(prepared.python, Some(Interpreter::Pypy));
        assert_eq!(prepared.file, "abc480/abc480_a/main.py");
        assert_eq!(prepared.source, source);
        assert_eq!(
            prepared.warnings,
            [
                "手元に PyPy が見つからないので、import と版を確かめていません。自作のモジュールも展開していません"
            ]
        );
        assert!(prepared.expanded.is_empty());
        // コピーもファイルのまま。展開していないことを知らせる（Phase 30 の F15 の 9・足す条件 f）
        let copied = copy_source(
            &root,
            "abc480/abc480_a/main.py",
            &cpp::CppSettings::default(),
            None,
            &missing,
        )
        .unwrap();
        assert_eq!(copied.source, source);
        assert_eq!(
            copied.note.as_deref(),
            Some("手元に PyPy が見つからないので、自作のモジュールを展開していません")
        );
        // 手元の CPython 3.13 があれば、隣のモジュールを展開し（Phase 30。注意は出ない）、import の注意が出る
        if python::find_interpreter(&PythonSettings::default()).is_ok() {
            let prepared = prepare_python(&root, &dir, &PythonSettings::default()).unwrap();
            assert_eq!(prepared.python, Some(Interpreter::Cpython));
            assert_eq!(prepared.expanded_labels(), ["lib（lib.py）"]);
            assert_eq!(
                prepared.warnings[0],
                "ジャッジの CPython の言語の一覧にないパッケージ（requests）を import しています"
            );
        } else {
            eprintln!("python3.13 がないので、import の検査は飛ばします");
        }
        std::fs::remove_file(dir.join("main.py")).unwrap();
        assert!(
            prepare_python(&root, &dir, &PythonSettings::default())
                .unwrap_err()
                .contains("main.py が見つかりません")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    // Phase 30：Python のパッケージ（作業領域の abc480/abc480_a）と、アプリのフォルダの libraries/python の代わり。値と中身は偽のもの
    struct PythonPlace {
        base: PathBuf,
        root: PathBuf,
        dir: PathBuf,
        library: PathBuf,
    }

    impl PythonPlace {
        fn new(name: &str) -> PythonPlace {
            let base = std::env::temp_dir().join(format!(
                "atcoder-studio-submit-pylib-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&base);
            let library = base.join("app").join(python_bundle::LIBRARY_DIR);
            std::fs::create_dir_all(base.join("ws/abc480/abc480_a")).unwrap();
            std::fs::create_dir_all(&library).unwrap();
            let root = base.join("ws").canonicalize().unwrap();
            PythonPlace {
                dir: root.join("abc480/abc480_a"),
                base,
                root,
                library,
            }
        }

        fn settings(&self, kind: Interpreter, interpreter: &Path) -> PythonSettings {
            let path = interpreter.to_string_lossy().into_owned();
            PythonSettings {
                interpreter: kind,
                cpython: path.clone(),
                pypy: path,
                library: Some(self.library.clone()),
            }
        }

        fn main(&self, text: &str) {
            std::fs::write(self.dir.join("main.py"), text).unwrap();
        }

        fn prepare(&self, settings: &PythonSettings) -> Result<Prepared, String> {
            prepare_python(&self.root, &self.dir, settings)
        }

        fn copy(&self, file: &str, settings: &PythonSettings) -> Result<CopySource, String> {
            copy_source(
                &self.root,
                &format!("abc480/abc480_a/{file}"),
                &cpp::CppSettings::default(),
                None,
                settings,
            )
        }
    }

    impl Drop for PythonPlace {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    // Phase 30（AC30-03〜06・09・12。F15 の 5・8）：提出とコピーで、自作のモジュールを埋め込む。処理系がなければ飛ばす
    #[test]
    fn expands_python_modules() {
        let place = PythonPlace::new("expand");
        std::fs::write(place.dir.join("acd_near.py"), "def one():\n    return 1\n").unwrap();
        let module = place.library.join("acd_far.py");
        for (kind, interpreter) in python::interpreters_for_test() {
            let label = kind.label();
            let settings = place.settings(kind, &interpreter);
            std::fs::write(&module, "import acd_none\nimport json\n").unwrap();
            place.main("import acd_near\nimport acd_far\nprint(acd_near.one())\n");
            let prepared = place.prepare(&settings).unwrap();
            assert_eq!(
                prepared.expanded_labels(),
                [
                    "acd_near（acd_near.py）",
                    "acd_far（libraries/python/acd_far.py）"
                ],
                "{label}"
            );
            assert!(prepared.library_labels().is_empty());
            // 「自分のモジュール」の注意はなく、入れたモジュールの import の注意は出る
            assert_eq!(
                prepared.warnings[0],
                format!(
                    "ジャッジの {label} の言語の一覧にないパッケージ（acd_none（libraries/python/acd_far.py の中））を import しています"
                )
            );
            assert!(prepared.warnings.iter().all(|w| !w.contains("自分の")));
            // 確認のダイアログの行。絶対パスは出さない
            assert_eq!(expanded_title(prepared.language), "展開したモジュール");
            let marker = place.base.file_name().unwrap().to_str().unwrap();
            assert!(!prepared.source.contains(marker), "{label}");
            // C-10：入れたモジュールの更新時刻も見る
            let modified = crate::cpp_bundle::modified_ms(&module).unwrap();
            assert!(prepared.newest_modified_ms(Some(1)).unwrap() >= modified);
            // コピーは、提出と同じもの
            let copied = place.copy("main.py", &settings).unwrap();
            assert_eq!((copied.source, copied.note), (prepared.source, None));
            // main.py でないものは、そのまま
            assert_eq!(
                place.copy("acd_near.py", &settings).unwrap().source,
                "def one():\n    return 1\n"
            );

            // 標準ライブラリ・ジャッジのパッケージと同じ名前のものは、展開せずに注意を出す
            std::fs::write(place.library.join("heapq.py"), "x = 1\n").unwrap();
            std::fs::write(place.library.join("sortedcontainers.py"), "x = 1\n").unwrap();
            let source = "import heapq\nimport sortedcontainers\n";
            place.main(source);
            let prepared = place.prepare(&settings).unwrap();
            assert_eq!(prepared.source, source);
            assert!(prepared.expanded.is_empty());
            assert!(prepared.warnings[0].contains("標準ライブラリのものが使われます"));
            assert!(prepared.warnings[1].contains("ジャッジのものが使われます"));

            // main.py そのものの構文の誤り：今までどおり注意を出し、コピーはファイルのまま（知らせを付ける）
            place.main("import acd_far\nif True\n");
            let prepared = place.prepare(&settings).unwrap();
            assert_eq!(prepared.source, "import acd_far\nif True\n");
            assert_eq!(
                prepared.warnings[0],
                "import を読めません（構文の誤りがあるかもしれません）"
            );
            let copied = place.copy("main.py", &settings).unwrap();
            assert_eq!(copied.source, "import acd_far\nif True\n");
            assert_eq!(
                copied.note.as_deref(),
                Some("main.py に構文の誤りがあるので、自作のモジュールを展開していません")
            );

            // モジュールの構文の誤り：送らない・コピーもしない。場所を出す
            place.main("import acd_far\n");
            std::fs::write(&module, "x = 1\nif True\n").unwrap();
            let refused = place.prepare(&settings).unwrap_err();
            assert!(
                refused.contains("libraries/python/acd_far.py:2"),
                "{refused}"
            );
            assert_eq!(place.copy("main.py", &settings).unwrap_err(), refused);

            // 埋め込んだあとが 512 KiB を超える（それぞれは超えない）：送らない・コピーもしない
            std::fs::write(&module, format!("x = '{}'\n", "a".repeat(300 * 1024))).unwrap();
            place.main(&format!(
                "import acd_far\nx = '{}'\n",
                "b".repeat(300 * 1024)
            ));
            let refused = place.prepare(&settings).unwrap_err();
            assert!(refused.contains("512 KiB"), "{refused}");
            assert_eq!(place.copy("main.py", &settings).unwrap_err(), refused);
        }
    }

    // Phase 30（足す条件 b）：処理系はあるのに道具が動かないときは、main.py の構文の誤りと分けて、提出もコピーもしない。
    // 処理系の代わりに、Python でない実行ファイルを使うので、Python のない機械（CI）でも動く
    #[test]
    fn refuses_when_the_python_tool_fails() {
        let place = PythonPlace::new("tool");
        place.main("print(1)\n");
        #[cfg(windows)]
        let broken = crate::process::test_child_path();
        #[cfg(not(windows))]
        let broken = PathBuf::from("/usr/bin/false");
        let settings = place.settings(Interpreter::Cpython, &broken);
        for refused in [
            place.prepare(&settings).map(|_| ()).unwrap_err(),
            place.copy("main.py", &settings).map(|_| ()).unwrap_err(),
        ] {
            assert!(
                refused.starts_with("自作のモジュールを展開できませんでした："),
                "{refused}"
            );
        }
    }

    // Phase 30（D-252）：展開した Python は、構文の確かめが通らなければ、ネットワークの前に止める。展開していなければ確かめない
    #[test]
    fn checks_expanded_python_before_network() {
        let on = SubmitSettings {
            test_before_submit: true,
            confirm_dialog: true,
        };
        let passed = SampleGate::Passed { total: 2 };
        let plain = Prepared {
            language: Language::Python,
            ..prepared()
        };
        let expanded = Prepared {
            expanded: vec![Expanded {
                label: "util（util.py）".into(),
                modified_ms: None,
                library: None,
            }],
            ..plain.clone()
        };
        let check = |result: Result<(), String>| -> Option<ExpandedCheck> {
            Some(Box::new(move |_: &str| result))
        };
        assert_eq!(
            refusal_before_network(&passed, &on, &expanded, None),
            Some("モジュールを展開したものの構文を確かめられないので、提出しません".into())
        );
        assert_eq!(
            refusal_before_network(&passed, &on, &expanded, check(Err("誤り".into()))),
            Some("誤り".into())
        );
        assert_eq!(
            refusal_before_network(&passed, &on, &expanded, check(Ok(()))),
            None
        );
        assert_eq!(
            refusal_before_network(&passed, &on, &plain, check(Err("誤り".into()))),
            None
        );
    }

    #[test]
    fn reads_the_submit_form() {
        let form = parse_form(SUBMIT_PAGE, "abc480", "abc480_a").unwrap();
        // 入力欄の値の文字参照（&#43;）は戻して読む
        assert_eq!(form.csrf.as_deref(), Some("test+csrf/token="));
        assert_eq!(form.tasks.len(), 7);
        assert_eq!(
            form.tasks[0],
            ("abc480_a".to_string(), "A - ADjacent".to_string())
        );
        assert_eq!(
            form.languages
                .iter()
                .filter(|(_, label)| Language::Rust.is_submit_option(label, None))
                .collect::<Vec<_>>(),
            vec![&("6088".to_string(), "Rust (rustc 1.89.0)".to_string())]
        );
        // 同じ値の選択肢は 1 つだけ（ページには言語の選択肢が 2 か所ある）
        assert_eq!(
            form.languages
                .iter()
                .filter(|(value, _)| value == "6088")
                .count(),
            1
        );
        assert!(form.turnstile);
        assert_eq!(form.user.as_deref(), Some("testuser"));
        // 終わったコンテストのフォームには Turnstile があるので、送らない
        assert!(
            check_form(Some(&form), "abc480_a", Language::Rust, None)
                .unwrap_err()
                .contains("Turnstile")
        );
        // Turnstile がなければ送れる
        let open = parse_form(&open_form("abc480"), "abc480", "abc480_b").unwrap();
        assert!(!open.turnstile);
        assert_eq!(
            check_form(Some(&open), "abc480_b", Language::Rust, None).unwrap(),
            Ready {
                task_title: "B - Invalid Vote".to_string(),
                language_id: "6088".to_string(),
                language: "Rust (rustc 1.89.0)".to_string(),
                csrf: "test+csrf/token=".to_string(),
            }
        );
        // 問題の選択肢にない問題
        assert!(
            check_form(Some(&open), "abc480_z", Language::Rust, None)
                .unwrap_err()
                .contains("abc480_z")
        );
        // Rust の選択肢がない
        let no_rust = parse_form(
            &open_form("abc480").replace("Rust (rustc 1.89.0)", "Rast"),
            "abc480",
            "abc480_a",
        )
        .unwrap();
        assert!(
            check_form(Some(&no_rust), "abc480_a", Language::Rust, None)
                .unwrap_err()
                .contains("Rust")
        );
        // csrf_token がない
        let no_csrf = parse_form(
            &open_form("abc480").replace("name=\"csrf_token\"", "name=\"other\""),
            "abc480",
            "abc480_a",
        )
        .unwrap();
        assert!(
            check_form(Some(&no_csrf), "abc480_a", Language::Rust, None)
                .unwrap_err()
                .contains("csrf_token")
        );
        // フォームがない・ほかのコンテストのフォーム
        assert_eq!(
            parse_form("<html><body>Sign In</body></html>", "abc480", "abc480_a"),
            None
        );
        assert_eq!(parse_form(SUBMIT_PAGE, "abc481", "abc481_a"), None);
        assert!(
            check_form(None, "abc480_a", Language::Rust, None)
                .unwrap_err()
                .contains("フォームが見つかりません")
        );
    }

    #[test]
    fn finds_the_newest_submission_for_the_task() {
        let since = parse_time("2026-10-17 21:00:00+0900").unwrap();
        assert_eq!(
            newest_submission(MINE_PAGE, "abc480", "abc480_d", 0),
            Some(10000003)
        );
        assert_eq!(
            newest_submission(MINE_PAGE, "abc480", "abc480_c", 0),
            Some(10000002)
        );
        assert_eq!(
            newest_submission(MINE_PAGE, "abc480", "abc480_c", since),
            Some(10000002)
        );
        // 送った時刻より前の提出は使わない
        let after = parse_time("2026-10-17 21:00:25+0900").unwrap();
        assert_eq!(
            newest_submission(MINE_PAGE, "abc480", "abc480_c", after),
            None
        );
        assert_eq!(newest_submission(MINE_PAGE, "abc480", "abc480_a", 0), None);
        assert_eq!(newest_submission(MINE_PAGE, "abc481", "abc480_d", 0), None);
    }

    #[test]
    fn reads_the_judge_status() {
        let (judge, interval) = parse_status(STATUS_AC, 10000003).unwrap();
        assert_eq!(
            judge,
            Judge {
                waiting: false,
                label: "AC".to_string(),
                title: Some("Accepted".to_string()),
                score: Some("400".to_string()),
                time_ms: Some(30),
                memory_kib: Some(4000),
            }
        );
        assert_eq!(interval, None);
        let (judge, interval) = parse_status(STATUS_JUDGING, 123).unwrap();
        assert!(judge.waiting);
        assert_eq!(judge.label, "3/20");
        assert_eq!((judge.time_ms, judge.memory_kib), (None, None));
        assert_eq!(interval, Some(5));
        // 形が違えば読めないと返す
        assert!(parse_status(STATUS_AC, 1).is_err());
        assert!(parse_status("<html>Request blocked</html>", 1).is_err());
        assert!(parse_status(r#"{"Result":{"1":{"Html":"","Score":"0"}}}"#, 1).is_err());
        assert!(parse_status(r#"{"Result":{"1":{"Score":"0"}}}"#, 1).is_err());
    }

    #[test]
    fn never_reads_the_status_faster_than_once_a_second() {
        let second = Duration::from_secs(1);
        assert_eq!(next_wait(5, second), second);
        assert_eq!(next_wait(0, second), second);
        assert_eq!(next_wait(2500, second), Duration::from_millis(2500));
        assert_eq!(Remote::app().min_interval, second);
        assert_eq!(Remote::app().first_wait, Duration::from_secs(5));
        assert_eq!(Remote::app().cap, Duration::from_secs(600));
    }

    #[test]
    fn shows_states_from_updates() {
        let mut view = SubmissionView {
            key: 1,
            contest: "x".into(),
            task: "x_a".into(),
            task_title: "A".into(),
            time_ms: 0,
            language: "Rust".into(),
            file: "a.rs".into(),
            submission_id: Some(1),
            state: SubmissionState::Waiting,
            tracking: true,
            judge: None,
            message: None,
            detail_url: None,
            list_url: String::new(),
        };
        let judge = |waiting: bool, label: &str| Judge {
            waiting,
            label: label.to_string(),
            title: None,
            score: None,
            time_ms: None,
            memory_kib: None,
        };
        apply(
            &mut view,
            Update::Judge {
                judge: judge(true, "WJ"),
                tracking: true,
                message: None,
            },
        );
        assert_eq!(view.state, SubmissionState::Waiting);
        apply(
            &mut view,
            Update::Judge {
                judge: judge(true, "3/20 WA"),
                tracking: true,
                message: None,
            },
        );
        assert_eq!(view.state, SubmissionState::Judging);
        apply(&mut view, Update::Unreadable("切れた".into()));
        assert_eq!(view.state, SubmissionState::Unreadable);
        assert!(!view.tracking);
        assert!(
            view.message
                .as_deref()
                .unwrap()
                .contains("取得できませんでした")
        );
        apply(
            &mut view,
            Update::Judge {
                judge: judge(false, "WA"),
                tracking: false,
                message: None,
            },
        );
        assert_eq!(view.state, SubmissionState::Done);
        assert_eq!(view.message, None);
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["state"], "done");
        assert_eq!(json["judge"]["label"], "WA");
        assert_eq!(json["submissionId"], 1);
    }

    #[test]
    fn confirmation_lists_what_will_be_sent() {
        let confirmation = Confirmation {
            contest: "awc0186".into(),
            task: "awc0186_a".into(),
            task_title: "A - 例".into(),
            end_text: "2026-10-26 21:00:00+09:00".into(),
            file: "src/bin/a.rs".into(),
            size: 2048,
            language: "Rust (rustc 1.89.0)".into(),
            user: Some("testuser".into()),
            last_test: "全 3 件中 AC 3 件（10/26 20:10）".into(),
            warnings: vec!["クレート「serde」は、ジャッジにありません".into()],
            judge_note: JUDGE_CRATES_NOTE,
            expanded: Vec::new(),
            expanded_title: expanded_title(Language::Rust),
            libraries: Vec::new(),
        };
        let message = confirmation.message();
        for part in [
            "取り消せません",
            "awc0186_a「A - 例」",
            "終了 2026-10-26 21:00:00+09:00",
            "src/bin/a.rs（2.0 KiB）",
            "Rust (rustc 1.89.0)",
            "testuser",
            "全 3 件中 AC 3 件",
            "・クレート「serde」",
            "2025/10",
        ] {
            assert!(message.contains(part), "{part}\n{message}");
        }
    }

    #[test]
    fn submits_in_the_contest_period_and_tracks_the_judge() {
        let keychain = TestKeychain::new("submit-flow");
        keychain.0.save("old-session").unwrap();
        let (base, seen) = fake(contest_routes(|_| {
            redirect("/contests/x/submissions/me", Some("rotated-session"))
        }));
        let remote = remote(&keychain, &base);
        let mut asked = None;
        let users = Mutex::new(Vec::new());
        let outcome = submit_flow(
            &remote,
            &prepared(),
            "x",
            "x_a",
            7,
            "まだ".to_string(),
            |confirmation| {
                asked = Some(confirmation.clone());
                true
            },
            |user| users.lock().unwrap().push(user),
        );
        let SubmitOutcome::Sent { submission, .. } = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(submission.key, 7);
        assert_eq!(submission.submission_id, Some(123));
        assert_eq!(submission.state, SubmissionState::Waiting);
        assert!(submission.tracking);
        assert_eq!(submission.task_title, "A - ADjacent");
        assert_eq!(
            submission.detail_url.as_deref(),
            Some("https://atcoder.jp/contests/x/submissions/123")
        );
        let asked = asked.unwrap();
        assert_eq!(asked.language, "Rust (rustc 1.89.0)");
        assert_eq!(asked.user.as_deref(), Some("testuser"));
        assert_eq!(asked.size, prepared().source.len());
        assert_eq!(*users.lock().unwrap(), vec![Some("testuser".to_string())]);
        // 送った中身。ソースは、改行・引用符・日本語もそのまま届く
        let requests = seen.lock().unwrap().clone();
        let post = requests.iter().find(|r| r.method == "POST").unwrap();
        assert_eq!(
            form_fields(&post.body),
            vec![
                ("data.TaskScreenName".to_string(), "x_a".to_string()),
                ("data.LanguageId".to_string(), "6088".to_string()),
                ("sourceCode".to_string(), prepared().source),
                ("csrf_token".to_string(), "test+csrf/token=".to_string()),
            ]
        );
        assert!(post.head.contains("Cookie: REVEL_SESSION=old-session"));
        // コンテストのページはログインなしで読む
        assert!(!requests[0].head.to_ascii_lowercase().contains("cookie"));
        assert_eq!(requests[0].target, "/contests/x");
        // サーバーが入れ替えた Cookie に置き換わり、そのあとの要求で使う
        assert_eq!(
            keychain.0.load().unwrap().as_deref(),
            Some("rotated-session")
        );
        let me = requests
            .iter()
            .find(|r| r.target == "/contests/x/submissions/me")
            .unwrap();
        assert!(me.head.contains("Cookie: REVEL_SESSION=rotated-session"));
        // 判定を追う：判定中 → 確定
        let mut updates = Vec::new();
        track(&remote, "x", 123, true, &mut |update| updates.push(update));
        assert_eq!(updates.len(), 2, "{updates:?}");
        let mut view = submission.clone();
        apply(&mut view, updates[0].clone());
        assert_eq!(view.state, SubmissionState::Judging);
        assert!(view.tracking);
        apply(&mut view, updates[1].clone());
        assert_eq!(view.state, SubmissionState::Done);
        assert!(!view.tracking);
        let judge = view.judge.unwrap();
        assert_eq!(
            (judge.label.as_str(), judge.score.as_deref()),
            ("AC", Some("400"))
        );
        assert_eq!((judge.time_ms, judge.memory_kib), (Some(30), Some(4000)));
    }

    #[test]
    fn sends_nothing_when_cancelled_or_out_of_period() {
        let keychain = TestKeychain::new("submit-cancel");
        keychain.0.save("session").unwrap();
        let (base, seen) = fake(contest_routes(|_| {
            redirect("/contests/x/submissions/me", None)
        }));
        let remote = remote(&keychain, &base);
        let outcome = submit_flow(
            &remote,
            &prepared(),
            "x",
            "x_a",
            1,
            String::new(),
            |_| false,
            |_| {},
        );
        assert!(matches!(outcome, SubmitOutcome::Cancelled), "{outcome:?}");
        assert!(seen.lock().unwrap().iter().all(|r| r.method != "POST"));

        // 終わったコンテスト：フォームも読まない
        let (base, seen) = fake(Arc::new(|request: &Request, _| {
            let now = now_secs();
            match request.target.as_str() {
                "/contests/x" => ok(&top_page(now - 7200, now - 3600)),
                _ => not_found(),
            }
        }));
        let remote = Remote { base, ..remote };
        let outcome = submit_flow(
            &remote,
            &prepared(),
            "x",
            "x_a",
            1,
            String::new(),
            |_| true,
            |_| {},
        );
        let SubmitOutcome::OutOfPeriod {
            end,
            file,
            warnings,
            submit_url,
            ..
        } = outcome
        else {
            panic!("{outcome:?}");
        };
        assert!(end.ends_with("+09:00"));
        assert_eq!(file, "src/bin/a.rs");
        assert_eq!(warnings, vec!["注意の例".to_string()]);
        assert_eq!(
            submit_url,
            "https://atcoder.jp/contests/x/submit?taskScreenName=x_a"
        );
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn refuses_without_login_or_with_turnstile() {
        // ログインしていない（Keychain に値がない）：フォームを読まない
        let keychain = TestKeychain::new("submit-nologin");
        let (base, seen) = fake(contest_routes(|_| {
            redirect("/contests/x/submissions/me", None)
        }));
        let outcome = submit_flow(
            &remote(&keychain, &base),
            &prepared(),
            "x",
            "x_a",
            1,
            String::new(),
            |_| true,
            |_| {},
        );
        assert!(
            matches!(outcome, SubmitOutcome::NotLoggedIn { .. }),
            "{outcome:?}"
        );
        assert_eq!(seen.lock().unwrap().len(), 1);

        // フォームを読んだら /login へ移された（切れた）：Keychain の値を消して送らない
        keychain.0.save("expired").unwrap();
        let (base, _) = fake(Arc::new(|request: &Request, _| {
            let now = now_secs();
            match request.target.as_str() {
                "/contests/x" => ok(&top_page(now - 60, now + 60)),
                _ => redirect("/login?continue=x", None),
            }
        }));
        let outcome = submit_flow(
            &remote(&keychain, &base),
            &prepared(),
            "x",
            "x_a",
            1,
            String::new(),
            |_| true,
            |_| {},
        );
        assert!(
            matches!(outcome, SubmitOutcome::NotLoggedIn { .. }),
            "{outcome:?}"
        );
        assert!(!keychain.0.exists().unwrap());

        // 期間中でも、フォームに Turnstile があれば送らない
        keychain.0.save("session").unwrap();
        let (base, seen) = fake(Arc::new(|request: &Request, _| {
            let now = now_secs();
            match request.target.as_str() {
                "/contests/abc480" => ok(&top_page(now - 60, now + 60)),
                _ => ok(SUBMIT_PAGE),
            }
        }));
        let outcome = submit_flow(
            &remote(&keychain, &base),
            &prepared(),
            "abc480",
            "abc480_a",
            1,
            String::new(),
            |_| true,
            |_| {},
        );
        let SubmitOutcome::Refused {
            reason, submit_url, ..
        } = outcome
        else {
            panic!("{outcome:?}");
        };
        assert!(reason.contains("Turnstile"));
        assert!(submit_url.ends_with("taskScreenName=abc480_a"));
        assert!(seen.lock().unwrap().iter().all(|r| r.method != "POST"));
    }

    #[test]
    fn reports_a_rejected_submission() {
        let keychain = TestKeychain::new("submit-rejected");
        keychain.0.save("session").unwrap();
        // 提出の一覧ではなく、提出のページへ戻された：そのページの知らせを理由にする
        let (base, seen) = fake(Arc::new(|request: &Request, nth: usize| {
            let now = now_secs();
            match (request.method.as_str(), request.target.as_str()) {
                ("GET", "/contests/x") => ok(&top_page(now - 60, now + 60)),
                ("GET", "/contests/x/submit?taskScreenName=x_a") if nth == 0 => ok(&open_form("x")),
                ("GET", "/contests/x/submit?taskScreenName=x_a") => ok(
                    "<div class=\"alert alert-danger alert-dismissible\"><button>×</button>同じコードを短い間隔で提出することはできません</div>",
                ),
                ("POST", "/contests/x/submit") => {
                    redirect("/contests/x/submit?taskScreenName=x_a", None)
                }
                _ => not_found(),
            }
        }));
        let outcome = submit_flow(
            &remote(&keychain, &base),
            &prepared(),
            "x",
            "x_a",
            1,
            String::new(),
            |_| true,
            |_| {},
        );
        let SubmitOutcome::Sent { submission, .. } = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(submission.state, SubmissionState::Rejected);
        assert_eq!(submission.submission_id, None);
        assert_eq!(
            submission.message.as_deref(),
            Some("提出が受け付けられませんでした：同じコードを短い間隔で提出することはできません")
        );
        // 自動では送り直さない
        assert_eq!(
            seen.lock()
                .unwrap()
                .iter()
                .filter(|r| r.method == "POST")
                .count(),
            1
        );
    }

    #[test]
    fn stops_tracking_when_the_status_cannot_be_read() {
        let keychain = TestKeychain::new("submit-unreadable");
        keychain.0.save("session").unwrap();
        let (base, _) = fake(Arc::new(|_: &Request, _| {
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 15\r\nConnection: close\r\n\r\nRequest blocked".to_string()
        }));
        let mut updates = Vec::new();
        track(&remote(&keychain, &base), "x", 123, false, &mut |update| {
            updates.push(update)
        });
        assert_eq!(
            updates,
            vec![Update::Unreadable(
                "判定の状態を読めません（HTTP 403）".to_string()
            )]
        );

        // 判定中のまま上限の時間を過ぎたら止める
        let (base, seen) = fake(Arc::new(|_: &Request, _| ok(STATUS_JUDGING)));
        let remote = Remote {
            cap: Duration::from_millis(30),
            min_interval: Duration::from_millis(10),
            ..remote(&keychain, &base)
        };
        let mut updates = Vec::new();
        track(&remote, "x", 123, false, &mut |update| updates.push(update));
        let Some(Update::Judge {
            tracking: false,
            message: Some(message),
            ..
        }) = updates.last()
        else {
            panic!("{updates:?}");
        };
        assert!(message.contains("「更新」"));
        assert!(seen.lock().unwrap().len() <= 4);
    }

    #[test]
    fn prepares_the_bin_source_with_warnings() {
        let root =
            std::env::temp_dir().join(format!("atcoder-studio-submit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("pkg/src/bin")).unwrap();
        std::fs::create_dir_all(root.join("mylib/src")).unwrap();
        std::fs::write(
            root.join("mylib/Cargo.toml"),
            "[package]\nname = \"mylib\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        std::fs::write(root.join("mylib/src/lib.rs"), "").unwrap();
        std::fs::write(
            root.join("pkg/Cargo.toml"),
            "[package]\nname = \"pkg\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nproconio = \"0.4\"\nmylib = { path = \"../mylib\" }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("pkg/Cargo.lock"),
            "version = 4\n\n[[package]]\nname = \"proconio\"\nversion = \"0.4.5\"\n",
        )
        .unwrap();
        std::fs::write(root.join("pkg/src/bin/a.rs"), "mod helper;\nfn main() {}\n").unwrap();
        std::fs::write(root.join("pkg/src/bin/b.rs"), "fn main() {}\n").unwrap();
        let root = root.canonicalize().unwrap();
        let dir = root.join("pkg");
        let cargo = crate::toolchain::find_cargo().unwrap();
        let metadata = crate::toolchain::metadata_json(&cargo, &dir).unwrap();
        let prepared = prepare(&root, &dir, &metadata, "a", "abc480_b", None).unwrap();
        assert_eq!(prepared.file, "pkg/src/bin/a.rs");
        assert_eq!(prepared.source, "mod helper;\nfn main() {}\n");
        let warnings = prepared.warnings.join("\n");
        assert_eq!(prepared.warnings.len(), 4, "{warnings}");
        assert!(warnings.contains("mod helper;"));
        assert!(warnings.contains("proconio") && warnings.contains("0.4.5"));
        assert!(warnings.contains("mylib"));
        assert!(warnings.contains("bin「a」"));
        // Phase 29：送る前のビルドの確かめに使う依存。`../mylib` の相対パスは、絶対パスになる（足す条件 d）
        let plan = prepared.rust_check.clone().unwrap();
        let names: Vec<&str> = plan.dependencies.iter().map(|d| d.name.as_str()).collect();
        // cargo metadata は、依存を名前の順に並べる
        assert_eq!(names, ["mylib", "proconio"]);
        let mylib = plan.dependencies[0].path.clone().unwrap();
        assert!(mylib.is_absolute() && mylib.ends_with("mylib"), "{mylib:?}");
        assert_eq!(
            plan.lock
                .as_deref()
                .and_then(|lock| lock.canonicalize().ok()),
            dir.join("Cargo.lock").canonicalize().ok()
        );
        // 上限を超えるコードは送らない
        std::fs::write(dir.join("src/bin/b.rs"), "/".repeat(SOURCE_LIMIT + 1)).unwrap();
        assert!(
            prepare(&root, &dir, &metadata, "b", "abc480_b", None)
                .unwrap_err()
                .contains("512 KiB")
        );
        assert!(prepare(&root, &dir, &metadata, "c", "abc480_c", None).is_err());
        // ソースが作業領域の外にある（作業領域を mylib にしたとき）
        assert!(
            prepare(&root.join("mylib"), &dir, &metadata, "a", "abc480_a", None)
                .unwrap_err()
                .contains("作業領域の外")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sample_gate_needs_a_full_passing_test_on_the_current_source() {
        let target = Target {
            package: "abc480_a".to_string(),
            bin: "abc480_a".to_string(),
            language: crate::language::Language::Rust,
        };
        let tested =
            |time_ms: u64, kind: history::Kind, total, accepted, failed, unjudged, interrupted| {
                history::EntryView {
                    time_ms,
                    package: "abc480_a".to_string(),
                    bin: "abc480_a".to_string(),
                    kind,
                    finish: Finish::Tested {
                        total,
                        accepted,
                        failed,
                        unjudged,
                        interrupted,
                        max_elapsed_ms: None,
                    },
                }
            };
        let pass = tested(1000, history::Kind::Test, 3, 3, 0, 0, false);
        let gate = |entries: &[history::EntryView], modified: Option<u64>| {
            sample_gate(entries, &target, modified, true)
        };
        // 全ケース AC、そのあとソースが変わっていない
        assert_eq!(
            gate(std::slice::from_ref(&pass), Some(1000)),
            SampleGate::Passed { total: 3 }
        );
        // ケースがない（対話の問題など）は、確かめられない（ダイアログを出す）
        assert_eq!(
            sample_gate(std::slice::from_ref(&pass), &target, Some(900), false),
            SampleGate::Unconfirmed
        );
        // 目視確認のケースがある
        assert_eq!(
            gate(
                &[tested(1000, history::Kind::Test, 3, 2, 0, 1, false)],
                Some(900)
            ),
            SampleGate::Unconfirmed
        );
        // 通っていないもの
        let failed = |gate: SampleGate| matches!(gate, SampleGate::Failed { .. });
        assert!(failed(gate(&[], Some(900))));
        assert!(failed(gate(std::slice::from_ref(&pass), Some(1001))));
        assert!(failed(gate(std::slice::from_ref(&pass), None)));
        assert!(failed(gate(
            &[tested(1000, history::Kind::Test, 3, 2, 1, 0, false)],
            Some(900)
        )));
        assert!(failed(gate(
            &[tested(1000, history::Kind::Test, 3, 3, 0, 0, true)],
            Some(900)
        )));
        assert!(failed(gate(
            &[tested(1000, history::Kind::Test, 0, 0, 0, 0, false)],
            Some(900)
        )));
        // 新しい順。最後が一部のケースだけなら、前の全ケースの AC は使わない
        let partial = tested(2000, history::Kind::PartialTest, 1, 1, 0, 0, false);
        assert!(failed(gate(&[partial, pass.clone()], Some(900))));
        // ビルドに失敗した
        let compile = history::EntryView {
            finish: Finish::CompileError,
            ..pass.clone()
        };
        assert!(failed(gate(&[compile], Some(900))));
        // ほかのバイナリ・パッケージの結果は使わない
        let other = history::EntryView {
            bin: "other".to_string(),
            ..pass.clone()
        };
        assert!(failed(gate(&[other], Some(900))));
        // 実行・提出の記録は飛ばして、最後のサンプルテストを見る
        let run = history::EntryView {
            kind: history::Kind::Run,
            finish: Finish::CompileError,
            time_ms: 3000,
            ..pass.clone()
        };
        assert_eq!(
            gate(&[run, pass], Some(1000)),
            SampleGate::Passed { total: 3 }
        );
    }

    #[test]
    fn skips_the_dialog_only_when_passed_without_warnings() {
        let off = SubmitSettings {
            test_before_submit: true,
            confirm_dialog: false,
        };
        let passed = SampleGate::Passed { total: 2 };
        assert_eq!(dialog_skip(&passed, &off, &[]), Some(2));
        // 注意があるとき、設定がダイアログを出すとき、通っていないときは省かない
        assert_eq!(
            dialog_skip(
                &passed,
                &off,
                &["別の問題のファイルかもしれません".to_string()]
            ),
            None
        );
        assert_eq!(dialog_skip(&passed, &SubmitSettings::default(), &[]), None);
        assert_eq!(dialog_skip(&SampleGate::Unconfirmed, &off, &[]), None);
        let failed = SampleGate::Failed {
            reason: "x".to_string(),
        };
        assert_eq!(dialog_skip(&failed, &off, &[]), None);
    }

    // ---- コンテストの提出状況（Phase 18 作業 4。D-218） ----

    // 「自分の提出」の 1 ページ（行は（ID、問題、判定）。next があれば、そのページへのリンクを置く）
    fn status_page(rows: &[(u64, &str, &str)], next: Option<u32>) -> String {
        let rows: String = rows
            .iter()
            .map(|(id, task, verdict)| {
                format!(
                    "<tr><td><a href=\"/contests/x/tasks/{task}\">A - あ</a></td><td class=\"text-right submission-score\" data-id=\"{id}\">0</td><td class='text-center'><span class='label label-success' title=\"t\">{verdict}</span></td><td><a href=\"/contests/x/submissions/{id}\">Detail</a></td></tr>"
                )
            })
            .collect();
        let pager = next
            .map(|page| format!("<ul class=\"pagination\"><li><a href='/contests/x/submissions/me?page={page}'>{page}</a></li></ul>"))
            .unwrap_or_default();
        format!("<table><tbody>{rows}</tbody></table>{pager}")
    }

    fn task_entries(tasks: &[(&str, &str)]) -> Vec<crate::problem::TaskEntry> {
        tasks
            .iter()
            .map(|(task, label)| crate::problem::TaskEntry {
                task: task.to_string(),
                label: label.to_string(),
                title: format!("{label} の問題"),
            })
            .collect()
    }

    // 問題の一覧を覚えてあるアプリのフォルダ（読みに行かない）
    fn status_app_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atcoder-studio-status-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("task-lists")).unwrap();
        std::fs::write(
            dir.join("task-lists/x.json"),
            serde_json::to_vec(&task_entries(&[("x_a", "A"), ("x_b", "B"), ("x_c", "C")])).unwrap(),
        )
        .unwrap();
        dir
    }

    #[test]
    fn reads_rows_and_the_next_page_link() {
        // 本物のページを短くした見本：問題・提出の ID・判定
        let (rows, has_next) = parse_mine_page(MINE_PAGE, "abc480", 1);
        assert_eq!(
            rows,
            vec![
                MineRow {
                    id: 10000003,
                    task: "abc480_d".to_string(),
                    verdict: "AC".to_string()
                },
                MineRow {
                    id: 10000002,
                    task: "abc480_c".to_string(),
                    verdict: "AC".to_string()
                },
                MineRow {
                    id: 10000001,
                    task: "abc480_c".to_string(),
                    verdict: "WA".to_string()
                },
            ]
        );
        // 並べ替えのリンク（orderBy）は次のページではない
        assert!(!has_next);
        // 判定中の行（waiting-judge。得点の欄がない）は、詳細のリンクの ID と、判定の欄の文字
        let judging = "<table><tbody><tr><td><a href=\"/contests/x/tasks/x_a\">A</a></td><td class=\"text-center waiting-judge\" data-id=\"7\" colspan=\"3\"><span class='label label-default'>3/15 WA</span></td><td><a href=\"/contests/x/submissions/7\">Detail</a></td></tr>\n<tr><td><a href=\"/contests/y/tasks/y_a\">A</a></td><td class=\"submission-score\" data-id=\"8\">0</td></tr></tbody></table>";
        let (rows, _) = parse_mine_page(judging, "x", 1);
        assert_eq!(
            rows,
            vec![MineRow {
                id: 7,
                task: "x_a".to_string(),
                verdict: "3/15 WA".to_string()
            }]
        );
        // ページ送り：次のページへのリンク（ほかのクエリが付いていてもよい）
        let pager = "<ul class=\"pagination\"><li><a href='/contests/x/submissions/me?f.Task=&amp;page=3'>3</a></li><li><a href='/contests/y/submissions/me?page=2'>2</a></li></ul>";
        assert!(!parse_mine_page(pager, "x", 1).1);
        assert!(parse_mine_page(pager, "x", 2).1);
    }

    #[test]
    fn summarizes_submissions_by_task() {
        let rows = [
            MineRow {
                id: 5,
                task: "x_b".to_string(),
                verdict: "WA".to_string(),
            },
            MineRow {
                id: 3,
                task: "x_b".to_string(),
                verdict: "AC".to_string(),
            },
            MineRow {
                id: 4,
                task: "x_a".to_string(),
                verdict: "TLE".to_string(),
            },
            MineRow {
                id: 9,
                task: "x_z".to_string(),
                verdict: "WJ".to_string(),
            },
        ];
        let tasks = task_entries(&[("x_a", "A"), ("x_b", "B"), ("x_c", "C")]);
        let list = summarize(&tasks, &rows);
        let brief: Vec<_> = list
            .iter()
            .map(|t| {
                (
                    t.task.as_str(),
                    t.label.as_str(),
                    t.accepted,
                    t.last.as_deref(),
                    t.last_id,
                    t.count,
                )
            })
            .collect();
        assert_eq!(
            brief,
            vec![
                ("x_a", "A", false, Some("TLE"), Some(4), 1),
                // AC のあとに WA を出しても AC のまま。最後の判定は新しいほう
                ("x_b", "B", true, Some("WA"), Some(5), 2),
                ("x_c", "C", false, None, None, 0),
                // 一覧にない問題は後ろに足す
                ("x_z", "", false, Some("WJ"), Some(9), 1),
            ]
        );
    }

    #[test]
    fn reads_every_page_of_the_contest() {
        let dir = status_app_dir("pages");
        let keychain = TestKeychain::new("status-pages");
        keychain.0.save("session").unwrap();
        // 2 ページ目の先頭は、読む間に増えた提出で 1 ページ目と重なる
        let (base, seen) = fake(Arc::new(|request: &Request, _| {
            match request.target.as_str() {
                "/contests/x/submissions/me?page=1" => {
                    ok(&status_page(&[(6, "x_a", "WA"), (5, "x_b", "AC")], Some(2)))
                }
                "/contests/x/submissions/me?page=2" => {
                    ok(&status_page(&[(5, "x_b", "AC"), (2, "x_a", "AC")], None))
                }
                _ => not_found(),
            }
        }));
        let StatusOutcome::Read { status } = contest_status(&remote(&keychain, &base), &dir, "x")
        else {
            panic!("読めるはず");
        };
        assert_eq!((status.pages, status.truncated), (2, false));
        let a = &status.tasks[0];
        assert_eq!(
            (a.accepted, a.last.as_deref(), a.count),
            (true, Some("WA"), 2)
        );
        assert_eq!(status.tasks[1].count, 1);
        assert_eq!(status.tasks[2].count, 0);
        // セッションを付けて、コンテストの「自分の提出」だけを読む
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(
            seen.iter()
                .all(|r| r.method == "GET"
                    && r.target.starts_with("/contests/x/submissions/me?page="))
        );
        assert!(
            seen.iter()
                .all(|r| r.head.contains("Cookie: REVEL_SESSION=session"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stops_at_the_page_limit() {
        let dir = status_app_dir("limit");
        let keychain = TestKeychain::new("status-limit");
        keychain.0.save("session").unwrap();
        // どのページにも次のページがある
        let (base, seen) = fake(Arc::new(|request: &Request, _| {
            let page: u64 = request.target.rsplit('=').next().unwrap().parse().unwrap();
            ok(&status_page(
                &[(1000 - page, "x_c", "WA")],
                Some(page as u32 + 1),
            ))
        }));
        let StatusOutcome::Read { status } = contest_status(&remote(&keychain, &base), &dir, "x")
        else {
            panic!("読めるはず");
        };
        assert_eq!((status.pages, status.truncated), (MAX_STATUS_PAGES, true));
        assert_eq!(status.tasks[2].count, MAX_STATUS_PAGES);
        assert_eq!(seen.lock().unwrap().len(), MAX_STATUS_PAGES as usize);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reports_login_and_failures() {
        let dir = status_app_dir("fail");
        // Keychain にない：読みに行かない
        let keychain = TestKeychain::new("status-nologin");
        let (base, seen) = fake(Arc::new(|_: &Request, _| {
            redirect("/login?continue=x", None)
        }));
        assert_eq!(
            contest_status(&remote(&keychain, &base), &dir, "x"),
            StatusOutcome::NotLoggedIn
        );
        assert!(seen.lock().unwrap().is_empty());
        // ログインのページへ移された
        keychain.0.save("expired").unwrap();
        assert_eq!(
            contest_status(&remote(&keychain, &base), &dir, "x"),
            StatusOutcome::NotLoggedIn
        );
        // 読めない（404）
        let keychain = TestKeychain::new("status-404");
        keychain.0.save("session").unwrap();
        let (base, _) = fake(Arc::new(|_: &Request, _| not_found()));
        let StatusOutcome::Failed { message } =
            contest_status(&remote(&keychain, &base), &dir, "x")
        else {
            panic!("失敗するはず");
        };
        assert!(message.contains("HTTP 404"), "{message}");
        // コンテスト ID の形が違えば、読みに行かない
        let (base, seen) = fake(Arc::new(|_: &Request, _| not_found()));
        assert!(matches!(
            contest_status(&remote(&keychain, &base), &dir, "../x"),
            StatusOutcome::Failed { .. }
        ));
        assert!(seen.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- Phase 21 T4：順位表（D-230・D-233）。名前はどれも偽のもの ----

    const STANDINGS_ME: &str = "tester_me";

    // コンテストのトップ（名前・開催期間・Rated対象）
    fn rated_top(start: i64, end: i64, rated: &str) -> String {
        format!(
            "<title>AtCoder Beginner Contest 999 - AtCoder</title>{}<p class=\"small\"><span class=\"mr-2\">Rated対象: {rated}</span></p>",
            top_page(start, end)
        )
    }

    // 自分の提出の 1 ページ目（ページの userScreenName 付き）
    fn mine_with_user(user: &str) -> String {
        format!(
            "<script>var userScreenName = \"{user}\";</script>{}",
            status_page(&[(5, "x_a", "AC")], None)
        )
    }

    // 順位表：Rated の 50 人（user01〜50。user01〜25 が x_b を解いた）と、自分（10 位）
    fn standings_json() -> String {
        let row = |name: &str, rank: u32, solved: bool| {
            serde_json::json!({
                "Rank": rank,
                "UserScreenName": name,
                "IsRated": true,
                "Rating": 1500,
                "OldRating": 1500,
                "Competitions": 100,
                "TaskResults": {
                    "x_a": { "Score": 10000 },
                    "x_b": { "Score": if solved { 10000 } else { 0 } },
                },
                "TotalResult": { "Count": 1 },
            })
        };
        let mut rows: Vec<Value> = (1..=50u32)
            .map(|i| row(&format!("user{i:02}"), i, i <= 25))
            .collect();
        rows.push(row(STANDINGS_ME, 10, true));
        serde_json::json!({
            "Fixed": true,
            "TaskInfo": [
                { "Assignment": "A", "TaskScreenName": "x_a" },
                { "Assignment": "B", "TaskScreenName": "x_b" },
            ],
            "StandingsData": rows,
        })
        .to_string()
    }

    // アプリのフォルダの中のファイル（相対パスと大きさ）
    fn list_files(dir: &Path) -> Vec<(PathBuf, u64)> {
        let mut found = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(folder) = stack.pop() {
            for entry in std::fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    let size = std::fs::metadata(&path).unwrap().len();
                    found.push((path.strip_prefix(dir).unwrap().to_path_buf(), size));
                }
            }
        }
        found.sort();
        found
    }

    fn targets(seen: &Arc<Mutex<Vec<Request>>>) -> Vec<String> {
        seen.lock()
            .unwrap()
            .iter()
            .map(|request| request.target.clone())
            .collect()
    }

    #[test]
    fn reads_the_standings_once_after_the_submissions() {
        let dir = status_app_dir("standings");
        let before = list_files(&dir);
        let keychain = TestKeychain::new("standings-read");
        keychain.0.save("session").unwrap();
        let now = now_secs();
        let json = standings_json();
        let (base, seen) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                "/contests/x/submissions/me?page=1" => ok(&mine_with_user(STANDINGS_ME)),
                "/contests/x?lang=ja" => ok(&rated_top(now - 7200, now - 600, " ~ 1999")),
                "/contests/x/standings/json" => ok(&json),
                _ => not_found(),
            }
        }));
        let tops = TopCache::default();
        let remote = remote(&keychain, &base);
        // Phase 31（AC31-03）：設定の追跡するユーザー（偽の ID）も渡す
        let follow = vec!["user03".to_string(), "fake_none".to_string()];
        let StatusOutcome::Read { status } = contest_overview(&remote, &dir, "x", &tops, &follow)
        else {
            panic!("読めるはず");
        };
        assert_eq!(status.tasks.len(), 3);
        let Some(StandingsOutcome::Read {
            summary,
            follow: table,
            read_at_ms,
        }) = status.standings.clone()
        else {
            panic!("順位表も読めるはず：{:?}", status.standings);
        };
        assert_eq!(summary.mine.as_ref().map(|mine| mine.rank), Some(10));
        assert!(summary.performance.is_some());
        assert_eq!(summary.note, None);
        assert!(read_at_ms > 0);
        // 同じ順位表から作った追跡の表（D-254 の並び：user03〔3 位〕・自分〔10 位〕・順位表にいない ID）
        let users: Vec<&str> = table.rows.iter().map(|row| row.user.as_str()).collect();
        assert_eq!(users, ["user03", STANDINGS_ME, "fake_none"]);
        assert!(table.rows[1].me && table.me_known);
        // 自分の ID は、順位・予想 perf の所には入れない。画面に渡すものの中では、追跡の表の自分の行の 1 か所だけ
        // （Phase 21 では入れなかった。13 章の決めたこと 3 で、自分の行に出すことにした）
        assert!(
            !serde_json::to_string(&summary)
                .unwrap()
                .contains(STANDINGS_ME)
        );
        assert_eq!(
            serde_json::to_string(&status)
                .unwrap()
                .matches(STANDINGS_ME)
                .count(),
            1
        );
        // 自分の提出 → トップ → 順位表の順に 1 回ずつ。トップはセッションなしで読む
        assert_eq!(
            targets(&seen),
            [
                "/contests/x/submissions/me?page=1",
                "/contests/x?lang=ja",
                "/contests/x/standings/json"
            ]
        );
        {
            let seen = seen.lock().unwrap();
            assert!(seen[0].head.contains("Cookie: REVEL_SESSION=session"));
            assert!(!seen[1].head.contains("Cookie:"), "{}", seen[1].head);
            assert!(seen[2].head.contains("Cookie: REVEL_SESSION=session"));
        }
        // 2 回目は、トップを覚えているので読まない
        let StatusOutcome::Read { status } = contest_overview(&remote, &dir, "x", &tops, &[])
        else {
            panic!("読めるはず");
        };
        assert!(matches!(
            status.standings,
            Some(StandingsOutcome::Read { .. })
        ));
        assert_eq!(
            targets(&seen)[3..],
            [
                "/contests/x/submissions/me?page=1",
                "/contests/x/standings/json"
            ]
        );
        // AC21-09：アプリのフォルダに、増えたファイル・大きさの変わったファイルがない
        assert_eq!(list_files(&dir), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn does_not_read_the_standings_before_the_start() {
        let dir = status_app_dir("standings-early");
        let keychain = TestKeychain::new("standings-early");
        keychain.0.save("session").unwrap();
        let now = now_secs();
        let (base, seen) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                "/contests/x/submissions/me?page=1" => ok(&mine_with_user(STANDINGS_ME)),
                "/contests/x?lang=ja" => ok(&rated_top(now + 3600, now + 9600, " ~ 1999")),
                _ => not_found(),
            }
        }));
        let tops = TopCache::default();
        let remote = remote(&keychain, &base);
        for _ in 0..2 {
            let StatusOutcome::Read { status } = contest_overview(&remote, &dir, "x", &tops, &[])
            else {
                panic!("読めるはず");
            };
            assert_eq!(status.standings, Some(StandingsOutcome::NotStarted));
        }
        // Phase 22（5 章の決めたこと 3）：始まる前のトップも覚えるので、トップは 1 回だけ読む。順位表は読まない
        assert_eq!(
            targets(&seen),
            [
                "/contests/x/submissions/me?page=1",
                "/contests/x?lang=ja",
                "/contests/x/submissions/me?page=1"
            ]
        );
        // 残り時間も、覚えたものを使う（読まない）
        let period = contest_period(&remote, "x", &tops, false).unwrap();
        assert_eq!((period.start, period.end), (now + 3600, now + 9600));
        assert_eq!(targets(&seen).len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 始まる前に読んだトップを覚えている。始まったあとの順位表のためには、トップを 1 回だけ読み直す
    #[test]
    fn rereads_the_top_once_after_the_start() {
        let dir = status_app_dir("standings-started");
        let keychain = TestKeychain::new("standings-started");
        keychain.0.save("session").unwrap();
        let now = now_secs();
        let json = standings_json();
        let (base, seen) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                "/contests/x/submissions/me?page=1" => ok(&mine_with_user(STANDINGS_ME)),
                "/contests/x?lang=ja" => ok(&rated_top(now - 600, now + 6000, " ~ 1999")),
                "/contests/x/standings/json" => ok(&json),
                _ => not_found(),
            }
        }));
        let tops = TopCache::default();
        // 開始の 1 時間前に読んで覚えた（開始は 10 分前）
        let early =
            standings::parse_contest_top(&rated_top(now - 600, now + 6000, " ~ 1999")).unwrap();
        tops.put("x", early, now - 4200);
        let remote = remote(&keychain, &base);
        for _ in 0..2 {
            let StatusOutcome::Read { status } = contest_overview(&remote, &dir, "x", &tops, &[])
            else {
                panic!("読めるはず");
            };
            assert!(matches!(
                status.standings,
                Some(StandingsOutcome::Read { .. })
            ));
        }
        assert_eq!(
            targets(&seen),
            [
                "/contests/x/submissions/me?page=1",
                "/contests/x?lang=ja",
                "/contests/x/standings/json",
                "/contests/x/submissions/me?page=1",
                "/contests/x/standings/json"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 残り時間（Phase 22。AC22-04）：同じコンテストでは読み直さない。トップはログインなしで読む
    #[test]
    fn reads_the_contest_period_once() {
        let keychain = TestKeychain::new("period-once");
        keychain.0.save("session").unwrap();
        let now = now_secs();
        let (base, seen) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                "/contests/x?lang=ja" => ok(&rated_top(now - 600, now + 6000, " ~ 1999")),
                "/contests/y?lang=ja" => ok(&rated_top(now + 600, now + 7200, " ~ 1999")),
                _ => not_found(),
            }
        }));
        let tops = TopCache::default();
        let remote = remote(&keychain, &base);
        let period = contest_period(&remote, "x", &tops, false).unwrap();
        assert_eq!(
            period,
            ContestPeriod {
                contest: "x".to_string(),
                name: "AtCoder Beginner Contest 999".to_string(),
                start: now - 600,
                end: now + 6000,
            }
        );
        // 2 回目と、まだ終わっていないときの refresh は読まない
        assert_eq!(contest_period(&remote, "x", &tops, false).unwrap(), period);
        assert_eq!(contest_period(&remote, "x", &tops, true).unwrap(), period);
        // 別のコンテストは、そのコンテストのトップを読む
        let other = contest_period(&remote, "y", &tops, false).unwrap();
        assert_eq!((other.start, other.end), (now + 600, now + 7200));
        assert_eq!(
            targets(&seen),
            ["/contests/x?lang=ja", "/contests/y?lang=ja"]
        );
        assert!(!seen.lock().unwrap()[0].head.contains("Cookie:"));
        // 形の正しくない ID は読まない
        assert!(contest_period(&remote, "../x", &tops, false).is_err());
        assert_eq!(targets(&seen).len(), 2);
    }

    // 残り時間が 0 になったとき（refresh）：終わる前に読んだものだけ 1 回読み直し、延びていればその時刻を返す
    #[test]
    fn rereads_the_period_once_at_the_end() {
        let keychain = TestKeychain::new("period-end");
        keychain.0.save("session").unwrap();
        let now = now_secs();
        let (base, seen) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                // 10 分延びた
                "/contests/x?lang=ja" => ok(&rated_top(now - 7200, now + 600, " ~ 1999")),
                "/contests/z?lang=ja" => ok(&rated_top(now - 7200, now - 60, " ~ 1999")),
                _ => not_found(),
            }
        }));
        let tops = TopCache::default();
        let remote = remote(&keychain, &base);
        // 開催中に読んで覚えた終了の時刻（10 秒前）を過ぎた
        let ended =
            standings::parse_contest_top(&rated_top(now - 7200, now - 10, " ~ 1999")).unwrap();
        tops.put("x", ended.clone(), now - 3600);
        // refresh でないときは読まない
        assert_eq!(
            contest_period(&remote, "x", &tops, false).unwrap().end,
            now - 10
        );
        assert!(targets(&seen).is_empty());
        let period = contest_period(&remote, "x", &tops, true).unwrap();
        assert_eq!(period.end, now + 600);
        // 延びた終了の前の refresh は、読み直さない（くり返さない）
        assert_eq!(
            contest_period(&remote, "x", &tops, true).unwrap().end,
            now + 600
        );
        assert_eq!(targets(&seen), ["/contests/x?lang=ja"]);
        // 終わったあとに読んだものは、refresh でも読み直さない
        tops.put("x", ended, now - 5);
        assert_eq!(
            contest_period(&remote, "x", &tops, true).unwrap().end,
            now - 10
        );
        assert_eq!(targets(&seen).len(), 1);
        // まだ読んでいない、終わったコンテストは 1 回読む（refresh でも 1 回）
        assert_eq!(
            contest_period(&remote, "z", &tops, true).unwrap().end,
            now - 60
        );
        assert_eq!(
            contest_period(&remote, "z", &tops, true).unwrap().end,
            now - 60
        );
        assert_eq!(targets(&seen)[1..], ["/contests/z?lang=ja"]);
    }

    // 読めなかったとき（AC22-05）：理由を返し、覚えない（次にまた読む）
    #[test]
    fn does_not_remember_a_failed_period() {
        let keychain = TestKeychain::new("period-fail");
        keychain.0.save("session").unwrap();
        let (base, seen) = fake(Arc::new(|_: &Request, _| not_found()));
        let tops = TopCache::default();
        let remote = remote(&keychain, &base);
        for _ in 0..2 {
            let message = contest_period(&remote, "x", &tops, false).unwrap_err();
            assert!(message.contains("HTTP 404"), "{message}");
        }
        assert_eq!(targets(&seen).len(), 2);
    }

    #[test]
    fn keeps_the_status_when_only_the_standings_fail() {
        let dir = status_app_dir("standings-fail");
        let keychain = TestKeychain::new("standings-fail");
        keychain.0.save("session").unwrap();
        let now = now_secs();
        // 順位表が 404
        let (base, _) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                "/contests/x/submissions/me?page=1" => ok(&mine_with_user(STANDINGS_ME)),
                "/contests/x?lang=ja" => ok(&rated_top(now - 7200, now - 600, " ~ 1999")),
                _ => not_found(),
            }
        }));
        let StatusOutcome::Read { status } = contest_overview(
            &remote(&keychain, &base),
            &dir,
            "x",
            &TopCache::default(),
            &[],
        ) else {
            panic!("提出状況は読めるはず");
        };
        assert_eq!(status.tasks.len(), 3);
        let Some(StandingsOutcome::Failed { message }) = status.standings else {
            panic!("順位表は失敗するはず");
        };
        assert!(message.contains("HTTP 404"), "{message}");
        // トップが読めない
        let (base, _) = fake(Arc::new(|request: &Request, _| {
            match request.target.as_str() {
                "/contests/x/submissions/me?page=1" => ok(&mine_with_user(STANDINGS_ME)),
                _ => not_found(),
            }
        }));
        let StatusOutcome::Read { status } = contest_overview(
            &remote(&keychain, &base),
            &dir,
            "x",
            &TopCache::default(),
            &[],
        ) else {
            panic!("提出状況は読めるはず");
        };
        let Some(StandingsOutcome::Failed { message }) = status.standings else {
            panic!("順位表は失敗するはず");
        };
        assert!(message.contains("コンテストのページ"), "{message}");
        assert!(!message.contains(STANDINGS_ME));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 決めたこと 17：順位表が上限を超えても止まらず、「大きすぎる」の形の理由が出る（提出状況は残る）
    #[test]
    fn refuses_too_large_standings_without_stopping() {
        let dir = status_app_dir("standings-large");
        let keychain = TestKeychain::new("standings-large");
        keychain.0.save("session").unwrap();
        let now = now_secs();
        let json = standings_json();
        assert!(json.len() > 2000);
        let (base, seen) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                "/contests/x/submissions/me?page=1" => ok(&mine_with_user(STANDINGS_ME)),
                "/contests/x?lang=ja" => ok(&rated_top(now - 7200, now - 600, " ~ 1999")),
                "/contests/x/standings/json" => ok(&json),
                _ => not_found(),
            }
        }));
        let small = Remote {
            large: LargeLimits {
                received: 20_000_000,
                expanded: 2000,
            },
            ..remote(&keychain, &base)
        };
        let StatusOutcome::Read { status } =
            contest_overview(&small, &dir, "x", &TopCache::default(), &[])
        else {
            panic!("提出状況は読めるはず");
        };
        assert_eq!(status.tasks.len(), 3);
        let Some(StandingsOutcome::Failed { message }) = status.standings else {
            panic!("順位表は断るはず");
        };
        assert!(message.starts_with(session::TOO_LARGE), "{message}");
        assert_eq!(targets(&seen).len(), 3);
        // セッションは消さない
        assert_eq!(keychain.0.load().unwrap().as_deref(), Some("session"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn standings_login_redirect_means_not_logged_in() {
        let dir = status_app_dir("standings-login");
        let keychain = TestKeychain::new("standings-login");
        keychain.0.save("session").unwrap();
        let now = now_secs();
        let (base, _) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                "/contests/x/submissions/me?page=1" => ok(&mine_with_user(STANDINGS_ME)),
                "/contests/x?lang=ja" => ok(&rated_top(now - 7200, now - 600, " ~ 1999")),
                _ => redirect("/login?continue=x", None),
            }
        }));
        assert_eq!(
            contest_overview(
                &remote(&keychain, &base),
                &dir,
                "x",
                &TopCache::default(),
                &[]
            ),
            StatusOutcome::NotLoggedIn
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- 「追跡」の「更新」（Phase 31。D-253）。ID はどれも偽のもの ----

    fn follow_names(outcome: &FollowOutcome) -> Vec<String> {
        match outcome {
            FollowOutcome::Read { table, .. } => {
                table.rows.iter().map(|row| row.user.clone()).collect()
            }
            other => panic!("読めるはず：{other:?}"),
        }
    }

    // AC31-02：順位表だけを 1 回読む（「自分の提出」は読まない）。追跡する ID は AtCoder に送らない
    #[test]
    fn reads_only_the_standings_for_the_follow_tab() {
        let keychain = TestKeychain::new("follow-read");
        keychain.0.save("session").unwrap();
        let now = now_secs();
        let json = standings_json();
        let (base, seen) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                "/contests/x?lang=ja" => ok(&rated_top(now - 7200, now - 600, " ~ 1999")),
                "/contests/x/standings/json" => ok(&json),
                _ => not_found(),
            }
        }));
        let tops = TopCache::default();
        let remote = remote(&keychain, &base);
        let follow = vec!["user03".to_string(), "fake_none".to_string()];
        let asked = std::cell::Cell::new(0);
        let me = || {
            asked.set(asked.get() + 1);
            Ok(Some(STANDINGS_ME.to_string()))
        };
        let outcome = contest_standings(&remote, "x", &tops, &follow, me);
        assert_eq!(
            follow_names(&outcome),
            ["user03", STANDINGS_ME, "fake_none"]
        );
        let FollowOutcome::Read { table, read_at_ms } = &outcome else {
            unreachable!();
        };
        assert!(*read_at_ms > 0 && table.me_known);
        assert_eq!(table.rows[0].rank, Some(3));
        assert_eq!(asked.get(), 1);
        // トップ（セッションなし）→ 順位表（セッション付き）。2 回目は、トップを覚えているので順位表だけ
        let outcome = contest_standings(&remote, "x", &tops, &follow, || Ok(None));
        assert_eq!(follow_names(&outcome), ["user03", "fake_none"]);
        assert_eq!(
            targets(&seen),
            [
                "/contests/x?lang=ja",
                "/contests/x/standings/json",
                "/contests/x/standings/json"
            ]
        );
        let seen = seen.lock().unwrap();
        assert!(!seen[0].head.contains("Cookie:"), "{}", seen[0].head);
        assert!(seen[1].head.contains("Cookie: REVEL_SESSION=session"));
        // 追跡する ID と自分の ID は、送ったものに入らない
        for request in seen.iter() {
            for name in ["user03", "fake_none", STANDINGS_ME] {
                assert!(!request.head.contains(name), "{}", request.head);
            }
        }
    }

    // S3-01・S3-02・S3-06（小さな作業 3）：「更新」とサイドバーの読みで、追跡の表が予想 perf も同じになる。
    // 自分の行はサイドバーの予想 perf と同じ。読む先と回数は、予想 perf を出す前と同じ
    #[test]
    fn both_reads_give_the_same_follow_performance() {
        let dir = status_app_dir("follow-perf");
        let keychain = TestKeychain::new("follow-perf");
        keychain.0.save("session").unwrap();
        let now = now_secs();
        let json = standings_json();
        let (base, seen) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                "/contests/x/submissions/me?page=1" => ok(&mine_with_user(STANDINGS_ME)),
                "/contests/x?lang=ja" => ok(&rated_top(now - 7200, now - 600, " ~ 1999")),
                "/contests/x/standings/json" => ok(&json),
                _ => not_found(),
            }
        }));
        let remote = remote(&keychain, &base);
        let follow = vec!["user03".to_string(), "fake_none".to_string()];
        let outcome = contest_standings(&remote, "x", &TopCache::default(), &follow, || {
            Ok(Some(STANDINGS_ME.to_string()))
        });
        let FollowOutcome::Read { table: updated, .. } = outcome else {
            panic!("読めるはず：{outcome:?}");
        };
        assert_eq!(
            targets(&seen),
            ["/contests/x?lang=ja", "/contests/x/standings/json"]
        );
        seen.lock().unwrap().clear();
        let StatusOutcome::Read { status } =
            contest_overview(&remote, &dir, "x", &TopCache::default(), &follow)
        else {
            panic!("読めるはず");
        };
        let Some(StandingsOutcome::Read {
            summary,
            follow: table,
            ..
        }) = status.standings
        else {
            panic!("順位表も読めるはず");
        };
        assert_eq!(
            targets(&seen),
            [
                "/contests/x/submissions/me?page=1",
                "/contests/x?lang=ja",
                "/contests/x/standings/json"
            ]
        );
        assert_eq!(updated, *table);
        assert!(table.rows[0].performance.is_some());
        assert!(table.rows[1].me && summary.performance.is_some());
        assert_eq!(table.rows[1].performance, summary.performance);
        assert_eq!(table.rows[2].performance, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // AC31-06：始まる前は順位表を読まず、自分の ID も確かめない（トップは 1 回だけ読む）
    #[test]
    fn follow_tab_waits_for_the_start() {
        let keychain = TestKeychain::new("follow-early");
        keychain.0.save("session").unwrap();
        let now = now_secs();
        let (base, seen) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                "/contests/x?lang=ja" => ok(&rated_top(now + 3600, now + 9600, " ~ 1999")),
                _ => not_found(),
            }
        }));
        let tops = TopCache::default();
        let remote = remote(&keychain, &base);
        for _ in 0..2 {
            let outcome = contest_standings(&remote, "x", &tops, &[], || {
                panic!("始まる前は、自分の ID を確かめない")
            });
            assert_eq!(outcome, FollowOutcome::NotStarted);
        }
        assert_eq!(targets(&seen), ["/contests/x?lang=ja"]);
    }

    // AC31-05：ログインしていなければ、何も読まない。順位表でログインのページへ移されたときも同じ。
    // 自分の ID を確かめられないとき・形の違うコンテスト ID は、理由を出す（順位表は読まない）
    #[test]
    fn follow_tab_needs_login() {
        let now = now_secs();
        let (base, seen) = fake(Arc::new(move |request: &Request, _| {
            match request.target.as_str() {
                "/contests/x?lang=ja" => ok(&rated_top(now - 7200, now - 600, " ~ 1999")),
                _ => redirect("/login?continue=x", None),
            }
        }));
        let empty = TestKeychain::new("follow-nologin");
        let outcome = contest_standings(
            &remote(&empty, &base),
            "x",
            &TopCache::default(),
            &[],
            || panic!("ログインしていなければ、自分の ID を確かめない"),
        );
        assert_eq!(outcome, FollowOutcome::NotLoggedIn);
        assert!(targets(&seen).is_empty());
        let keychain = TestKeychain::new("follow-redirect");
        keychain.0.save("session").unwrap();
        let outcome = contest_standings(
            &remote(&keychain, &base),
            "x",
            &TopCache::default(),
            &[],
            || Ok(Some(STANDINGS_ME.to_string())),
        );
        assert_eq!(outcome, FollowOutcome::NotLoggedIn);
        assert_eq!(
            targets(&seen),
            ["/contests/x?lang=ja", "/contests/x/standings/json"]
        );
        // 自分の ID を確かめられない
        let keychain = TestKeychain::new("follow-me-failed");
        keychain.0.save("session").unwrap();
        let tops = TopCache::default();
        let outcome = contest_standings(&remote(&keychain, &base), "x", &tops, &[], || {
            Err("ログインしているアカウントの ID を読めません".to_string())
        });
        assert_eq!(
            outcome,
            FollowOutcome::Failed {
                message: "ログインしているアカウントの ID を読めません".to_string()
            }
        );
        assert_eq!(targets(&seen).len(), 3);
        // 形の違うコンテスト ID は、読む前に断る
        let outcome = contest_standings(&remote(&keychain, &base), "../x", &tops, &[], || Ok(None));
        assert!(
            matches!(outcome, FollowOutcome::Failed { .. }),
            "{outcome:?}"
        );
        assert_eq!(targets(&seen).len(), 3);
    }
}
