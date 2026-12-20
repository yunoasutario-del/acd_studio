// 通知（Phase 22。元の版の D-235・D-239。docs/windows-features-plan.md 5 章）。Rust 側からだけ出す（画面〔WebView〕からは使わないので、権限は足さない）。
// - macOS：Tauri の公式の tauri-plugin-notification（元の版と同じ）
// - Windows：通知領域のアイコンの吹き出し（Shell_NotifyIconW）。プラグインは、インストーラーで入れていない exe では、
//   target\release の中なら「Windows PowerShell」の名前で出し、外では出せなかったため（CP3a・CP3b。5 章の決めたこと 1 の追記）
// - ほか（Linux など）：何もしない
// 通知の中身と、出すかどうかの決め方は、OS に依らない小さな関数にしてテストする
use crate::storage::NotifySettings;
use tauri::{AppHandle, Runtime};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub title: String,
    pub body: String,
}

// 設定の画面で保存したとき、どちらかの通知をオフからオンにしたか（そのときだけテストの通知を出す。決めたこと 8）
pub fn turned_on(before: &NotifySettings, after: &NotifySettings) -> bool {
    (!before.judge && after.judge) || (!before.contest_start && after.contest_start)
}

// テストの通知の中身
pub fn test_message() -> Message {
    Message {
        title: "AtCoder Studio の通知のテスト".to_string(),
        body: "判定・コンテストの開始は、このように知らせます（IDE の窓が手前にないときだけ）"
            .to_string(),
    }
}

// 判定・開始の通知を出すか：設定でオンで、IDE の窓が手前にないときだけ（元の版の D-239）
pub fn should_notify(enabled: bool, focused: bool) -> bool {
    enabled && !focused
}

// 判定の通知の中身。題は「AC：abc480_c」、本文は「C - 問題名・300 点・123 ms・3600 KiB」（分からない所は書かない）
pub fn judge_message(task: &str, task_title: &str, judge: &crate::submit::Judge) -> Message {
    let parts: Vec<String> = [
        (!task_title.is_empty()).then(|| task_title.to_string()),
        judge.score.as_ref().map(|score| format!("{score} 点")),
        judge.time_ms.map(|ms| format!("{ms} ms")),
        judge.memory_kib.map(|kib| format!("{kib} KiB")),
    ]
    .into_iter()
    .flatten()
    .collect();
    Message {
        title: format!("{}：{task}", judge.label),
        body: parts.join("・"),
    }
}

// 開始の通知の中身。名前が分からなければ ID を使う
pub fn start_message(contest: &str, name: &str) -> Message {
    let name = if name.is_empty() { contest } else { name };
    Message {
        title: format!("{name} が始まりました"),
        body: format!("{contest}：ツールバーに残り時間を出していたコンテストです"),
    }
}

// 予約したコンテストを作り終えたときの知らせ（Phase 41。docs/windows-features-plan.md 25 章の決めたこと 6）
pub fn reserve_done_message(contest: &str, made: usize, total: usize) -> Message {
    Message {
        title: format!("{contest} の問題を作りました（{made} 問）"),
        body: format!("予約していたコンテストです：{total} 問のうち {made} 問を作りました"),
    }
}

// 予約したコンテストを作れなかったときの知らせ
pub fn reserve_failed_message(contest: &str, error: &str) -> Message {
    Message {
        title: format!("{contest} の問題を作れませんでした"),
        body: error.to_string(),
    }
}

// 始まってからこの秒数より後に気づいたとき（PC が眠っていたなど）は、開始の通知を出さない
pub const LATE_SECONDS: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartWait {
    // 始まった（出してよい）
    Started,
    // 始まって LATE_SECONDS より後に気づいた
    Late,
    // 待つのをやめた（ほかのコンテストに替わった・残り時間を出さなくなった）
    Stopped,
}

