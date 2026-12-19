// 「コンテストを作る」の予約（Windows 版の Phase 41。独自の機能。docs/windows-features-plan.md 25 章・F30）。
// - 予約は 1 つだけ。アプリの中（メモリ）だけに持ち、ファイルに残さない（AC41-05・06）
// - 開始の 1 秒後まで、時計だけを見て待つ（AtCoder は読まない。AC41-03・07）。PC の時計を使い、AtCoder の時刻とは比べない（決めたこと 3）
// - 開始を過ぎていても、気づいたらすぐ作る（決めたこと 4）
// - 手で作っている途中なら、終わるのを 1 秒ずつ待つ（決めたこと 5）
// - 一覧が読めなければ 5・10・20・40 秒待って読み直す。合わせて 5 回読んでも読めなければやめる（AC41-04・決めたこと 11）
// 時計・1 秒の待ち・一覧を読む関数は外から受け取る（テストでは偽のものを渡し、本当には待たない）
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

// 作り始めるのは開始のこの秒数あと
pub const START_DELAY: i64 = 1;
// 予約できるのは、開始までこの秒数以内（ちょうどは予約できる側。決めたこと 2）
pub const WINDOW_SECONDS: i64 = 24 * 3600;
// 一覧が読めなかったときに、次に読むまで待つ秒数（読み直しは 4 回）
pub const RETRY_WAITS: [u64; 4] = [5, 10, 20, 40];

pub const ONE_ONLY: &str = "予約は 1 つだけです。先に「取り消す」を押してください";

// 予約できるかを、開始の時刻と今の時刻で決める
pub fn check_window(start: i64, now: i64) -> Result<(), String> {
    if now >= start {
        return Err("もう始まっています。「作る」で作ってください".to_string());
    }
    if start - now > WINDOW_SECONDS {
        return Err("予約できるのは開始の 24 時間前からです".to_string());
    }
    Ok(())
}

// 予約の中身。root は予約したときの作業領域（作る先）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    pub generation: u64,
    pub contest: String,
    pub start: i64,
    pub root: PathBuf,
}

// 画面に返す予約（作る先のパスは返さない）
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reservation {
    pub generation: u64,
    pub contest: String,
    pub start: i64,
}

impl From<&Ticket> for Reservation {
    fn from(ticket: &Ticket) -> Self {
        Reservation {
            generation: ticket.generation,
            contest: ticket.contest.clone(),
            start: ticket.start,
        }
    }
}

#[derive(Default)]
struct State {
    generation: u64,
    current: Option<Ticket>,
}

// アプリの中の予約（1 つだけ）
#[derive(Default)]
pub struct ReserveControl(Mutex<State>);

impl ReserveControl {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // 予約する。もう予約があれば断る（置き換えない。決めたこと 5）
    pub fn reserve(&self, contest: &str, start: i64, root: PathBuf) -> Result<Ticket, String> {
        let mut state = self.lock();
        if let Some(current) = &state.current {
            return Err(if current.contest == contest {
                format!("{contest} はもう予約しています")
            } else {
                ONE_ONLY.to_string()
            });
        }
        state.generation += 1;
        let ticket = Ticket {
            generation: state.generation,
            contest: contest.to_string(),
            start,
            root,
        };
        state.current = Some(ticket.clone());
        Ok(ticket)
    }

    // 予約の中身（その予約がまだあるときだけ）
    pub fn ticket(&self, generation: u64) -> Option<Ticket> {
        self.lock()
            .current
            .as_ref()
            .filter(|ticket| ticket.generation == generation)
            .cloned()
    }

    // その予約がまだあるか（取り消したら false）
    pub fn is_current(&self, generation: u64) -> bool {
        self.lock()
            .current
            .as_ref()
            .is_some_and(|ticket| ticket.generation == generation)
    }

    // 取り消す
    pub fn cancel(&self) {
        self.lock().current = None;
    }

