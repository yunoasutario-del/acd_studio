// 自分で入力して実行（Phase 45。docs/windows-features-plan.md 29 章・F36）。Windows だけ
//
// VS Code の端末で exe を動かしたときと同じ動きにする。ただし、多めに入力した余りだけは、次の入力に使わずに注意を出す。
// 起動のしかたと、プログラムが入力を待っているかを見る方法は win.rs に置く。
//
// 余りの見分け：プログラムが読みに来て待っているときだけ、1 文字ずつ渡す。送ったものが残っているうちに標準出力に何か出たか、
// 残したまま終わったら、残りを余りとして捨てる。順番が大事で、①終わったか ②待っているか を見てから、③ 出力を全部読む。
// こうすると、待っているプログラムが前に出したものは、必ず ③ で読めている
// （ためていたものをまとめて吐き出したときは、余りと決めない。BULK_OUTPUT・SETTLE）
//
// 入力の中身は、画面に出すために on_event に渡すだけで、ファイルにもアプリのログにも書かない

use std::collections::VecDeque;
use std::fs::File;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

use crate::process::{self, Outcome, Stream};
use crate::win::{self, InputPipe};

// 1 回に送れる大きさ（F36 の 11）
pub const INPUT_LIMIT: usize = 256 * 1024;

// 前に 1 文字渡してから出た量がこれ以上なら、ためていたものをまとめて吐き出したと見て、余りとは決めない。
// C++ の cout は、sync_with_stdio(false) のとき 4096 バイトためるので、プログラムが書いた順と、出力の届く順が合わない
const BULK_OUTPUT: usize = 4000;

// 残りがあるうちに出力が届いたら、次に入力の所に来るか、終わるか、この時間が過ぎるまで、画面に出すのを待って余りかを決める。
// まとめて吐き出すときは、いくつかに分かれて続けて届く（大きい書き込みのあとに、小さい書き込み）ため
const SETTLE: Duration = Duration::from_millis(50);

// 見に行く間。渡している途中は、この間だけ回って待つ（1 文字ごとに眠ると遅い）
const SPIN: Duration = Duration::from_micros(300);
const SHORT_WAIT: Duration = Duration::from_millis(1);
// 何も起きないまま少し経ったら、間を空ける
const QUIET_AFTER: Duration = Duration::from_millis(200);
const LONG_WAIT: Duration = Duration::from_millis(5);

// 画面からの入力の受け口。実行 1 回に 1 つ作り、番号（id）で見分ける（前の実行への入力が、次の実行に入らないように）
pub struct ManualInput {
    pub id: u64,
    state: Mutex<InputState>,
    changed: Condvar,
}

#[derive(Default)]
struct InputState {
    // 受け付けているか（プログラムが動いている間だけ）
    open: bool,
    // 入力の所に来たかを見られるか（足す条件 a）
    can_tell: bool,
    // プログラムが入力の所で待っている
    waiting: bool,
    // 「入力を終える」を押した
    end: bool,
    // 送られて、まだ実行の側が受け取っていないもの
    sent: Vec<u8>,
    // 見分けられないとき：送ったうち、まだプログラムに渡っていない大きさ
    unread: usize,
}

// 送った結果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    Sent,
    // 入力の所に来ていないので、送らなかった（F36 の 8）
    NotWaiting,
}

pub const ENDED: &str = "プログラムは、もう入力を受け取りません";