// 開始の時刻まで待つ。時計だけを見て、AtCoder は読まない（5 章の決めたこと 7）。
// now は今の時刻（UNIX 時間の秒）、pause は 1 回の待ち（本物は 1 秒）、watching は、まだそのコンテストを見ているか
pub fn wait_for_start(
    start: i64,
    now: impl Fn() -> i64,
    pause: impl Fn(),
    watching: impl Fn() -> bool,
) -> StartWait {
    loop {
        if !watching() {
            return StartWait::Stopped;
        }
        let time = now();
        if time >= start {
            return if time - start > LATE_SECONDS {
                StartWait::Late
            } else {
                StartWait::Started
            };
        }
        pause();
    }
}

// 開始の通知の待ち。generation は、画面が見ているコンテストを伝えるたびに進め、前の待ちをやめさせる。
// claimed は、開始の通知を出したコンテスト（同じコンテストでは 1 回だけ）
#[derive(Default)]
pub struct StartWatch(std::sync::Mutex<WatchState>);

#[derive(Default)]
struct WatchState {
    generation: u64,
    claimed: std::collections::HashSet<String>,
}

impl StartWatch {
    fn lock(&self) -> std::sync::MutexGuard<'_, WatchState> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // 新しく見始める（前の待ちはやめる）。返す数は is_current に渡す
    pub fn begin(&self) -> u64 {
        let mut state = self.lock();
        state.generation += 1;
        state.generation
    }

    pub fn is_current(&self, generation: u64) -> bool {
        self.lock().generation == generation
    }

    // そのコンテストで初めてなら true
    pub fn claim(&self, contest: &str) -> bool {
        self.lock().claimed.insert(contest.to_string())
    }
}

// IDE の窓（main）が手前にあるか。分からないときは手前でないとする
pub fn main_window_focused<R: Runtime>(app: &AppHandle<R>) -> bool {
    use tauri::Manager;
    app.get_webview_window("main")
        .and_then(|window| window.is_focused().ok())
        .unwrap_or(false)
}

// Windows の吹き出し（NOTIFYICONDATAW）の題と本文に入る、UTF-16 の数（終わりの 0 を除く）。
// szInfoTitle は 64、szInfo は 256 の WCHAR（終わりの 0 を含む）。
// 使うのは Windows の吹き出し（mod balloon）とテストだけなので、ほかの OS のビルドには入れない
// （macOS の cargo clippy の dead_code の warning を出さないため。小さな作業 1 の件 4）
#[cfg(any(windows, test))]
pub const TITLE_UNITS: usize = 63;
#[cfg(any(windows, test))]
pub const BODY_UNITS: usize = 255;

// text を UTF-16 にして、max_units 個までに切る（終わりの 0 は付けない）。サロゲートの対（絵文字など）は途中で割らず、入らなければ落とす
#[cfg(any(windows, test))]
pub fn utf16_truncate(text: &str, max_units: usize) -> Vec<u16> {
    let mut units = Vec::new();
    let mut buffer = [0u16; 2];
    for c in text.chars() {
        let encoded = c.encode_utf16(&mut buffer);
        if units.len() + encoded.len() > max_units {
            break;
        }
        units.extend_from_slice(encoded);
    }
    units
}

// 通知を出す。画面の処理を止めないよう、別のスレッドから出す。出せなかったときは何もしない
// （許可されていないかどうかは、IDE からは分からない）
#[cfg(target_os = "macos")]
pub fn show<R: Runtime>(app: &AppHandle<R>, message: Message) {
    let app = app.clone();
    std::thread::spawn(move || {
        use tauri_plugin_notification::NotificationExt;
        let _ = app
            .notification()
            .builder()
            .title(message.title)
            .body(message.body)
            .show();
    });
}

// Windows：メインの窓の通知領域のアイコンから吹き出しを出す
#[cfg(windows)]
pub fn show<R: Runtime>(app: &AppHandle<R>, message: Message) {
    use tauri::Manager;
    let Some(hwnd) = app
        .get_webview_window("main")
        .and_then(|window| window.hwnd().ok())
    else {
        return;
    };
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || balloon::show(hwnd, &message.title, &message.body));
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn show<R: Runtime>(app: &AppHandle<R>, message: Message) {
    let _ = (app, message);
}