    // 作り終えた・やめた（その予約がまだあるときだけ消す）
    pub fn finish(&self, generation: u64) {
        let mut state = self.lock();
        if state
            .current
            .as_ref()
            .is_some_and(|ticket| ticket.generation == generation)
        {
            state.current = None;
        }
    }
}

// 予約の経過（画面のツールバーに出す）。作り始めたあとの問題ごとの経過は ScaffoldEvent で送る
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "type"
)]
pub enum ReserveEvent {
    // 開始の 1 秒後になった。late は、そこから何秒過ぎて気づいたか
    Due {
        late: i64,
    },
    // 手で作っている途中なので、終わるのを待っている
    Busy,
    // attempt 回目（1 から）の一覧を読んでいる
    Listing {
        attempt: usize,
    },
    // 一覧が読めなかったので、wait 秒あとに読み直す（attempt は読み直しの何回目か。1 から of まで）
    Retrying {
        attempt: usize,
        of: usize,
        wait: u64,
        error: String,
    },
}

// 作り始める前の準備の結果
#[derive(Debug)]
pub enum Prepared<G, T> {
    // 作る処理の印（guard と止める印）と一覧がそろった
    Ready {
        guard: G,
        cancel: Arc<AtomicBool>,
        tasks: T,
        late: i64,
    },
    // 取り消した・止めた
    Cancelled,
    // 一覧を読めなかった（理由）
    Failed(String),
}

// 開始の 1 秒後まで待ち、作る処理の番を取り、一覧を（読み直しつきで）読む。
// now は今の時刻（UNIX 時間の秒）、pause は 1 秒の待ち、active はまだ予約があるか、
// try_begin は作る処理の番を取る（手で作っている途中なら None）、list は一覧を 1 回読む。
// 開始の 1 秒後より前は list を呼ばない（AC41-07）
pub fn prepare<G, T>(
    start: i64,
    now: &dyn Fn() -> i64,
    pause: &dyn Fn(),
    active: &dyn Fn() -> bool,
    try_begin: &mut dyn FnMut() -> Option<(G, Arc<AtomicBool>)>,
    list: &mut dyn FnMut() -> Result<T, String>,
    on_progress: &dyn Fn(ReserveEvent),
) -> Prepared<G, T> {
    // 1. 開始の 1 秒後まで、時計だけを見て待つ
    let due = start + START_DELAY;
    let late = loop {
        if !active() {
            return Prepared::Cancelled;
        }
        let time = now();
        if time >= due {
            break time - due;
        }
        pause();
    };
    on_progress(ReserveEvent::Due { late });
    // 2. 作る処理の番を取る（手で作っている途中なら、終わるのを待つ）
    let mut told_busy = false;
    let (guard, cancel) = loop {
        if !active() {
            return Prepared::Cancelled;
        }
        if let Some(begun) = try_begin() {
            break begun;
        }
        if !told_busy {
            on_progress(ReserveEvent::Busy);
            told_busy = true;
        }
        pause();
    };
    let running = || active() && !cancel.load(Ordering::SeqCst);
    // 3. 一覧を読む。読めなければ 5・10・20・40 秒待って読み直す
    let mut attempt = 0;
    loop {
        if !running() {
            return Prepared::Cancelled;
        }
        attempt += 1;
        on_progress(ReserveEvent::Listing { attempt });
        let error = match list() {
            Ok(tasks) => {
                return Prepared::Ready {
                    guard,
                    cancel,
                    tasks,
                    late,
                };
            }
            Err(error) => error,
        };
        let Some(&wait) = RETRY_WAITS.get(attempt - 1) else {
            return Prepared::Failed(failed_message(&error));
        };
        on_progress(ReserveEvent::Retrying {
            attempt,
            of: RETRY_WAITS.len(),
            wait,
            error,
        });
        for _ in 0..wait {
            if !running() {
                return Prepared::Cancelled;
            }
            pause();
        }
    }
}