impl ManualInput {
    pub fn new() -> ManualInput {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        ManualInput {
            id: NEXT.fetch_add(1, Ordering::SeqCst),
            state: Mutex::new(InputState::default()),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, InputState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // 入力を送る。改行は LF にそろえ、終わりに改行がなければ足す
    pub fn send(&self, text: &str) -> Result<Sent, String> {
        if text.len() > INPUT_LIMIT {
            return Err(format!(
                "1 回に送れるのは {} KiB までです。大きい入力は input.txt を使ってください",
                INPUT_LIMIT / 1024
            ));
        }
        let mut bytes = text.replace("\r\n", "\n").replace('\r', "\n").into_bytes();
        if bytes.last() != Some(&b'\n') {
            bytes.push(b'\n');
        }
        let mut state = self.lock();
        if !state.open || state.end {
            return Err(ENDED.to_string());
        }
        if state.can_tell {
            if !state.waiting {
                return Ok(Sent::NotWaiting);
            }
            state.waiting = false;
        } else {
            if state.unread > 0 && state.unread + bytes.len() > INPUT_LIMIT {
                return Err("前に送った入力を、プログラムがまだ読んでいません".to_string());
            }
            state.unread += bytes.len();
        }
        state.sent.extend(bytes);
        drop(state);
        self.changed.notify_all();
        Ok(Sent::Sent)
    }

    // 入力を終える（EOF）。渡している途中なら、渡し終えてから閉じる
    pub fn end(&self) -> Result<(), String> {
        let mut state = self.lock();
        if !state.open {
            return Err(ENDED.to_string());
        }
        state.end = true;
        state.waiting = false;
        drop(state);
        self.changed.notify_all();
        Ok(())
    }

    fn open(&self, can_tell: bool) {
        *self.lock() = InputState {
            open: true,
            can_tell,
            ..InputState::default()
        };
    }

    // これより後に送られたものは、どこにも入らない
    fn close(&self) {
        *self.lock() = InputState::default();
    }

    fn take(&self) -> (Vec<u8>, bool) {
        let mut state = self.lock();
        (std::mem::take(&mut state.sent), state.end)
    }

    // プログラムが待っている印を付ける。新しく付けたら true
    fn mark_waiting(&self) -> bool {
        let mut state = self.lock();
        let first = !state.waiting && state.sent.is_empty() && !state.end;
        state.waiting |= first;
        first
    }

    // 送られるか、time が過ぎるまで待つ
    fn wait_for_change(&self, time: Duration) {
        let state = self.lock();
        if state.sent.is_empty() && !state.end {
            drop(
                self.changed
                    .wait_timeout(state, time)
                    .unwrap_or_else(PoisonError::into_inner),
            );
        }
    }
}

// 受け口を、どの終わり方でも閉じる
struct OpenInput<'a>(&'a ManualInput);

impl Drop for OpenInput<'_> {
    fn drop(&mut self) {
        self.0.close();
    }
}