// アプリを終えるときに、通知領域のアイコンを消す（Windows。残すと、マウスを乗せるまで消えないため）
#[cfg(windows)]
pub fn remove_icon() {
    balloon::remove();
}

#[cfg(windows)]
mod balloon {
    use super::{BODY_UNITS, TITLE_UNITS, utf16_truncate};
    use std::sync::{Mutex, MutexGuard};
    use std::time::Duration;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_INFO, NIF_TIP, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HICON, ICON_BIG, ICON_SMALL, IDI_APPLICATION, LoadIconW, SMTO_ABORTIFHUNG,
        SendMessageTimeoutW, WM_GETICON,
    };

    // このアプリの通知領域のアイコンの番号（窓ごとに決める数。1 つだけ使う）
    const ICON_ID: u32 = 22;
    // 最後の通知から、アイコンを消すまでの秒数
    const SHOW_SECONDS: u64 = 10;
    // 通知領域のアイコンに、マウスを乗せたときの文（szTip は 128 の WCHAR）
    const TIP: &str = "AtCoder Studio";

    // アイコンを出しているか。generation は通知のたびに進め、消す前に、あとから別の通知が出ていないかを見る
    struct Icon {
        hwnd: isize,
        generation: u64,
        visible: bool,
    }

    static ICON: Mutex<Icon> = Mutex::new(Icon {
        hwnd: 0,
        generation: 0,
        visible: false,
    });

    fn lock() -> MutexGuard<'static, Icon> {
        ICON.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn base(hwnd: isize) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd as HWND,
            uID: ICON_ID,
            ..Default::default()
        }
    }

    // 欄は 0 で埋まっている。units は欄より 1 つ以上短い（終わりの 0 が残る）
    fn put(field: &mut [u16], units: &[u16]) {
        field[..units.len()].copy_from_slice(units);
    }

    // 窓のアイコン。なければ Windows の既定のアプリのアイコン
    fn window_icon(hwnd: isize) -> HICON {
        for kind in [ICON_SMALL, ICON_BIG] {
            let mut icon = 0usize;
            // SAFETY: hwnd は Tauri から受け取った窓。応えないときは 500 ミリ秒であきらめる
            let ok = unsafe {
                SendMessageTimeoutW(
                    hwnd as HWND,
                    WM_GETICON,
                    kind as usize,
                    0,
                    SMTO_ABORTIFHUNG,
                    500,
                    &mut icon,
                )
            };
            if ok != 0 && icon != 0 {
                return icon as HICON;
            }
        }
        // SAFETY: Windows の決まったアイコンを読むだけ
        unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) }
    }

    pub fn show(hwnd: isize, title: &str, body: &str) {
        let mut data = base(hwnd);
        data.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
        data.hIcon = window_icon(hwnd);
        data.dwInfoFlags = NIIF_USER;
        let tip_units = data.szTip.len() - 1;
        put(&mut data.szTip, &utf16_truncate(TIP, tip_units));
        put(&mut data.szInfoTitle, &utf16_truncate(title, TITLE_UNITS));
        put(&mut data.szInfo, &utf16_truncate(body, BODY_UNITS));
        let generation = {
            let mut icon = lock();
            // SAFETY: data は、大きさを cbSize に書いた NOTIFYICONDATAW
            let shown = (icon.visible
                && icon.hwnd == hwnd
                && unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } != 0)
                || unsafe { Shell_NotifyIconW(NIM_ADD, &data) } != 0;
            if !shown {
                return;
            }
            icon.hwnd = hwnd;
            icon.visible = true;
            icon.generation += 1;
            icon.generation
        };
        std::thread::sleep(Duration::from_secs(SHOW_SECONDS));
        let mut icon = lock();
        if icon.visible && icon.generation == generation {
            delete(&mut icon);
        }
    }

    fn delete(icon: &mut Icon) {
        let data = base(icon.hwnd);
        // SAFETY: 足したときと同じ窓と番号で消す
        unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
        icon.visible = false;
    }

    pub fn remove() {
        let mut icon = lock();
        if icon.visible {
            delete(&mut icon);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(judge: bool, contest_start: bool) -> NotifySettings {
        NotifySettings {
            judge,
            contest_start,
        }
    }

    #[test]
    fn tests_only_when_turned_on() {
        let off = settings(false, false);
        // オフからオンにした（どちらか・両方）
        assert!(turned_on(&off, &settings(true, false)));
        assert!(turned_on(&off, &settings(false, true)));
        assert!(turned_on(&off, &settings(true, true)));
        assert!(turned_on(&settings(true, false), &settings(true, true)));
        // 片方をオフにして、もう片方をオンにした
        assert!(turned_on(&settings(true, false), &settings(false, true)));
        // オンのまま・オフにした・オフのまま
        assert!(!turned_on(&off, &off));
        assert!(!turned_on(&settings(true, true), &settings(true, true)));
        assert!(!turned_on(&settings(true, true), &off));
        assert!(!turned_on(&settings(false, true), &settings(false, true)));
    }

    #[test]
    fn truncates_by_utf16_units_without_splitting_pairs() {
        let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        // 入るものはそのまま
        assert_eq!(utf16_truncate("", 63), Vec::<u16>::new());
        assert_eq!(utf16_truncate("AC：abc480_c", 63), units("AC：abc480_c"));
        let exact = "あ".repeat(TITLE_UNITS);
        assert_eq!(utf16_truncate(&exact, TITLE_UNITS), units(&exact));
        // 長いものは UTF-16 の数で切る（日本語の 1 字は 1 つ）
        let long = "い".repeat(BODY_UNITS + 10);
        assert_eq!(
            utf16_truncate(&long, BODY_UNITS),
            units(&"い".repeat(BODY_UNITS))
        );
        // 絵文字（サロゲートの対で 2 つ）は、境目にかかったら割らずに落とす
        let pair = format!("{}😀", "a".repeat(TITLE_UNITS - 1));
        assert_eq!(pair.encode_utf16().count(), TITLE_UNITS + 1);
        assert_eq!(
            utf16_truncate(&pair, TITLE_UNITS),
            units(&"a".repeat(TITLE_UNITS - 1))
        );
        // ちょうど入るなら残す
        let fits = format!("{}😀", "a".repeat(TITLE_UNITS - 2));
        assert_eq!(utf16_truncate(&fits, TITLE_UNITS), units(&fits));
        // 切ったあとに、対の片方だけが残っていない
        for text in [pair.as_str(), fits.as_str(), "😀😀😀"] {
            for max in 0..=TITLE_UNITS + 1 {
                let cut = utf16_truncate(text, max);
                assert!(cut.len() <= max);
                assert!(String::from_utf16(&cut).is_ok(), "{text} を {max} で切った");
            }
        }
        // テストの通知の題と本文は、どちらも切らずに入る
        let message = test_message();
        assert_eq!(
            utf16_truncate(&message.title, TITLE_UNITS),
            units(&message.title)
        );
        assert_eq!(
            utf16_truncate(&message.body, BODY_UNITS),
            units(&message.body)
        );
    }

    // AC22-09・10：設定でオンで、窓が手前にないときだけ
    #[test]
    fn notifies_only_when_enabled_and_in_the_background() {
        assert!(should_notify(true, false));
        assert!(!should_notify(true, true));
        assert!(!should_notify(false, false));
        assert!(!should_notify(false, true));
    }

    fn judge(
        label: &str,
        score: Option<&str>,
        time_ms: Option<u64>,
        memory_kib: Option<u64>,
    ) -> crate::submit::Judge {
        crate::submit::Judge {
            waiting: false,
            label: label.to_string(),
            title: None,
            score: score.map(str::to_string),
            time_ms,
            memory_kib,
        }
    }

    #[test]
    fn writes_the_judge_message() {
        assert_eq!(
            judge_message(
                "abc480_c",
                "C - 問題名",
                &judge("AC", Some("300"), Some(123), Some(3600))
            ),
            Message {
                title: "AC：abc480_c".to_string(),
                body: "C - 問題名・300 点・123 ms・3600 KiB".to_string(),
            }
        );
        // 分からない所は書かない
        assert_eq!(
            judge_message("abc480_c", "C - 問題名", &judge("CE", None, None, None)),
            Message {
                title: "CE：abc480_c".to_string(),
                body: "C - 問題名".to_string(),
            }
        );
        assert_eq!(
            judge_message("abc480_c", "", &judge("WA", Some("0"), Some(5), None)).body,
            "0 点・5 ms"
        );
    }

    #[test]
    fn writes_the_start_message() {
        let message = start_message("abc999", "AtCoder Beginner Contest 999");
        assert_eq!(message.title, "AtCoder Beginner Contest 999 が始まりました");
        assert!(message.body.contains("abc999"), "{}", message.body);
        // 名前が分からなければ ID を使う
        assert_eq!(start_message("abc999", "").title, "abc999 が始まりました");
    }

    // Phase 41：予約で作り終えた・作れなかったときの知らせ
    #[test]
    fn writes_the_reserve_messages() {
        let done = reserve_done_message("abc999", 6, 7);
        assert_eq!(done.title, "abc999 の問題を作りました（6 問）");
        assert!(done.body.contains("7 問のうち 6 問"), "{}", done.body);
        let failed = reserve_failed_message("abc999", "偽の理由");
        assert_eq!(failed.title, "abc999 の問題を作れませんでした");
        assert_eq!(failed.body, "偽の理由");
    }

    // AC22-11：開始まで時計だけを見て待つ。60 秒より遅れて気づいたら出さない。見るのをやめたら止まる
    #[test]
    fn waits_for_the_start_by_the_clock() {
        use std::cell::Cell;
        // 1 回の待ちで 1 秒進む時計
        let run = |start: i64, from: i64, step: i64, stop_after: u32| {
            let clock = Cell::new(from);
            let pauses = Cell::new(0u32);
            let outcome = wait_for_start(
                start,
                || clock.get(),
                || {
                    clock.set(clock.get() + step);
                    pauses.set(pauses.get() + 1);
                },
                || pauses.get() < stop_after,
            );
            (outcome, pauses.get())
        };
        assert_eq!(run(100, 97, 1, 99), (StartWait::Started, 3));
        assert_eq!(run(100, 100, 1, 99), (StartWait::Started, 0));
        // PC が眠っていて、61 秒後に気づいた
        assert_eq!(run(100, 90, 71, 99), (StartWait::Late, 1));
        // ちょうど 60 秒後なら出す
        assert_eq!(run(100, 90, 70, 99), (StartWait::Started, 1));
        // 見るのをやめた
        assert_eq!(run(100, 0, 1, 5), (StartWait::Stopped, 5));
        assert_eq!(LATE_SECONDS, 60);
    }

    // 同じコンテストでは 1 回だけ。見始めるたびに前の待ちをやめる
    #[test]
    fn claims_each_contest_once() {
        let watch = StartWatch::default();
        let first = watch.begin();
        assert!(watch.is_current(first));
        let second = watch.begin();
        assert!(!watch.is_current(first));
        assert!(watch.is_current(second));
        assert!(watch.claim("abc999"));
        assert!(!watch.claim("abc999"));
        assert!(watch.claim("abc1000"));
    }

    #[test]
    fn test_message_names_the_app() {
        let message = test_message();
        assert!(message.title.contains("AtCoder Studio"));
        assert!(message.body.contains("判定"));
        assert!(message.body.contains("コンテストの開始"));
    }
}