// 一覧を合わせて何回読んだか（理由の文に使う）
pub fn failed_message(error: &str) -> String {
    format!(
        "問題の一覧を読めませんでした（開始のあと {} 回読みました）：{error}",
        RETRY_WAITS.len() + 1
    )
}

// ---- テストのときだけの偽の開始の時刻（決めたこと 8。debug のビルドだけ） ----

// 偽の予約の決まり：contest の開始を、はじめて聞かれた時刻の start_in 秒あとにし、一覧を初めの list_fails 回だけ偽の失敗にする
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeReserve {
    pub contest: String,
    pub start_in: i64,
    pub list_fails: usize,
}

// 3 つの値から偽の決まりを作る（どれかが読めなければ None。list_fails はなければ 0）
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub fn parse_fake(
    contest: Option<String>,
    start_in: Option<String>,
    list_fails: Option<String>,
) -> Option<FakeReserve> {
    let contest = contest?.trim().to_string();
    if contest.is_empty() {
        return None;
    }
    let start_in = start_in?.trim().parse().ok()?;
    let list_fails = match list_fails {
        Some(text) => text.trim().parse().ok()?,
        None => 0,
    };
    Some(FakeReserve {
        contest,
        start_in,
        list_fails,
    })
}

// 環境の変数を読むのは、この関数だけ（テストでは呼ばない。release のビルドには入らない）
#[cfg(debug_assertions)]
pub fn fake_from_env() -> Option<FakeReserve> {
    parse_fake(
        std::env::var("ACD_FAKE_RESERVE_CONTEST").ok(),
        std::env::var("ACD_FAKE_RESERVE_START_IN").ok(),
        std::env::var("ACD_FAKE_RESERVE_LIST_FAILS").ok(),
    )
}

