mod atcoder_problems;
mod commands;
mod compare;
mod complexity;
mod confirm;
mod cpp;
mod cpp_bundle;
mod debug;
mod gen_template;
mod history;
mod images;
mod input_cpp;
mod input_gen;
mod input_py;
mod interactive;
mod language;
mod lsp;
#[cfg(windows)]
mod manual;
mod menu;
mod notify;
mod open;
mod problem;
mod problem_marks;
mod process;
mod python;
mod python_bundle;
mod random;
mod reserve;
mod run;
mod rust_bundle;
mod rust_check;
mod rust_library;
mod sanitize;
mod scaffold;
mod search;
mod search_places;
mod session;
mod snippets;
mod sources;
mod standings;
mod storage;
mod submit;
mod toolchain;
mod trust;
#[cfg(windows)]
mod win;
mod workspace;

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{Emitter, Manager, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

// 単一起動のロック（D-040）。プロセスが終わるまで持ち続ける。
// これを持たないプロセス（2 つ目の起動）は、IDE 専用のファイルを読み書きしない（commands::ensure_primary）
pub(crate) struct InstanceLock(#[allow(dead_code)] std::fs::File);

// 閉じる・終える前の保存の途中なら true（D-084）。保存の途中にもう一度閉じようとしたら、そのまま閉じる
#[derive(Default)]
pub struct Closing(pub AtomicBool);

// 閉じる・終える前に、フロントエンドに保存を頼む。フロントエンドは保存し終えたら finish_close を呼ぶ
fn request_close<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    let closing = app.state::<Closing>();
    if closing.0.swap(true, Ordering::SeqCst) {
        // すでに保存の途中（フロントエンドが応えないときなど）。そのまま閉じる
        return false;
    }
    let _ = app.emit("close-requested", ());
    true
}

// Windows：WebView2 のブラウザの既定のキー（Ctrl+R・F5 の再読み込み、Ctrl+F の検索、Ctrl+P の印刷など）を切り、
// アプリのキー割り当て（Ctrl+R は実行）に回す（Windows 移植の段階 1 C9。docs/windows-port-plan.md 9.1 の 5）。
// Tauri 2.12.4 には設定がないので、WebView2 の設定を直接変える。コピー・貼り付けなどの編集のキーが使えるままかは未確認
#[cfg(windows)]
fn disable_browser_keys<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) {
    let _ = window.with_webview(|webview| {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
        use windows_core::Interface;
        // SAFETY: Tauri から渡された、生きている WebView2 のコントローラーを、このクロージャーの中でだけ使う
        unsafe {
            let Ok(core) = webview.controller().CoreWebView2() else {
                return;
            };
            let Ok(settings) = core.Settings() else {
                return;
            };
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings3>() {
                let _ = settings.SetAreBrowserAcceleratorKeysEnabled(false);
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // 判定・コンテストの開始の通知（Phase 22。notify.rs）。macOS だけ（Windows は Shell_NotifyIconW）。
    // Rust 側からだけ使う。WebView には notification の権限を与えない（capability に入れない）
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_plugin_notification::init());
    builder
        // フォルダ選択の画面を Rust 側から開くために使う。WebView には dialog の権限を与えない（capability に入れない）
        .plugin(tauri_plugin_dialog::init())
        .manage(commands::Workspace::default())
        .manage(Closing::default())
        .manage(run::RunControl::default())
        .manage(lsp::LspControl::default())
        .manage(debug::DebugControl::default())
        .manage(session::SessionState::default())
        .manage(submit::SubmitState::default())
        .manage(submit::TopCache::default())
        .manage(notify::StartWatch::default())
        .manage(scaffold::ScaffoldControl::default())
        .manage(reserve::ReserveControl::default())
        .manage(commands::SettingsStamp::default())
        .manage(search::SearchControl::default())
        .manage(search_places::PlacesState::default())
        .manage(commands::SnippetsStamp::default())
        // メニュー（D-083）
        .menu(menu::build)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            if id == menu::QUIT {
                if !request_close(app) {
                    app.exit(0);
                }
            } else if id == menu::OPEN_FOLDER
                || id == menu::CLOSE_TAB
                || id == menu::RESTART_RUST_ANALYZER
                || id == menu::OPEN_SETTINGS
            {
                let _ = app.emit("menu-command", id.to_string());
            }
        })
        // ウィンドウを閉じる前に保存する（D-084）。main の窓だけ（ログインの窓を閉じても IDE を終えない。D-148）
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
                && request_close(window.app_handle())
            {
                api.prevent_close();
            }
        })
        // 2 つ目の起動なら知らせて終わる（D-040）
        .setup(|app| {
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                disable_browser_keys(&window);
            }
            let dir = app.path().app_config_dir()?;
            match storage::acquire_instance_lock(&dir) {
                Ok(Some(lock)) => {
                    app.manage(InstanceLock(lock));
                }
                Ok(None) => {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.hide();
                    }
                    let handle = app.handle().clone();
                    app.dialog()
                        .message("AtCoder Studio はすでに起動しています。")
                        .title("AtCoder Studio")
                        .kind(MessageDialogKind::Info)
                        .show(move |_| handle.exit(0));
                }
                Err(error) => return Err(error.into()),
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::open_workspace,
            commands::list_directory,
            commands::read_file,
            commands::write_file,
            commands::create_new_file,
            commands::rename_existing_file,
            commands::create_new_folder,
            commands::delete_file,
            commands::save_expected,
            commands::file_stamps,
            commands::ask_external_change,
            commands::load_app_state,
            commands::save_app_state,
            commands::ask_discard_changes,
            commands::trust_workspace,
            commands::search_workspace,
            commands::replace_in_workspace,
            commands::undo_replace,
            commands::search_places,
            commands::add_search_places,
            commands::set_search_place_enabled,
            commands::remove_search_place,
            commands::search_place,
            commands::read_search_place_file,
            commands::reload_snippets,
            commands::open_snippets_file,
            commands::import_vscode_snippets,
            commands::template_files,
            commands::open_templates_folder,
            commands::open_library_folder,
            commands::open_rust_library_folder,
            commands::open_python_library_folder,
            commands::rust_library_dependency,
            commands::make_input,
            commands::fill_cpp_input,
            commands::fill_python_input,
            commands::reload_settings,
            commands::save_settings,
            commands::open_settings_file,
            commands::finish_close,
            commands::cancel_close,
            commands::resolve_target,
            commands::start_run,
            commands::start_random,
            commands::start_complexity,
            commands::start_interactive,
            commands::stop_run,
            commands::send_run_input,
            commands::end_run_input,
            commands::start_debug,
            commands::debug_step,
            commands::debug_set_breakpoints,
            commands::debug_stack,
            commands::debug_scopes,
            commands::debug_variables,
            commands::debug_evaluate,
            commands::load_history,
            commands::clear_history,
            commands::load_problem,
            commands::load_problem_images,
            commands::problem_difficulties,
            commands::past_problems,
            commands::problem_marks,
            commands::set_problem_mark,
            commands::set_problem_retry,
            commands::set_problem_memo,
            commands::retry_problems,
            commands::load_task_list,
            commands::open_problem_page,
            commands::open_editorial_page,
            commands::atcoder_login,
            commands::atcoder_session,
            commands::atcoder_logout,
            commands::atcoder_submit,
            commands::atcoder_submissions,
            commands::contest_status,
            commands::contest_period,
            commands::contest_standings,
            commands::watch_contest_start,
            commands::atcoder_refresh_submission,
            commands::submit_source,
            commands::open_submit_page,
            commands::open_submission_page,
            commands::create_problem_package,
            commands::ask_restart_package,
            commands::restart_package,
            commands::create_random_programs,
            commands::create_contest_packages,
            commands::stop_scaffold,
            commands::reserve_contest,
            commands::run_reserved_contest,
            commands::cancel_reservation,
            commands::problem_choice,
            commands::package_problem,
            commands::set_problem_choice,
            commands::save_samples,
            commands::add_test_case,
            commands::lsp_start,
            commands::lsp_send,
            commands::lsp_locate,
            commands::locate_source,
            commands::read_source,
            commands::lsp_stop
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| {
            // アプリが終わるときは、実行中のビルド・プログラム・デバッグを止めてから終わる。
            // 利用者のプロセスは別のプロセスグループなので、IDE が終わっても残るため（D-095、AC2-12）。
            // デバッグも同じ止める印で止まる（D-146 2.10）
            if let tauri::RunEvent::Exit = event {
                app.state::<run::RunControl>().stop_and_wait();
                // rust-analyzer も止める（D-124）
                app.state::<lsp::LspControl>().stop();
                // 通知領域のアイコンを消す（Phase 22。Windows の通知）
                #[cfg(windows)]
                notify::remove_icon();
            }
        });
}