// 実行中の知らせ。起きた順に届く
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualEvent<'a> {
    // 起動した。can_tell が false なら、余りを見分けられない
    Started { can_tell: bool },
    Output(Stream, &'a [u8]),
    // 送った入力を 1 行渡し始めた（改行つき）
    Input(&'a [u8]),
    // 余り（前後の空白を除いたもの）。使わずに捨てた
    Surplus(&'a [u8]),
    // 入力の所で待っている
    Waiting,
    // 標準入力を閉じた
    InputEnded,
}

#[derive(Debug)]
pub struct ManualResult {
    pub outcome: Outcome,
    // 入力を待った時間を含む
    pub elapsed: Duration,
}

// command を起動し、終わるまで待つ。時間の上限はない。output_limit は、標準出力・標準エラーそれぞれの上限（バイト）
pub fn run(
    command: &Command,
    input: &ManualInput,
    output_limit: usize,
    cancel: &AtomicBool,
    on_event: impl FnMut(ManualEvent),
) -> Result<ManualResult, String> {
    run_with(
        command,
        input,
        output_limit,
        cancel,
        win::can_tell_waiting(),
        on_event,
    )
}

// 標準入力への渡し方
enum Feed {
    // 待っているときだけ、1 文字ずつ渡す
    WhenWaiting(InputPipe),
    // 見分けられない：別のスレッドが、届いた順にそのまま渡す（読まれないと書く処理が止まるので、この loop では書かない）
    Straight(mpsc::Sender<Vec<u8>>),
    Closed,
}

fn feed(mut pipe: InputPipe, can_tell: bool, passed: &Arc<AtomicUsize>) -> Feed {
    if can_tell {
        return Feed::WhenWaiting(pipe);
    }
    let (sender, lines) = mpsc::channel::<Vec<u8>>();
    let passed = passed.clone();
    std::thread::spawn(move || {
        for bytes in lines {
            // プログラムが終わるか止められると、書き込みは失敗して戻る
            if pipe.write(&bytes).is_err() {
                break;
            }
            passed.fetch_add(bytes.len(), Ordering::SeqCst);
        }
    });
    Feed::Straight(sender)
}

// 出力を、上限まで on_event に渡す
struct Output {
    limit: usize,
    received: [usize; 2],
}

impl Output {
    // 上限を超えたら、その出力を返す
    fn pass(
        &mut self,
        stream: Stream,
        bytes: &[u8],
        on_event: &mut impl FnMut(ManualEvent),
    ) -> Option<Outcome> {
        let received = &mut self.received[stream as usize];
        let kept = &bytes[..bytes.len().min(self.limit - *received)];
        *received += kept.len();
        if !kept.is_empty() {
            on_event(ManualEvent::Output(stream, kept));
        }
        (kept.len() < bytes.len()).then_some(Outcome::OutputLimit(stream))
    }

    // プログラムと子孫が全部終わったあとに、残りを読み切る。書く側はもういないので、パイプが閉じるのは待たない
    // （同じときに起動したほかのプロセスが、書く側の写しを受け継いでいると、閉じないことがある）
    fn read_rest(
        &mut self,
        stdout: &mut File,
        stderr: &mut File,
        on_event: &mut impl FnMut(ManualEvent),
    ) -> Option<Outcome> {
        loop {
            let (out, err) = (win::read_available(stdout), win::read_available(stderr));
            if out.is_empty() && err.is_empty() {
                return None;
            }
            let over = self.pass(Stream::Stdout, &out, on_event);
            let over = over.or(self.pass(Stream::Stderr, &err, on_event));
            if over.is_some() {
                return over;
            }
        }
    }
}

// 次に見に行くまで待つ。since は、最後に何かが起きた時刻
fn wait_a_little(since: Instant) {
    let quiet = since.elapsed();
    if quiet < SPIN {
        std::hint::spin_loop();
    } else {
        std::thread::sleep(if quiet < QUIET_AFTER {
            SHORT_WAIT
        } else {
            LONG_WAIT
        });
    }
}

fn run_with(
    command: &Command,
    input: &ManualInput,
    output_limit: usize,
    cancel: &AtomicBool,
    can_tell: bool,
    mut on_event: impl FnMut(ManualEvent),
) -> Result<ManualResult, String> {
    let (mut child, pipe) = win::spawn_like_terminal(command, |_| false)
        .map_err(|error| format!("起動できません：{error}"))?;
    let pid = child.pid as process::Pid;
    let crash_reporters = win::CrashReporterWatch::new(child.pid);
    let passed = Arc::new(AtomicUsize::new(0));
    let mut feed = feed(pipe, can_tell, &passed);
    input.open(can_tell);
    let open_input = OpenInput(input);
    on_event(ManualEvent::Started { can_tell });

    let mut output = Output {
        limit: output_limit,
        received: [0; 2],
    };
    // 送られたもののうち、まだ渡していない分
    let mut queue: VecDeque<u8> = VecDeque::new();
    let mut at_line_start = true;
    // 余りかを決めるまで待たせている出力と、そのうちの標準出力の大きさ、待たせ始めた時刻
    let mut held: Vec<(Stream, Vec<u8>)> = Vec::new();
    let mut held_stdout = 0;
    let mut held_since = Instant::now();
    // 前に 1 文字渡してから、まとめて吐き出した
    let mut bulk = false;
    let mut quiet_since = Instant::now();
    let mut stopped: Option<Outcome> = None;

    while stopped.is_none() {
        // ① 終わったか ② 待っているか ③ 出力（この順を変えない。頭の説明）
        let exited = child.exited();
        let waits = match &feed {
            Feed::WhenWaiting(pipe) => !exited && pipe.reader_waits(),
            _ => false,
        };
        let stdout = win::read_available(&mut child.stdout);
        let stderr = win::read_available(&mut child.stderr);

        // 余り。空白と改行だけの残りは、余りにせずに渡し続ける（足す条件 d）
        let mut moved = !stdout.is_empty() || !stderr.is_empty();
        if held_stdout == 0 && !stdout.is_empty() {
            held_since = Instant::now();
        }
        held_stdout += stdout.len();
        bulk |= held_stdout >= BULK_OUTPUT;
        held.extend([(Stream::Stdout, stdout), (Stream::Stderr, stderr)]);
        let left = queue.iter().any(|byte| !byte.is_ascii_whitespace());
        let wrote = held_stdout > 0 && !bulk;
        let settled = waits || held_since.elapsed() >= SETTLE;
        let cancelled = !exited && cancel.load(Ordering::SeqCst);
        if left && wrote && !exited && !settled && !cancelled {
            if moved {
                quiet_since = Instant::now();
            }
            wait_a_little(quiet_since);
            continue;
        }
        if left && (exited || (wrote && settled && !cancelled)) {
            let rest: Vec<u8> = queue.drain(..).collect();
            at_line_start = true;
            on_event(ManualEvent::Surplus(rest.trim_ascii()));
        }

        for (stream, bytes) in held.drain(..) {
            let over = output.pass(stream, &bytes, &mut on_event);
            stopped = stopped.or(over);
        }
        held_stdout = 0;
        if exited || stopped.is_some() {
            break;
        }
        if cancelled {
            stopped = Some(Outcome::Stopped);
            break;
        }

        // 渡す
        let mut asked = false;
        if queue.is_empty() {
            let (bytes, end) = input.take();
            if !bytes.is_empty() {
                moved = true;
                match &feed {
                    Feed::WhenWaiting(_) => queue.extend(bytes),
                    Feed::Straight(lines) => {
                        on_event(ManualEvent::Input(&bytes));
                        let _ = lines.send(bytes);
                    }
                    Feed::Closed => {}
                }
            }
            if queue.is_empty() {
                if end && !matches!(feed, Feed::Closed) {
                    feed = Feed::Closed;
                    moved = true;
                    on_event(ManualEvent::InputEnded);
                } else if waits {
                    asked = true;
                    if input.mark_waiting() {
                        on_event(ManualEvent::Waiting);
                    }
                }
            }
        }
        if waits
            && let Feed::WhenWaiting(pipe) = &mut feed
            && let Some(byte) = queue.pop_front()
        {
            if at_line_start {
                let mut line = vec![byte];
                if byte != b'\n' {
                    let left = queue.iter().position(|byte| *byte == b'\n');
                    line.extend(queue.iter().take(left.map_or(queue.len(), |at| at + 1)));
                }
                on_event(ManualEvent::Input(&line));
            }
            at_line_start = byte == b'\n';
            // 待っている所に 1 バイト渡すだけなので、止まらない。失敗は、プログラムが終わったとき（次の回で分かる）
            let _ = pipe.write(&[byte]);
            bulk = false;
            moved = true;
        }
        if !can_tell {
            input.lock().unread -= passed.swap(0, Ordering::SeqCst);
        }

        // 次に見に行くまで待つ
        if moved {
            quiet_since = Instant::now();
        } else if asked {
            input.wait_for_change(LONG_WAIT);
        } else {
            wait_a_little(quiet_since);
        }
    }
    drop(open_input);
    drop(feed);
    let exit_at = Instant::now();
    drop(crash_reporters);

    // 残した子孫も含めて止めてから回収し、残りの出力を読み切る（process.rs の run と同じ順）
    process::kill_group(pid);
    let (status, _) = process::reap(pid)?;
    if stopped.is_none() {
        stopped = output.read_rest(&mut child.stdout, &mut child.stderr, &mut on_event);
    }
    Ok(ManualResult {
        outcome: stopped.unwrap_or_else(|| Outcome::Exited(status.code().unwrap_or(-1))),
        elapsed: exit_at - child.started,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!(
                "atcoder-studio-manual-{}-{name}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(std::fs::canonicalize(dir).unwrap())
        }

        fn path(&self, name: &str) -> String {
            self.0.join(name).to_str().unwrap().to_string()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn child(steps: &[&str]) -> Command {
        let mut command = process::command(process::test_child_path());
        command.args(steps);
        command
    }

    // テストが止まらなくなったときに止める上限
    const TEST_LIMIT: Duration = Duration::from_secs(30);

    // command を動かし、入力の所に来るたびに script を 1 つずつ送る（"^Z" は「入力を終える」）。script がなくなったら止める。
    // 起きたことを、起きた順に 1 つの文字列にする：標準出力はそのまま（CR は除く）、{err:標準エラー}、«送った行»、
    // [余り:…]、| は入力の所で止まった印、[EOF]
    fn play_with(command: &Command, script: &[&str], can_tell: bool) -> (String, ManualResult) {
        let input = ManualInput::new();
        let cancel = Arc::new(AtomicBool::new(false));
        let (finished, watch) = mpsc::channel::<()>();
        let limit = cancel.clone();
        let guard = std::thread::spawn(move || {
            let late = watch.recv_timeout(TEST_LIMIT) == Err(mpsc::RecvTimeoutError::Timeout);
            limit.fetch_or(late, Ordering::SeqCst);
            late
        });
        let mut log = Vec::new();
        let mut script = script.iter();
        let result = run_with(
            command,
            &input,
            process::OUTPUT_LIMIT,
            &cancel,
            can_tell,
            |event| match event {
                ManualEvent::Started { can_tell: told } => {
                    assert_eq!(told, can_tell);
                    if !can_tell {
                        // 見分けられないときは、いつ送っても受け取る
                        for line in script.by_ref() {
                            if *line == "^Z" {
                                input.end().unwrap();
                            } else {
                                assert_eq!(input.send(line), Ok(Sent::Sent));
                            }
                        }
                    }
                }
                ManualEvent::Output(Stream::Stdout, bytes) => log.extend(bytes),
                ManualEvent::Output(Stream::Stderr, bytes) => {
                    log.extend([b"{err:", bytes, b"}"].concat())
                }
                ManualEvent::Input(line) => {
                    log.extend(["«".as_bytes(), line, "»".as_bytes()].concat())
                }
                ManualEvent::Surplus(rest) => {
                    log.extend(["[余り:".as_bytes(), rest, b"]"].concat())
                }
                ManualEvent::InputEnded => log.extend(b"[EOF]"),
                ManualEvent::Waiting => {
                    log.push(b'|');
                    match script.next() {
                        Some(&"^Z") => input.end().unwrap(),
                        Some(line) => assert_eq!(input.send(line), Ok(Sent::Sent)),
                        None => cancel.store(true, Ordering::SeqCst),
                    }
                }
            },
        )
        .unwrap();
        drop(finished);
        let log = String::from_utf8(log).unwrap().replace('\r', "");
        assert!(!guard.join().unwrap(), "{TEST_LIMIT:?} で終わらない：{log}");
        (log, result)
    }

    fn play(command: &Command, script: &[&str]) -> String {
        let (log, result) = play_with(command, script, true);
        assert!(
            matches!(result.outcome, Outcome::Exited(0) | Outcome::Stopped),
            "{:?}：{log}",
            result.outcome
        );
        log
    }

    // この機械で、入力の所に来たかを見られる（足す条件 a の、使える側。Windows 11 と、CI の Windows）
    #[test]
    fn can_tell_waiting_on_this_machine() {
        assert!(win::can_tell_waiting());
    }

    // AC45-09〜13：止まって待ち、要る分を受け取ったら自分で進み、最後まで行けば終わる
    #[test]
    fn stops_at_each_input_and_goes_on_by_itself() {
        let log = play(
            &child(&["prompt:n? ", "word", "prompt:m? ", "word", "out:end"]),
            &["5", "7"],
        );
        assert_eq!(log, "n? |«5\n»<5>\nm? |«7\n»<7>\nend\n");
        // 2 つ要る所に 1 つだけ送ると、残りを待つ
        let log = play(&child(&["prompt:a b? ", "skip-word", "word"]), &["3", "4"]);
        assert_eq!(log, "a b? |«3\n»|«4\n»<4>\n");
        // 入力のないプログラムは、待たずに終わる
        assert_eq!(play(&child(&["out:hello"]), &[]), "hello\n");
    }

    // AC45-14・15：余りは次の入力に使わず、出力の前に知らせる。プログラムは止めず、次の所で打ち直せる
    #[test]
    fn throws_away_what_is_left_when_the_program_writes() {
        let log = play(
            &child(&["prompt:n? ", "word", "prompt:m? ", "word"]),
            &["5 3", "7"],
        );
        assert_eq!(log, "n? |«5 3\n»[余り:3]<5>\nm? |«7\n»<7>\n");
        // 終わったときに残っていたものも余り
        let log = play(&child(&["skip-word"]), &["5 3 4"]);
        assert_eq!(log, "|«5 3 4\n»[余り:3 4]");
    }

    // AC45-16・18：出力をはさまずに続けて読む形は余りにしない。複数行をまとめて送っても、同じ決まり
    #[test]
    fn keeps_feeding_while_the_program_reads_on() {
        let steps = ["skip-word", "skip-word", "word", "word"];
        assert_eq!(play(&child(&steps[..3]), &["1 2 3"]), "|«1 2 3\n»<3>\n");
        assert_eq!(
            play(&child(&steps[..3]), &["1\r\n2\r\n3"]),
            "|«1\n»«2\n»«3\n»<3>\n"
        );
        assert_eq!(
            play(&child(&steps), &["1 2\n3\n4 5\n6", "7"]),
            "|«1 2\n»«3\n»[余り:4 5\n6]<3>\n|«7\n»<7>\n"
        );
    }

    // AC45-17：標準エラーの出力では、余りと決めない
    #[test]
    fn does_not_judge_by_standard_error() {
        let log = play(
            &child(&["skip-word", "err:debug", "sleep:100", "word"]),
            &["1 2"],
        );
        assert_eq!(log, "|«1 2\n»{err:debug\n}<2>\n");
    }

    // AC45-34（足す条件 d）：空白と改行だけの残りは余りにしない
    #[test]
    fn does_not_report_blanks() {
        let log = play(&child(&["word", "word"]), &["1   ", "2 \n\n"]);
        assert_eq!(log, "|«1   \n»<1>\n|«2 \n»<2>\n");
    }

    // AC45-23：「入力を終える」で EOF が届く
    #[test]
    fn ends_the_input() {
        let log = play(&child(&["echo-lines", "out:end"]), &["a b", "c", "^Z"]);
        assert_eq!(log, "|«a b\n»a b\n|«c\n»c\n|[EOF]end\n");
    }

    // AC45-20・31（足す条件 a）：見分けられない環境では、注意も断りも出さず、そのまま渡す
    #[test]
    fn passes_everything_on_when_it_cannot_tell() {
        let (log, result) = play_with(
            &child(&["sleep:50", "word", "word", "echo-lines"]),
            &["5 3", "7", "^Z"],
            false,
        );
        assert_eq!(result.outcome, Outcome::Exited(0));
        for part in ["«5 3\n7\n»", "<5>\n<3>\n", "\n7\n"] {
            assert!(log.contains(part), "{log}");
        }
        assert!(!log.contains("余り") && !log.contains('|'), "{log}");
    }

    // AC45-25・36（足す条件 f）：読まないプログラムに大きな入力を送っても、止める操作がすぐ効く
    #[test]
    fn stops_at_once_even_when_nothing_is_read() {
        let big = "1 ".repeat(INPUT_LIMIT / 2);
        for (can_tell, steps) in [(false, vec!["sleep:30000"]), (true, vec!["discard"])] {
            let input = ManualInput::new();
            let cancel = AtomicBool::new(false);
            let mut asked = None;
            let result = run_with(
                &child(&steps),
                &input,
                process::OUTPUT_LIMIT,
                &cancel,
                can_tell,
                |event| {
                    if event == ManualEvent::Waiting
                        || event == (ManualEvent::Started { can_tell: false })
                    {
                        assert_eq!(input.send(&big), Ok(Sent::Sent));
                    }
                    if let ManualEvent::Input(_) = event {
                        asked = Some(Instant::now());
                        cancel.store(true, Ordering::SeqCst);
                    }
                },
            )
            .unwrap();
            assert_eq!(result.outcome, Outcome::Stopped, "{can_tell}");
            // 止める操作から、プロセスが終わって戻るまで
            assert!(asked.unwrap().elapsed() < Duration::from_secs(5));
        }
    }

    // AC45-21・26：入力の所でなければ断る。終わったあとの入力は、どこにも入らない
    #[test]
    fn refuses_input_when_it_is_not_asked_for() {
        let input = ManualInput::new();
        assert_eq!(input.send("1"), Err(ENDED.to_string()));
        let cancel = AtomicBool::new(false);
        let mut answers = Vec::new();
        run_with(
            &child(&["out:busy", "word"]),
            &input,
            process::OUTPUT_LIMIT,
            &cancel,
            true,
            |event| match event {
                ManualEvent::Started { .. } => answers.push(input.send("early")),
                ManualEvent::Waiting => {
                    answers.push(input.send(&"x".repeat(INPUT_LIMIT + 1)));
                    answers.push(input.send("2"));
                    answers.push(input.send("3"));
                }
                _ => {}
            },
        )
        .unwrap();
        assert_eq!(answers[0], Ok(Sent::NotWaiting));
        assert!(answers[1].as_ref().unwrap_err().contains("256 KiB"));
        assert_eq!(answers[2], Ok(Sent::Sent));
        assert_eq!(answers[3], Ok(Sent::NotWaiting));
        assert_eq!(input.send("4"), Err(ENDED.to_string()));
        assert_eq!(input.end(), Err(ENDED.to_string()));
        assert!(input.take().0.is_empty());
        // 番号は実行ごとに違う
        assert_ne!(ManualInput::new().id, input.id);
    }

    // AC45-24：出力の上限では止まる。落ちたときの終了コードも届く
    #[test]
    fn keeps_the_output_limit_and_exit_codes() {
        let run = |steps: &[&str]| {
            let mut received = 0;
            let result = run_with(
                &child(steps),
                &ManualInput::new(),
                100_000,
                &AtomicBool::new(false),
                true,
                |event| {
                    if let ManualEvent::Output(_, bytes) = event {
                        received += bytes.len();
                    }
                },
            )
            .unwrap();
            (result.outcome, received)
        };
        assert_eq!(
            run(&["yes"]),
            (Outcome::OutputLimit(Stream::Stdout), 100_000)
        );
        assert_eq!(
            run(&["yeserr"]),
            (Outcome::OutputLimit(Stream::Stderr), 100_000)
        );
        assert_eq!(
            run(&["bytes:99999", "exit:3"]),
            (Outcome::Exited(3), 99_999)
        );
        let (outcome, _) = run(&["crash:access-violation"]);
        assert_eq!(outcome, Outcome::Exited(0xC000_0005_u32 as i32));
    }

    // 終わったあとにパイプの写しがほかに残っていても、届いている分を読み切って、すぐ戻る（全体のテストの中で、
    // 同時に起動した別のプロセスが写しを受け継いで、起きた）
    #[test]
    fn does_not_wait_for_a_pipe_that_stays_open() {
        use std::io::Write;
        use std::os::windows::io::OwnedHandle;
        let (stdout, mut writer) = std::io::pipe().unwrap();
        let (stderr, _other) = std::io::pipe().unwrap();
        writer.write_all(b"last").unwrap();
        let mut output = Output {
            limit: 100,
            received: [0; 2],
        };
        let (finished, done) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut stdout, mut stderr) = (
                File::from(OwnedHandle::from(stdout)),
                File::from(OwnedHandle::from(stderr)),
            );
            let mut got = Vec::new();
            let over = output.read_rest(&mut stdout, &mut stderr, &mut |event| {
                if let ManualEvent::Output(_, bytes) = event {
                    got.extend_from_slice(bytes);
                }
            });
            let _ = finished.send((over, got));
        });
        let rest = done.recv_timeout(Duration::from_secs(10));
        assert_eq!(rest, Ok((None, b"last".to_vec())));
    }

    // AC45-35（足す条件 e）：引数・作業フォルダ・環境変数が、今の「実行」（process::run）と同じ
    #[test]
    fn starts_the_program_like_the_usual_run() {
        let dir = TempDir::new("same start");
        let describe = |name: &str| {
            let steps = format!("describe:{}", dir.path(name));
            let mut command = child(&[
                &steps,
                "prompt:",
                "prompt:a b",
                r#"prompt:"q" \"#,
                r"prompt:tail\\ \",
                r#"prompt:\\\"x"#,
                "prompt:日本語\t！",
            ]);
            command
                .current_dir(&dir.0)
                .env("ACD_TEST_ADDED", "値 1")
                .env("path", r"C:\somewhere")
                .env_remove("USERNAME");
            crate::toolchain::clear_ide_env(&mut command);
            command
        };
        play(&describe("manual"), &[]);
        let usual = process::run(
            describe("usual"),
            None,
            &process::Limits {
                time: Some(TEST_LIMIT),
                output: process::OUTPUT_LIMIT,
                memory: None,
            },
            &Arc::new(AtomicBool::new(false)),
            |_, _| {},
        )
        .unwrap();
        assert_eq!(usual.outcome, Outcome::Exited(0));
        let read = |name: &str| std::fs::read_to_string(dir.path(name)).unwrap();
        let usual = read("usual");
        // 値は出さない（環境変数には、この機械の中身が入っている）
        assert!(usual.contains("ACD_TEST_ADDED") && !usual.contains("USERNAME\""));
        assert!(
            read("manual") == usual,
            "起動のしかたが、今の「実行」と違う"
        );
    }

    // AC45-37（足す条件 g）：端末と思わせる印は、この実行だけに付く
    #[test]
    fn marks_only_this_kind_of_run_as_a_terminal() {
        let dir = TempDir::new("marks");
        let marks = |name: &str| child(&[&format!("crt-marks:{}", dir.path(name))]);
        play(&marks("manual"), &[]);
        process::run(
            marks("usual"),
            None,
            &process::Limits {
                time: Some(TEST_LIMIT),
                output: process::OUTPUT_LIMIT,
                memory: None,
            },
            &Arc::new(AtomicBool::new(false)),
            |_, _| {},
        )
        .unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.path(name)).unwrap();
        assert_eq!(read("manual"), "31 89 c1 c1");
        assert_eq!(read("usual"), "0");
    }

    // AC45-35（足す条件 e）：起動の途中で失敗したら、止まったままのプロセスを残さない
    #[test]
    fn leaves_nothing_behind_when_the_start_fails() {
        for step in [
            win::JobStep::Create,
            win::JobStep::Assign,
            win::JobStep::Resume,
        ] {
            let dir = TempDir::new(&format!("fail-{step:?}"));
            let mut exe = PathBuf::from(dir.path("child.exe"));
            std::fs::copy(process::test_child_path(), &exe).unwrap();
            exe = std::fs::canonicalize(exe).unwrap();
            let mut command = process::command(&exe);
            command.arg("sleep:30000");
            assert!(win::spawn_like_terminal(&command, |at| at == step).is_err());
            // 動いている（止まったままでも）プロセスの exe は消せない
            let until = Instant::now() + Duration::from_secs(5);
            while let Err(error) = std::fs::remove_file(&exe) {
                assert!(Instant::now() < until, "{step:?}：{error}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        // ないプログラム・絶対パスでないもの・.bat は断る
        for name in [r"C:\no-such-folder\a.exe", "cmd", r"C:\a.bat"] {
            assert!(win::spawn_like_terminal(&Command::new(name), |_| false).is_err());
        }
    }

    // ---- 本物の C++・Python（手元にあるときだけ） ----

    const CPP: &str = r#"
#include <cstdio>
#include <cstdlib>
#include <iostream>
#include <string>
#include <vector>
using namespace std;
int main(int, char **argv) {
    string mode = argv[1];
    int n, m;
    if (mode == "plain" || mode == "main" || mode == "main-endl") {
        if (mode != "plain") { ios::sync_with_stdio(false); cin.tie(nullptr); }
        cout << "n? "; if (mode == "main-endl") cout << endl;
        cin >> n; cout << "got " << n << "\n"; if (mode == "main-endl") cout << flush;
        cout << "m? "; if (mode == "main-endl") cout << endl;
        cin >> m; cout << "sum " << n + m << "\n";
    } else if (mode == "printf") {
        printf("n? "); scanf("%d", &n); printf("m? "); scanf("%d", &m); printf("%d", n + m);
    } else if (mode == "array") {
        cin >> n; vector<int> a(n); int s = 0; for (int &x : a) { cin >> x; s += x; }
        cout << s << endl;
    } else if (mode == "getline") {
        cout << "line? "; string s, t; getline(cin, s); cout << "[" << s << "]\nnext? "; getline(cin, t); cout << "[" << t << "]";
    } else if (mode == "until-eof") {
        int s = 0, x; while (cin >> x) s += x; cout << s;
    } else if (mode == "char") {
        char a, b; cin >> a; cout << a << endl; cin >> b; cout << b << endl;
    } else if (mode == "spill") {
        ios::sync_with_stdio(false); cin.tie(nullptr);
        int width = atoi(argv[2]);
        cin >> n; for (int i = 0; i < n; i++) { cin >> m; cout << m << " " << string(width, '.') << "\n"; }
    }
}
"#;

    #[test]
    fn runs_cpp_like_a_terminal() {
        let Some(compiler) = crate::cpp::local_gpp_for_test() else {
            eprintln!("g++.exe がないので飛ばします");
            return;
        };
        let dir = TempDir::new("cpp");
        std::fs::write(dir.0.join("a.cpp"), CPP).unwrap();
        let built = process::command(&compiler)
            .current_dir(&dir.0)
            .args(["-O1", "a.cpp", "-o", "a.exe"])
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = |mode: &str, script: &[&str]| {
            let mut command =
                crate::run::Program::built_with(dir.0.join("a.exe"), &compiler).command();
            command.args(mode.split(' ')).current_dir(&dir.0);
            play(&command, script)
        };
        assert_eq!(
            run("plain", &["5 3", "4"]),
            "n? |«5 3\n»[余り:3]got 5\nm? |«4\n»sum 9\n"
        );
        assert_eq!(run("printf", &["5", "4"]), "n? |«5\n»m? |«4\n»9");
        assert_eq!(run("array", &["3", "1 2 3"]), "|«3\n»|«1 2 3\n»6\n");
        assert_eq!(run("array", &["3 1 2 3 9"]), "|«3 1 2 3 9\n»[余り:9]6\n");
        assert_eq!(
            run("getline", &["a b c", "d"]),
            "line? |«a b c\n»[a b c]\nnext? |«d\n»[d]"
        );
        assert_eq!(
            run("until-eof", &["1 2", "3", "^Z"]),
            "|«1 2\n»|«3\n»|[EOF]6"
        );
        assert_eq!(run("char", &["ab", "c"]), "|«ab\n»[余り:b]a\n|«c\n»c\n");
        // アプリが作る main.cpp の形。endl があれば見分けられる
        assert_eq!(
            run("main-endl", &["5 3", "4"]),
            "n? \n|«5 3\n»[余り:3]got 5\nm? \n|«4\n»sum 9\n"
        );
        // endl も flush もなければ、端末と同じく見えず、余りは次の入力に使われる（AC45-20）
        assert_eq!(run("main", &["5 3"]), "|«5 3\n»n? got 5\nm? sum 8\n");
        // ためていた出力がまとめて出ても、要る分を捨てない
        let numbers = (1..=300)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        for width in [0, 1, 90, 1000, 5000] {
            let log = run(&format!("spill {width}"), &[&format!("300 {numbers}")]);
            assert!(!log.contains("余り"), "{width}");
            assert!(
                log.ends_with(&format!("300 {}\n", ".".repeat(width))),
                "{width}"
            );
        }
    }

    #[test]
    fn runs_python_like_a_terminal() {
        let source = "a = int(input('n? '))\nprint('got', a)\nb, c = map(int, input('b c? ').split())\nprint(a + b + c)\n";
        let dir = TempDir::new("python");
        std::fs::write(dir.0.join("main.py"), source).unwrap();
        for (kind, interpreter) in crate::python::interpreters_for_test() {
            let mut command = crate::python::program(&interpreter, "main.py", None).command();
            command.current_dir(&dir.0);
            assert_eq!(
                play(&command, &["5", "3 4"]),
                "n? |«5\n»got 5\nb c? |«3 4\n»12\n",
                "{}",
                kind.label()
            );
            // input() は 1 行を丸ごと読むので、多く打った分は余りではなく、プログラムのエラーになる。
            // 2 行をまとめて送ると、2 行目は余り
            assert_eq!(
                play(&command, &["5\n6 7", "3 4"]),
                "n? |«5\n»[余り:6 7]got 5\nb c? |«3 4\n»12\n",
                "{}",
                kind.label()
            );
        }
    }
}