#[cfg(not(debug_assertions))]
pub fn fake_from_env() -> Option<FakeReserve> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const START: i64 = 1_800_000_000;

    // 偽の時計：pause のたびに 1 秒進む
    struct Clock(Cell<i64>);

    impl Clock {
        fn at(time: i64) -> Self {
            Clock(Cell::new(time))
        }
        fn now(&self) -> i64 {
            self.0.get()
        }
        fn pause(&self) {
            self.0.set(self.0.get() + 1);
        }
    }

    type Outcome = Prepared<&'static str, Vec<&'static str>>;

    // 偽の一覧：初めの fails 回は失敗する。読んだ時刻を覚える
    fn run(
        clock: &Clock,
        fails: usize,
        busy_seconds: i64,
        active: &dyn Fn() -> bool,
        reads: &RefCell<Vec<i64>>,
        events: &RefCell<Vec<ReserveEvent>>,
    ) -> Outcome {
        let free_at = Cell::new(None::<i64>);
        let mut try_begin = || {
            let time = clock.now();
            let start = *free_at.get().get_or_insert(time + busy_seconds);
            free_at.set(Some(start));
            (time >= start).then(|| ("guard", Arc::new(AtomicBool::new(false))))
        };
        let mut list = || {
            reads.borrow_mut().push(clock.now());
            if reads.borrow().len() <= fails {
                Err(format!("偽の失敗 {}", reads.borrow().len()))
            } else {
                Ok(vec!["abc999_a", "abc999_b"])
            }
        };
        prepare(
            START,
            &|| clock.now(),
            &|| clock.pause(),
            active,
            &mut try_begin,
            &mut list,
            &|event| events.borrow_mut().push(event),
        )
    }

    #[test]
    fn decides_the_window_of_a_reservation() {
        assert!(check_window(START, START - 1).is_ok());
        assert!(check_window(START, START - WINDOW_SECONDS).is_ok());
        assert!(check_window(START, START - WINDOW_SECONDS - 1).is_err());
        assert!(check_window(START, START).is_err());
        assert!(check_window(START, START + 100).is_err());
    }

    #[test]
    fn keeps_only_one_reservation() {
        let control = ReserveControl::default();
        let first = control
            .reserve("abc999", START, PathBuf::from("ws"))
            .unwrap();
        assert!(control.is_current(first.generation));
        assert_eq!(
            control.reserve("arc999", START, PathBuf::from("ws")),
            Err(ONE_ONLY.to_string())
        );
        assert!(
            control
                .reserve("abc999", START, PathBuf::from("ws"))
                .unwrap_err()
                .contains("もう予約しています")
        );
        // 断ったあとも、前の予約は残る
        assert_eq!(control.ticket(first.generation), Some(first.clone()));
        control.cancel();
        assert!(!control.is_current(first.generation));
        assert_eq!(control.ticket(first.generation), None);
        let second = control
            .reserve("arc999", START, PathBuf::from("ws"))
            .unwrap();
        assert_ne!(first.generation, second.generation);
        // 古い予約の finish は、今の予約を消さない
        control.finish(first.generation);
        assert!(control.is_current(second.generation));
        control.finish(second.generation);
        assert!(!control.is_current(second.generation));
    }

    #[test]
    fn starts_one_second_after_the_start_without_reading_before() {
        let clock = Clock::at(START - 30);
        let reads = RefCell::new(Vec::new());
        let events = RefCell::new(Vec::new());
        let outcome = run(&clock, 0, 0, &|| true, &reads, &events);
        let Prepared::Ready { tasks, late, .. } = outcome else {
            panic!("作り始めない：{outcome:?}");
        };
        assert_eq!(tasks, vec!["abc999_a", "abc999_b"]);
        assert_eq!(late, 0);
        // 待つ間は読まず、開始の 1 秒後に 1 回だけ読む（AC41-07）
        assert_eq!(*reads.borrow(), vec![START + START_DELAY]);
        assert_eq!(
            *events.borrow(),
            vec![
                ReserveEvent::Due { late: 0 },
                ReserveEvent::Listing { attempt: 1 }
            ]
        );
    }

    #[test]
    fn creates_right_away_when_noticed_late() {
        let clock = Clock::at(START + 12 * 60);
        let reads = RefCell::new(Vec::new());
        let events = RefCell::new(Vec::new());
        let outcome = run(&clock, 0, 0, &|| true, &reads, &events);
        let Prepared::Ready { late, .. } = outcome else {
            panic!("作り始めない：{outcome:?}");
        };
        assert_eq!(late, 12 * 60 - START_DELAY);
        assert_eq!(*reads.borrow(), vec![START + 12 * 60]);
    }

    #[test]
    fn reads_the_list_again_after_5_10_20_40_seconds() {
        let clock = Clock::at(START - 2);
        let reads = RefCell::new(Vec::new());
        let events = RefCell::new(Vec::new());
        let outcome = run(&clock, 3, 0, &|| true, &reads, &events);
        assert!(matches!(outcome, Prepared::Ready { .. }), "{outcome:?}");
        let due = START + START_DELAY;
        assert_eq!(*reads.borrow(), vec![due, due + 5, due + 15, due + 35]);
        let waits: Vec<u64> = events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                ReserveEvent::Retrying { of, wait, .. } => {
                    assert_eq!(*of, 4);
                    Some(*wait)
                }
                _ => None,
            })
            .collect();
        assert_eq!(waits, vec![5, 10, 20]);
    }

    #[test]
    fn gives_up_after_five_reads() {
        let clock = Clock::at(START);
        let reads = RefCell::new(Vec::new());
        let events = RefCell::new(Vec::new());
        let outcome = run(&clock, 99, 0, &|| true, &reads, &events);
        let Prepared::Failed(message) = outcome else {
            panic!("やめない：{outcome:?}");
        };
        let due = START + START_DELAY;
        assert_eq!(
            *reads.borrow(),
            vec![due, due + 5, due + 15, due + 35, due + 75]
        );
        assert!(message.contains("5 回読みました"), "{message}");
        assert!(message.contains("偽の失敗 5"), "{message}");
        let retries: Vec<(usize, u64)> = events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                ReserveEvent::Retrying { attempt, wait, .. } => Some((*attempt, *wait)),
                _ => None,
            })
            .collect();
        assert_eq!(retries, vec![(1, 5), (2, 10), (3, 20), (4, 40)]);
    }

    #[test]
    fn stops_waiting_when_cancelled_without_reading() {
        let clock = Clock::at(START - 100);
        let reads = RefCell::new(Vec::new());
        let events = RefCell::new(Vec::new());
        // 開始の 50 秒前に取り消す
        let active = || clock.now() < START - 50;
        let outcome = run(&clock, 0, 0, &active, &reads, &events);
        assert!(matches!(outcome, Prepared::Cancelled), "{outcome:?}");
        assert!(reads.borrow().is_empty());
        assert!(events.borrow().is_empty());
    }

    #[test]
    fn stops_retrying_when_cancelled() {
        let clock = Clock::at(START);
        let reads = RefCell::new(Vec::new());
        let events = RefCell::new(Vec::new());
        // 2 回目の読み直しの待ちの間に取り消す
        let active = || clock.now() < START + START_DELAY + 10;
        let outcome = run(&clock, 99, 0, &active, &reads, &events);
        assert!(matches!(outcome, Prepared::Cancelled), "{outcome:?}");
        assert_eq!(reads.borrow().len(), 2);
    }

    #[test]
    fn stops_retrying_when_stopped() {
        let clock = Clock::at(START);
        let reads = RefCell::new(Vec::new());
        let cancel = Arc::new(AtomicBool::new(false));
        let mut try_begin = || Some(("guard", cancel.clone()));
        let mut list = || {
            reads.borrow_mut().push(clock.now());
            // 1 回目を読んだあと「止める」が押された
            cancel.store(true, Ordering::SeqCst);
            Err::<Vec<&str>, String>("偽の失敗".to_string())
        };
        let outcome = prepare(
            START,
            &|| clock.now(),
            &|| clock.pause(),
            &|| true,
            &mut try_begin,
            &mut list,
            &|_| {},
        );
        assert!(matches!(outcome, Prepared::Cancelled), "{outcome:?}");
        assert_eq!(reads.borrow().len(), 1);
    }

    #[test]
    fn waits_for_a_running_creation_to_finish() {
        let clock = Clock::at(START);
        let reads = RefCell::new(Vec::new());
        let events = RefCell::new(Vec::new());
        let outcome = run(&clock, 0, 7, &|| true, &reads, &events);
        assert!(matches!(outcome, Prepared::Ready { .. }), "{outcome:?}");
        // 作る処理の番が空いてから読む
        assert_eq!(*reads.borrow(), vec![START + START_DELAY + 7]);
        assert_eq!(
            events
                .borrow()
                .iter()
                .filter(|event| **event == ReserveEvent::Busy)
                .count(),
            1
        );
    }

    #[test]
    fn reads_the_fake_rules_from_values() {
        assert_eq!(
            parse_fake(Some("abc300".into()), Some("90".into()), Some("2".into())),
            Some(FakeReserve {
                contest: "abc300".into(),
                start_in: 90,
                list_fails: 2
            })
        );
        assert_eq!(
            parse_fake(Some(" abc300 ".into()), Some("90000".into()), None),
            Some(FakeReserve {
                contest: "abc300".into(),
                start_in: 90000,
                list_fails: 0
            })
        );
        assert_eq!(parse_fake(None, Some("90".into()), None), None);
        assert_eq!(parse_fake(Some("abc300".into()), None, None), None);
        assert_eq!(
            parse_fake(Some("abc300".into()), Some("x".into()), None),
            None
        );
        assert_eq!(parse_fake(Some("".into()), Some("90".into()), None), None);
    }
}
