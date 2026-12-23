// 計算量の見当（Phase 43。docs/windows-features-plan.md 27 章・F33）：
// 生成器に大きさの割合（1/128〜1 の 8 段）を渡して入力を作り、解答を各段 3 回動かして、時間の伸び方と、最大の大きさでの時間を出す
//
// - 計算（使う段・指数・見積もり・打ち切り・知らせの文）は、動かす所（Runner）と分け、偽の時間でテストする
// - 入力も出力も保存しない。テストのフォルダと examples/ には書かない
// - 時間は手元の計測なので、目安

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

use crate::compare::{self, TestSettings};
use crate::language::LangSettings;
use crate::process::{self, Limits, OUTPUT_LIMIT, RUN_TIME_LIMIT};
use crate::random::{self, Helper};
use crate::run::{
    Finish, LogKind, Program, RunEvent, Verdict, info, millis, prepare, send, shown, verdict_of,
};
use crate::toolchain::{self, Target};

// 大きさの割合の分母（小さい段から）
const DENOMINATORS: [u32; 8] = [128, 64, 32, 16, 8, 4, 2, 1];
// 1 つの段で解答を動かす回数
const RUNS: u32 = 3;
// 解答を動かす時間の合計の上限
const TOTAL_LIMIT: Duration = Duration::from_secs(60);
// 伸び方に使う段：起動の時間の何倍以上か・何ミリ秒以上大きいか
const USABLE_TIMES: u64 = 4;
const USABLE_MS: u64 = 50;
// 生成器に渡す seed。どの段も同じにし、測り直しても同じ入力になるように、決まった数にする
const SEED: u64 = 1;

// ---- 結果の形 ----

// 1 つの段（表の 1 行）
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComplexityStep {
    // 割合は 1 / denominator
    pub denominator: u32,
    pub input_bytes: Option<u64>,
    // 終わりまで動いた回数と、その最小・最大の時間・最大のメモリ
    pub runs: u32,
    pub min_ms: Option<u64>,
    pub max_ms: Option<u64>,
    pub memory_kib: Option<u64>,
    // 前の段と同じ入力なので、動かさなかった
    pub same_input: bool,
    // この段で終わったときの理由
    pub end: Option<String>,
}

impl ComplexityStep {
    fn new(denominator: u32) -> Self {
        ComplexityStep {
            denominator,
            input_bytes: None,
            runs: 0,
            min_ms: None,
            max_ms: None,
            memory_kib: None,
            same_input: false,
            end: None,
        }
    }
}

// 並べて見せる制限と、問題の値か（そうでなければ compare.json の値）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownLimits {
    pub time_ms: u64,
    pub time_from_problem: bool,
    pub memory_mib: u64,
    pub memory_from_problem: bool,
}

// まとめ（履歴にも残す）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComplexitySummary {
    // 伸び方の指数と言葉。出せないときは None（理由は note）
    pub exponent: Option<f64>,
    pub word: Option<String>,
    // 伸び方に使った段の分母
    pub used: Vec<u32>,
    // いちばん小さい段の時間（起動の時間とみなす）
    pub startup_ms: Option<u64>,
    // 出せない理由・途中で終わった理由
    pub note: Option<String>,
    // 割合 1 の大きさでの時間。estimated なら伸び方からの見積もり
    pub full_ms: Option<u64>,
    pub estimated: bool,
    // 測れたいちばん大きい段のメモリと、その分母
    pub memory_kib: Option<u64>,
    pub memory_denominator: Option<u32>,
    pub limits: ShownLimits,
    pub interrupted: bool,
}

// ---- 計算（動かす所と分ける） ----

// 生成器を 1 回動かした結果
pub(crate) enum Made {
    Input(Vec<u8>),
    Failed(String),
    Stopped,
}

// 解答を 1 回動かした結果
pub(crate) enum Solved {
    Done { ms: u64, memory_kib: Option<u64> },
    TimedOut,
    Failed(String),
    Stopped,
}

// 動かす所。テストでは偽のものにする
pub(crate) trait Runner {
    fn generate(&mut self, denominator: u32) -> Made;
    fn solve(&mut self, input: &[u8], time: Duration) -> Solved;
    fn report(&mut self, event: RunEvent);
}

// 段の途中で終わったわけ
#[derive(Debug, Clone, PartialEq)]
enum End {
    // 最後の段まで見た
    Finished,
    // 時間がかかりすぎるので打ち切った（その段は at_least_ms より長い）
    Cut { at_least_ms: u64 },
    // 入力を作れなかった
    NotMade,
    // 解答が落ちた・上限を超えた
    Broken,
    Stopped,
}

#[derive(Debug)]
struct Measured {
    steps: Vec<ComplexityStep>,
    end: End,
}

fn ratio(denominator: u32) -> String {
    if denominator == 1 {
        "1".to_string()
    } else {
        format!("1/{denominator}")
    }
}

const REMAKE: &str = "examples/ の生成器を消してから、「…」の「生成器と愚直解を作る」で作り直すと、割合を読む生成器になります（書き足した所は消えるので、要るものは先に写してください）。自分で直すときは、2 つ目の引数の割合（0 より大きく 1 まで）で、個数などの大きさを変えてください";

// 解答を動かす前に、割合で入力が変わるかを見る。Ok(None) は止めたとき。
// 割合 1 の入力を作れないときは、作れたいちばん大きい段と 1/128 を比べる（足す条件 c）
fn check_generator(runner: &mut dyn Runner) -> Result<Option<()>, String> {
    let smallest = DENOMINATORS[0];
    let small = match runner.generate(smallest) {
        Made::Input(bytes) => bytes,
        Made::Failed(message) => {
            return Err(format!(
                "いちばん小さい段（割合 {}）の入力を作れませんでした：{message}",
                ratio(smallest)
            ));
        }
        Made::Stopped => return Ok(None),
    };
    if small.iter().all(u8::is_ascii_whitespace) {
        return Err(
            "生成器が何も出力しませんでした。examples/ の生成器に、入力を作る処理を書き足してください"
                .to_string(),
        );
    }
    let mut reason = String::new();
    for &denominator in DENOMINATORS[1..].iter().rev() {
        match runner.generate(denominator) {
            Made::Input(bytes) if bytes == small => {
                return Err(format!(
                    "割合を変えても、生成器の作る入力が変わりませんでした（割合 {} と {} が同じ）。大きさを変えられないので、解答は動かしていません。{REMAKE}",
                    ratio(smallest),
                    ratio(denominator)
                ));
            }
            Made::Input(_) => return Ok(Some(())),
            Made::Failed(message) => reason = message,
            Made::Stopped => return Ok(None),
        }
    }
    Err(format!(
        "割合 {} の入力しか作れなかったので、大きさを変えて測れません。割合 {} のとき：{reason}",
        ratio(smallest),
        ratio(DENOMINATORS[1])
    ))
}

// 小さい段から順に測る。Err は、解答を動かす前に止めたときの理由
fn measure(runner: &mut dyn Runner) -> Result<Measured, String> {
    let mut steps: Vec<ComplexityStep> = Vec::new();
    if check_generator(runner)?.is_none() {
        return Ok(Measured {
            steps,
            end: End::Stopped,
        });
    }
    let mut spent = Duration::ZERO;
    let mut previous: Vec<u8> = Vec::new();
    for denominator in DENOMINATORS {
        if spent >= TOTAL_LIMIT {
            return Ok(Measured {
                steps,
                end: End::Cut { at_least_ms: 0 },
            });
        }
        let mut step = ComplexityStep::new(denominator);
        let end = measure_step(runner, &mut step, &mut previous, &mut spent);
        runner.report(RunEvent::ComplexityStep { step: step.clone() });
        steps.push(step);
        if let Some(end) = end {
            return Ok(Measured { steps, end });
        }
    }
    Ok(Measured {
        steps,
        end: End::Finished,
    })
}

// 1 つの段を測る。ここで終わるときだけ、わけを返す
fn measure_step(
    runner: &mut dyn Runner,
    step: &mut ComplexityStep,
    previous: &mut Vec<u8>,
    spent: &mut Duration,
) -> Option<End> {
    let denominator = step.denominator;
    runner.report(RunEvent::ComplexityProgress {
        denominator,
        run: 0,
        runs: RUNS,
    });
    let input = match runner.generate(denominator) {
        Made::Input(bytes) => bytes,
        Made::Failed(message) => {
            step.end = Some(format!("入力を作れませんでした：{message}"));
            return Some(End::NotMade);
        }
        Made::Stopped => {
            step.end = Some("止めました".to_string());
            return Some(End::Stopped);
        }
    };
    step.input_bytes = Some(input.len() as u64);
    if input == *previous {
        step.same_input = true;
        return None;
    }
    for run in 1..=RUNS {
        let left = TOTAL_LIMIT.saturating_sub(*spent);
        if left.is_zero() {
            step.end = Some(total_text());
            return Some(End::Cut { at_least_ms: 0 });
        }
        runner.report(RunEvent::ComplexityProgress {
            denominator,
            run,
            runs: RUNS,
        });
        let limit = RUN_TIME_LIMIT.min(left);
        match runner.solve(&input, limit) {
            Solved::Done { ms, memory_kib } => {
                *spent += Duration::from_millis(ms);
                step.runs += 1;
                step.min_ms = Some(step.min_ms.map_or(ms, |min| min.min(ms)));
                step.max_ms = step.max_ms.max(Some(ms));
                step.memory_kib = step.memory_kib.max(memory_kib);
            }
            Solved::TimedOut => {
                *spent += limit;
                step.end = Some(if limit < RUN_TIME_LIMIT {
                    total_text()
                } else {
                    format!("{} 秒を超えたので打ち切りました", RUN_TIME_LIMIT.as_secs())
                });
                return Some(End::Cut {
                    at_least_ms: millis(limit),
                });
            }
            Solved::Failed(message) => {
                step.end = Some(message);
                return Some(End::Broken);
            }
            Solved::Stopped => {
                step.end = Some("止めました".to_string());
                return Some(End::Stopped);
            }
        }
    }
    *previous = input;
    None
}

fn total_text() -> String {
    format!(
        "解答を動かす時間の合計が {} 秒になったので打ち切りました",
        TOTAL_LIMIT.as_secs()
    )
}

// 指数の言葉（足す条件 a の表。左の数を含み、右の数を含まない）
fn growth_word(exponent: f64) -> &'static str {
    match exponent {
        e if e < 0.3 => "大きさでほとんど変わらない",
        e if e < 0.75 => "√N くらい",
        e if e < 1.3 => "N くらい（N log N とは見分けられません）",
        e if e < 1.75 => "N√N くらい",
        e if e < 2.3 => "N² くらい",
        e if e < 2.75 => "N²√N くらい",
        e if e < 3.3 => "N³ くらい",
        _ => "N³ より速い伸び",
    }
}

// log(割合) と log(時間 − 起動の時間) の傾き（最小二乗）。点は 2 つ以上
fn slope(points: &[(u32, u64)]) -> f64 {
    let logs: Vec<(f64, f64)> = points
        .iter()
        .map(|&(denominator, ms)| (-f64::from(denominator).ln(), (ms as f64).ln()))
        .collect();
    let count = logs.len() as f64;
    let mean_x = logs.iter().map(|(x, _)| x).sum::<f64>() / count;
    let mean_y = logs.iter().map(|(_, y)| y).sum::<f64>() / count;
    let covariance: f64 = logs.iter().map(|(x, y)| (x - mean_x) * (y - mean_y)).sum();
    let variance: f64 = logs.iter().map(|(x, _)| (x - mean_x).powi(2)).sum();
    covariance / variance
}

// 測った段から、伸び方・割合 1 の大きさでの時間・知らせを決める
fn summarize(measured: &Measured, limits: ShownLimits) -> ComplexitySummary {
    let timed: Vec<(&ComplexityStep, u64)> = measured
        .steps
        .iter()
        .filter_map(|step| step.min_ms.map(|ms| (step, ms)))
        .collect();
    let startup_ms = timed.first().map(|&(_, ms)| ms);
    let startup = startup_ms.unwrap_or(0);
    // 使う段（分母と、起動の時間を引いた時間）
    let usable: Vec<(u32, u64)> = timed
        .iter()
        .filter(|&&(_, ms)| ms >= USABLE_TIMES * startup && ms - startup >= USABLE_MS)
        .map(|&(step, ms)| (step.denominator, ms - startup))
        .collect();
    let interrupted = measured.end == End::Stopped;
    let exponent = (usable.len() >= 2 && !interrupted).then(|| slope(&usable));

    // 割合 1 の大きさ：最後の段まで見ていて、測れたいちばん大きい段のあとが同じ入力だけなら、その時間
    let largest = timed.last().copied();
    let reached = largest.is_some_and(|(largest, _)| {
        largest.denominator == 1
            || (measured.end == End::Finished
                && measured
                    .steps
                    .iter()
                    .filter(|step| step.denominator < largest.denominator)
                    .all(|step| step.same_input))
    });
    let at_least = match measured.end {
        End::Cut { at_least_ms } => Some(at_least_ms),
        End::NotMade => Some(0),
        _ => None,
    };
    let (full_ms, estimated) = match (largest, exponent, at_least) {
        (Some((_, ms)), _, _) if reached => (Some(ms), false),
        (_, Some(exponent), Some(at_least)) => {
            let (denominator, ms) = usable[usable.len() - 1];
            let grown = ms as f64 * f64::from(denominator).powf(exponent);
            (Some((startup + grown as u64).max(at_least)), true)
        }
        _ => (None, false),
    };

    let mut notes: Vec<String> = Vec::new();
    if interrupted {
        notes.push("途中で止めたので、伸び方は出していません".to_string());
    } else {
        if let Some(step) = measured.steps.last()
            && let Some(end) = &step.end
        {
            notes.push(format!("割合 {} で、{end}", ratio(step.denominator)));
        } else if measured.end != End::Finished {
            notes.push(total_text());
        }
        match usable.len() {
            0 | 1 if reached => notes.push(
                "速すぎて伸び方は分かりません（起動の時間より十分に長い段が足りません）"
                    .to_string(),
            ),
            0 | 1 => notes.push(
                "伸び方も、割合 1 の大きさでの時間も見積もれません（使える段が足りません）"
                    .to_string(),
            ),
            2 => notes.push("使える段が 2 つだけなので、粗い見当です".to_string()),
            _ => {}
        }
    }
    let memory = timed
        .iter()
        .rev()
        .find_map(|(step, _)| step.memory_kib.map(|kib| (kib, step.denominator)));
    ComplexitySummary {
        exponent,
        word: exponent.map(|exponent| growth_word(exponent).to_string()),
        used: usable.iter().map(|&(denominator, _)| denominator).collect(),
        startup_ms,
        note: (!notes.is_empty()).then(|| notes.join("。")),
        full_ms,
        estimated,
        memory_kib: memory.map(|(kib, _)| kib),
        memory_denominator: memory.map(|(_, denominator)| denominator),
        limits,
        interrupted,
    }
}

// 測って、まとめる
pub(crate) fn measure_all(runner: &mut dyn Runner, limits: ShownLimits) -> Finish {
    match measure(runner) {
        Ok(measured) => Finish::Measured(Box::new(summarize(&measured, limits))),
        Err(message) => Finish::Failed { message },
    }
}

// ---- 動かす所 ----

// 生成器の example の名前。決め方はランダムテストと同じ（random::pick_programs。D-143 の 1）で、愚直解は要らない
fn pick_generator(
    extension: &str,
    bins: &[String],
    examples: &[String],
    bin: &str,
) -> Result<String, String> {
    let own = format!("{bin}_gen");
    if examples.contains(&own) {
        return Ok(own);
    }
    if bins.len() == 1 && examples.iter().any(|name| name == "gen") {
        return Ok("gen".to_string());
    }
    Err(format!(
        "計算量を測るには、生成器の example が要ります。「…」の「生成器と愚直解を作る」で作るか、examples/{own}.{extension} を作ってください（バイナリが 1 つなら、examples/gen.{extension} でも使えます）"
    ))
}

struct RealRunner<'a> {
    dir: &'a Path,
    generator: &'a Program,
    solution: &'a Program,
    settings: &'a TestSettings,
    cancel: &'a Arc<AtomicBool>,
    channel: &'a Channel<RunEvent>,
}

impl Runner for RealRunner<'_> {
    fn generate(&mut self, denominator: u32) -> Made {
        let made = random::run_helper(
            "生成器",
            self.generator,
            self.dir,
            SEED,
            Some(1.0 / f64::from(denominator)),
            None,
            self.cancel,
            &mut |event| send(self.channel, event),
        );
        match made {
            Helper::Done(bytes) => Made::Input(bytes),
            Helper::Failed(message) => Made::Failed(message),
            Helper::Stopped => Made::Stopped,
        }
    }

    fn solve(&mut self, input: &[u8], time: Duration) -> Solved {
        let stdin = match random::pipe_input(input) {
            Ok(file) => file,
            Err(message) => return Solved::Failed(message),
        };
        let result = match process::run(
            random::command(self.solution, self.dir),
            Some(stdin),
            &Limits {
                time: Some(time),
                output: OUTPUT_LIMIT,
                memory: Some(self.settings.memory_limit_mib * 1024 * 1024),
            },
            self.cancel,
            |_, _| {},
        ) {
            Ok(result) => result,
            Err(message) => return Solved::Failed(format!("解答を起動できません：{message}")),
        };
        if random::stopped_while_reading(&result, self.cancel) {
            return Solved::Stopped;
        }
        let reason = match verdict_of(&result, None, self.settings) {
            Verdict::Interrupted => return Solved::Stopped,
            Verdict::TimedOut => return Solved::TimedOut,
            Verdict::Accepted | Verdict::WrongAnswer | Verdict::Unjudged | Verdict::NotRun => {
                return Solved::Done {
                    ms: millis(result.elapsed),
                    memory_kib: result.max_rss_bytes.map(|bytes| bytes.div_ceil(1024)),
                };
            }
            Verdict::MemoryLimit => format!(
                "解答のメモリが上限（compare.json の {} MiB）を超えました",
                self.settings.memory_limit_mib
            ),
            Verdict::OutputLimit => format!(
                "解答の出力が上限（{} MiB）を超えました",
                OUTPUT_LIMIT / 1024 / 1024
            ),
            Verdict::OutputIncomplete => "解答の出力の全体を得られませんでした".to_string(),
            Verdict::RuntimeError { outcome } => {
                format!("解答が異常終了しました（{}）", outcome_text(&outcome))
            }
        };
        let stderr = shown(&result.stderr);
        if !stderr.is_empty() {
            self.report(RunEvent::Log {
                kind: LogKind::Stderr,
                text: format!("[解答の標準エラー]\n{stderr}\n"),
            });
        }
        Solved::Failed(reason)
    }

    fn report(&mut self, event: RunEvent) {
        if let RunEvent::ComplexityStep { step } = &event {
            info(self.channel, format!("{}\n", step_text(step)));
        }
        send(self.channel, event);
    }
}

fn outcome_text(outcome: &crate::run::RunOutcome) -> String {
    match outcome {
        crate::run::RunOutcome::Exited { label, .. } => label.clone(),
        crate::run::RunOutcome::Signaled { signal } => format!("シグナル {signal}"),
        _ => "途中で終わりました".to_string(),
    }
}

// 実行ログの 1 行
fn step_text(step: &ComplexityStep) -> String {
    let mut text = format!("割合 {}：", ratio(step.denominator));
    if step.same_input {
        text.push_str("前の段と同じ入力なので、動かしていません");
        return text;
    }
    let mut parts = Vec::new();
    if let (Some(min), Some(max)) = (step.min_ms, step.max_ms) {
        parts.push(format!("最小 {min} ms・最大 {max} ms（{} 回）", step.runs));
    }
    parts.extend(step.end.clone());
    text.push_str(&parts.join("。"));
    text
}

// 計算量を測る。ビルドから始める。dir はパッケージのディレクトリ。
// problem_limits は、問題の時間の制限（ミリ秒）とメモリの制限（MiB）。読めなければ None（compare.json の値を並べる）
pub(crate) fn complexity_target(
    dir: &Path,
    target: &Target,
    langs: &LangSettings,
    problem_limits: (Option<u64>, Option<u64>),
    cancel: &Arc<AtomicBool>,
    channel: &Channel<RunEvent>,
) -> Finish {
    let extension = target.language.extension();
    let prepared = prepare(
        dir,
        target,
        true,
        langs,
        cancel,
        channel,
        |bins, examples| {
            let tests = toolchain::test_dir(dir, bins, &target.bin);
            if let Some(notice) = &tests.notice {
                info(channel, format!("{notice}\n"));
            }
            let generator = pick_generator(extension, bins, examples, &target.bin)
                .map_err(|message| Finish::Failed { message })?;
            // 比べないので、mode が none でもよい（AC43-10）
            let settings = tests
                .dir
                .as_deref()
                .map(compare::read_settings)
                .unwrap_or_else(|| Ok(TestSettings::default()))
                .map_err(|message| Finish::Failed { message })?;
            let examples = vec![generator.clone()];
            Ok(((generator, settings), examples))
        },
    );
    let (prepared, (generator, settings)) = match prepared {
        Ok(prepared) => prepared,
        Err(finish) => return finish,
    };
    let generator_exe = match prepared.example(&generator, "生成器") {
        Ok(path) => path,
        Err(finish) => return finish,
    };
    info(
        channel,
        format!(
            "\n計算量：生成器 examples/{generator}.{extension}（seed {SEED}。2 つ目の引数に大きさの割合を渡します）、割合 1/128〜1 の 8 段を {RUNS} 回ずつ。1 回 {} 秒・合計 {} 秒で打ち切ります\n\n",
            RUN_TIME_LIMIT.as_secs(),
            TOTAL_LIMIT.as_secs()
        ),
    );
    let (time, memory) = problem_limits;
    let limits = ShownLimits {
        time_ms: time.unwrap_or(settings.time_limit_ms),
        time_from_problem: time.is_some(),
        memory_mib: memory.unwrap_or(settings.memory_limit_mib),
        memory_from_problem: memory.is_some(),
    };
    let mut runner = RealRunner {
        dir,
        generator: &generator_exe,
        solution: &prepared.executable,
        settings: &settings,
        cancel,
        channel,
    };
    let finish = measure_all(&mut runner, limits);
    if let Finish::Measured(summary) = &finish {
        let growth = match (summary.exponent, &summary.word) {
            (Some(exponent), Some(word)) => format!("伸び方：指数 {exponent:.2}（{word}）\n"),
            _ => String::new(),
        };
        let note = summary
            .note
            .as_ref()
            .map(|note| format!("{note}。\n"))
            .unwrap_or_default();
        info(channel, format!("\n{growth}{note}"));
    }
    finish
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: ShownLimits = ShownLimits {
        time_ms: 2000,
        time_from_problem: true,
        memory_mib: 1024,
        memory_from_problem: true,
    };

    // 偽の実行。入力は分母を書いた文字、時間は分母から決める
    struct Fake<'a> {
        input: Box<dyn Fn(u32) -> Made + 'a>,
        // 何回目か（1 から）と分母 → 結果。時間の上限を超える時間は TimedOut にする
        solve: Box<dyn FnMut(u32, u32) -> Solved + 'a>,
        solved: Vec<u32>,
        events: Vec<RunEvent>,
    }

    impl<'a> Fake<'a> {
        fn new(solve: impl FnMut(u32, u32) -> Solved + 'a) -> Self {
            Fake {
                input: Box::new(|denominator| Made::Input(denominator.to_string().into_bytes())),
                solve: Box::new(solve),
                solved: Vec::new(),
                events: Vec::new(),
            }
        }

        fn with_input(mut self, input: impl Fn(u32) -> Made + 'a) -> Self {
            self.input = Box::new(input);
            self
        }
    }

    impl Runner for Fake<'_> {
        fn generate(&mut self, denominator: u32) -> Made {
            (self.input)(denominator)
        }

        fn solve(&mut self, input: &[u8], time: Duration) -> Solved {
            let denominator: u32 = std::str::from_utf8(input).unwrap().parse().unwrap();
            self.solved.push(denominator);
            let count = self.solved.iter().filter(|&&d| d == denominator).count() as u32;
            match (self.solve)(count, denominator) {
                Solved::Done { ms, .. } if Duration::from_millis(ms) > time => Solved::TimedOut,
                other => other,
            }
        }

        fn report(&mut self, event: RunEvent) {
            self.events.push(event);
        }
    }

    fn done(ms: u64) -> Solved {
        Solved::Done {
            ms,
            memory_kib: Some(1000),
        }
    }

    fn summary(fake: &mut Fake) -> ComplexitySummary {
        match measure_all(fake, LIMITS) {
            Finish::Measured(summary) => *summary,
            other => panic!("{other:?}"),
        }
    }

    fn failed(fake: &mut Fake) -> String {
        match measure_all(fake, LIMITS) {
            Finish::Failed { message } => message,
            other => panic!("{other:?}"),
        }
    }

    // 起動の時間と、割合 1 での計算の時間から、偽の時間を作る。N の最大は 200000
    fn time_of(cost: fn(f64) -> f64, startup: u64, full: f64, denominator: u32) -> u64 {
        let n = 200_000.0;
        startup + (full * cost(n / f64::from(denominator)) / cost(n)).round() as u64
    }

    type Cost = (&'static str, fn(f64) -> f64, &'static str);

    const COSTS: [Cost; 4] = [
        ("N", |n| n, "N くらい（N log N とは見分けられません）"),
        (
            "N log N",
            |n| n * n.log2(),
            "N くらい（N log N とは見分けられません）",
        ),
        ("N^2", |n| n * n, "N² くらい"),
        ("N^3", |n| n * n * n, "N³ くらい"),
    ];

    // 足す条件 a：起動 0・50・300 ms と、4 つの伸び方。基準は、起動 0 ms の時間から何も引かずに、同じ段で計算した指数。
    // 使える段が 3 つ以上の所は、どれも基準から 0.2 以内。表は --nocapture で出る（CP3 の報告に載せる）
    #[test]
    fn finds_exponents_with_any_startup_time() {
        println!("| 伸び方 | 割合 1 での計算の時間 | 起動 | 使う段 | 基準 | 指数 | 差 |");
        println!("| --- | --- | --- | --- | --- | --- | --- |");
        let mut checked = 0;
        let mut far = Vec::new();
        for (name, cost, word) in COSTS {
            for full in [500.0, 2000.0, 8000.0, 60_000.0, 2_000_000.0] {
                for startup in [0, 50, 300] {
                    let summary =
                        summary(&mut Fake::new(|_, d| done(time_of(cost, startup, full, d))));
                    let row = format!(
                        "| {name} | {full} ms | {startup} ms | {} |",
                        summary.used.len()
                    );
                    let Some(exponent) = summary.exponent else {
                        println!("{row} － | 出さない | － |");
                        continue;
                    };
                    let plain: Vec<(u32, u64)> = summary
                        .used
                        .iter()
                        .map(|&d| (d, time_of(cost, 0, full, d)))
                        .collect();
                    let base = slope(&plain);
                    let gap = exponent - base;
                    println!("{row} {base:.3} | {exponent:.3} | {gap:+.3} |");
                    if summary.used.len() < 3 {
                        continue;
                    }
                    checked += 1;
                    assert_eq!(summary.word.as_deref(), Some(word), "{row} {exponent}");
                    if gap.abs() > 0.2 {
                        far.push(format!("{row} {base} {exponent}"));
                    }
                }
            }
        }
        assert!(far.is_empty(), "{far:?}");
        // 使える段が 3 つ以上になる組み合わせの数。使える段の決め方が変わったら気づけるように、ちょうどを見る
        assert_eq!(checked, 23);
    }

    #[test]
    fn names_exponents_by_range() {
        for (exponent, word) in [
            (-0.1, "大きさでほとんど変わらない"),
            (0.29, "大きさでほとんど変わらない"),
            (0.3, "√N くらい"),
            (0.75, "N くらい（N log N とは見分けられません）"),
            (1.29, "N くらい（N log N とは見分けられません）"),
            (1.3, "N√N くらい"),
            (1.75, "N² くらい"),
            (2.29, "N² くらい"),
            (2.3, "N²√N くらい"),
            (2.75, "N³ くらい"),
            (3.3, "N³ より速い伸び"),
        ] {
            assert_eq!(growth_word(exponent), word, "{exponent}");
        }
    }

    // AC43-01：8 段を 3 回ずつ。最小を使い、最大とメモリの最大も残す
    #[test]
    fn measures_every_step_three_times() {
        let mut fake = Fake::new(|run, d| Solved::Done {
            ms: time_of(|n| n * n, 10, 4000.0, d) + u64::from(run % 3) * 5,
            memory_kib: Some(u64::from(run) * 100 + u64::from(128 / d)),
        });
        let summary = summary(&mut fake);
        let expected: Vec<u32> = DENOMINATORS.iter().flat_map(|&d| [d; 3]).collect();
        assert_eq!(fake.solved, expected);
        let steps: Vec<&ComplexityStep> = fake
            .events
            .iter()
            .filter_map(|event| match event {
                RunEvent::ComplexityStep { step } => Some(step),
                _ => None,
            })
            .collect();
        assert_eq!(steps.len(), 8);
        let last = steps[7];
        assert_eq!((last.denominator, last.runs), (1, 3));
        assert_eq!((last.min_ms, last.max_ms), (Some(4010), Some(4020)));
        assert_eq!(last.memory_kib, Some(300 + 128));
        assert_eq!((summary.full_ms, summary.estimated), (Some(4010), false));
        assert_eq!(
            (summary.memory_kib, summary.memory_denominator),
            (Some(428), Some(1))
        );
        assert_eq!(
            (summary.startup_ms, summary.note.as_deref()),
            (Some(10), None)
        );
        assert_eq!(summary.limits, LIMITS);
        // 進み具合：段ごとに、入力を作る（0）と 1〜3 回目
        let progress: Vec<(u32, u32)> = fake
            .events
            .iter()
            .filter_map(|event| match event {
                RunEvent::ComplexityProgress {
                    denominator, run, ..
                } => Some((*denominator, *run)),
                _ => None,
            })
            .take(5)
            .collect();
        assert_eq!(progress, [(128, 0), (128, 1), (128, 2), (128, 3), (64, 0)]);
    }

    // AC43-05：使える段が足りなければ、数を出さずに理由を出す。2 段なら粗いと付ける
    #[test]
    fn gives_a_reason_when_steps_are_not_enough() {
        let fast = summary(&mut Fake::new(|_, _| done(12)));
        assert_eq!((fast.exponent, fast.word, fast.used.len()), (None, None, 0));
        assert_eq!((fast.full_ms, fast.estimated), (Some(12), false));
        assert!(
            fast.note
                .unwrap()
                .starts_with("速すぎて伸び方は分かりません")
        );

        let rough = summary(&mut Fake::new(|_, d| {
            done(time_of(|n| n * n, 10, 300.0, d))
        }));
        assert_eq!(rough.used, [2, 1]);
        assert!(rough.exponent.is_some());
        assert!(rough.note.unwrap().contains("2 つだけなので、粗い見当です"));

        // 小さい段から時間がかかりすぎる
        let slow = summary(&mut Fake::new(|_, d| {
            done(if d == 128 { 20 } else { 20_000 })
        }));
        assert_eq!((slow.exponent, slow.full_ms), (None, None));
        let note = slow.note.unwrap();
        assert!(
            note.contains("割合 1/64 で、10 秒を超えたので打ち切りました"),
            "{note}"
        );
        assert!(note.contains("見積もれません"), "{note}");
    }

    // AC43-06：かかりすぎる段で打ち切り、上の段は動かさず、割合 1 の時間を見積もる
    #[test]
    fn estimates_the_full_size_after_cutting_off() {
        let mut fake = Fake::new(|_, d| done(time_of(|n| n * n, 10, 60_000.0, d)));
        let summary = summary(&mut fake);
        // 1/2 は 15 秒かかるので、1 回目で打ち切る
        assert_eq!(fake.solved.iter().filter(|&&d| d == 2).count(), 1);
        assert!(!fake.solved.contains(&1));
        assert!(summary.estimated);
        let full = summary.full_ms.unwrap() as f64;
        assert!((full / 60_000.0 - 1.0).abs() < 0.05, "{full}");
        assert!(summary.note.unwrap().contains("割合 1/2 で、10 秒を超えた"));
        // メモリは、測れたいちばん大きい段のもの
        assert_eq!(summary.memory_denominator, Some(4));
    }

    #[test]
    fn never_estimates_below_the_time_already_exceeded() {
        // ほとんど伸びないと見えた所で、急に 10 秒を超えた
        let summary = summary(&mut Fake::new(|_, d| {
            done(match d {
                128 => 10,
                64 => 100,
                32 => 105,
                16 => 110,
                _ => 20_000,
            })
        }));
        assert_eq!((summary.full_ms, summary.estimated), (Some(10_000), true));
    }

    #[test]
    fn stops_at_the_total_time_limit() {
        // 1/8 の 3 回目までで 9 + 27 = 36 秒を超え、次の段の途中で 60 秒になる
        let mut fake = Fake::new(|_, d| {
            done(match d {
                128 => 10,
                64 => 100,
                32 => 1000,
                16 => 3000,
                _ => 9000,
            })
        });
        let summary = summary(&mut fake);
        assert_eq!(fake.solved.last(), Some(&4));
        assert!(!fake.solved.contains(&2));
        let note = summary.note.unwrap();
        assert!(
            note.contains("割合 1/4 で、解答を動かす時間の合計が 60 秒"),
            "{note}"
        );
        assert!(summary.estimated);
        // 打ち切った時間より短い見積もりは出さない
        assert!(summary.full_ms.unwrap() >= 9000);
    }

    // AC43-04：割合で入力が変わらなければ、解答を動かさずに止める
    #[test]
    fn stops_before_running_when_the_generator_ignores_the_ratio() {
        let mut fake = Fake::new(|_, _| done(1)).with_input(|_| Made::Input(b"128".to_vec()));
        let message = failed(&mut fake);
        assert!(fake.solved.is_empty());
        for word in [
            "割合 1/128 と 1 が同じ",
            "生成器と愚直解を作る",
            "書き足した所は消える",
        ] {
            assert!(message.contains(word), "{message}");
        }
        let mut fake = Fake::new(|_, _| done(1)).with_input(|_| Made::Input(b" \r\n".to_vec()));
        assert!(failed(&mut fake).contains("何も出力しませんでした"));
        assert!(fake.solved.is_empty());
    }

    // 足す条件 c：割合 1 を作れなければ、作れたいちばん大きい段と比べる
    #[test]
    fn compares_with_the_largest_input_that_can_be_made() {
        let up_to = |limit: u32, same: bool| {
            move |d: u32| match d {
                d if d < limit => Made::Failed("10 秒の上限を超えました".to_string()),
                _ if same => Made::Input(b"128".to_vec()),
                d => Made::Input(d.to_string().into_bytes()),
            }
        };
        let mut fake = Fake::new(|_, _| done(1)).with_input(up_to(4, true));
        let message = failed(&mut fake);
        assert!(message.contains("割合 1/128 と 1/4 が同じ"), "{message}");

        // 違えば測り、作れない段で終わって見積もる
        let mut fake =
            Fake::new(|_, d| done(time_of(|n| n * n, 10, 8000.0, d))).with_input(up_to(2, false));
        let summary = summary(&mut fake);
        assert_eq!(fake.solved.last(), Some(&2));
        assert!(summary.estimated);
        let note = summary.note.unwrap();
        assert!(
            note.contains("割合 1 で、入力を作れませんでした：10 秒"),
            "{note}"
        );

        // 1/128 しか作れない・1/128 も作れない
        let mut fake = Fake::new(|_, _| done(1)).with_input(up_to(128, false));
        let message = failed(&mut fake);
        assert!(
            message.contains("割合 1/128 の入力しか作れなかった"),
            "{message}"
        );
        assert!(message.contains("10 秒の上限"), "{message}");
        let mut fake = Fake::new(|_, _| done(1)).with_input(up_to(129, false));
        assert!(failed(&mut fake).contains("いちばん小さい段"));
        assert!(fake.solved.is_empty());
    }

    #[test]
    fn skips_steps_with_the_same_input() {
        // 大きさの下限で 1/128〜1/32 が同じ入力になる
        let input = |d: u32| Made::Input(d.min(32).to_string().into_bytes());
        let mut fake = Fake::new(|_, d| done(time_of(|n| n * n, 10, 8000.0, d))).with_input(input);
        let summary = summary(&mut fake);
        assert_eq!(fake.solved.len(), 6 * 3);
        assert_eq!(summary.full_ms, Some(8010));
        let skipped: Vec<u32> = fake
            .events
            .iter()
            .filter_map(|event| match event {
                RunEvent::ComplexityStep { step } if step.same_input => Some(step.denominator),
                _ => None,
            })
            .collect();
        assert_eq!(skipped, [64, 32]);
    }

    // AC43-08・09：止めた・落ちたとき、そこまでの段を残し、段と理由を出す
    #[test]
    fn keeps_steps_when_stopped_or_broken() {
        let mut fake = Fake::new(|_, d| match d {
            2 => Solved::Stopped,
            d => done(time_of(|n| n * n, 10, 8000.0, d)),
        });
        let stopped = summary(&mut fake);
        assert!(stopped.interrupted);
        assert_eq!((stopped.exponent, stopped.full_ms), (None, None));
        let steps = fake
            .events
            .iter()
            .filter(|event| matches!(event, RunEvent::ComplexityStep { .. }))
            .count();
        assert_eq!(steps, 7);

        let mut fake = Fake::new(|_, d| match d {
            1 => Solved::Failed("解答のメモリが上限を超えました".to_string()),
            d => done(time_of(|n| n * n, 10, 8000.0, d)),
        });
        let broken = summary(&mut fake);
        assert!(!broken.interrupted);
        assert_eq!((broken.full_ms, broken.estimated), (None, false));
        assert!(broken.exponent.is_some());
        let note = broken.note.unwrap();
        assert!(
            note.contains("割合 1 で、解答のメモリが上限を超えました"),
            "{note}"
        );

        // 確かめの途中で止めた
        let mut fake = Fake::new(|_, _| done(1)).with_input(|_| Made::Stopped);
        assert!(summary(&mut fake).interrupted);
        assert!(fake.solved.is_empty());
    }

    #[test]
    fn picks_the_generator_without_a_naive_solution() {
        let names =
            |items: &[&str]| -> Vec<String> { items.iter().map(|item| item.to_string()).collect() };
        let one = names(&["solution"]);
        let two = names(&["a", "b"]);
        assert_eq!(
            pick_generator("rs", &one, &names(&["gen", "solution_gen"]), "solution"),
            Ok("solution_gen".to_string())
        );
        assert_eq!(
            pick_generator("rs", &one, &names(&["gen"]), "solution"),
            Ok("gen".to_string())
        );
        let error = pick_generator("cpp", &two, &names(&["gen", "a_naive"]), "a").unwrap_err();
        assert!(error.contains("examples/a_gen.cpp"), "{error}");
    }

    // ---- 本物のプログラム（cargo が要る。時間の値には頼らない） ----

    struct Dir(std::path::PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // フォルダの中のファイルと中身（target を除く）
    fn files(dir: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
        let mut found = Vec::new();
        let mut folders = vec![dir.to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    if path.file_name().is_some_and(|name| name != "target") {
                        folders.push(path);
                    }
                } else if path.file_name().is_some_and(|name| name != "Cargo.lock") {
                    found.push((path.clone(), std::fs::read(path).unwrap()));
                }
            }
        }
        found.sort();
        found
    }

    // AC43-04・10・11：愚直解がなく mode が none でも測れ、フォルダの中は変わらない。割合を読まない生成器では解答を動かさない
    #[test]
    fn measures_real_programs_without_changing_the_folder() {
        let path =
            std::env::temp_dir().join(format!("atcoder-studio-complexity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let ws = Dir(path.canonicalize().unwrap());
        let pkg = ws.0.join("pkg");
        let write = |name: &str, text: &str| {
            let path = pkg.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            "Cargo.toml",
            "[package]\nname = \"pkg\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[[bin]]\nname = \"growth\"\npath = \"src/solution.rs\"\n",
        );
        write(
            "src/solution.rs",
            "fn main() { eprintln!(\"solution ran\"); let s = std::io::read_to_string(std::io::stdin()).unwrap(); let n: u64 = s.trim().parse().unwrap(); if n == 0 { panic!(\"zero\"); } println!(\"{n}\"); }\n",
        );
        write(
            "examples/gen.rs",
            "fn main() { let a: Vec<String> = std::env::args().collect(); assert_eq!(a[1], \"1\"); let r: f64 = a[2].parse().unwrap(); println!(\"{}\", (r * 1280.0).round()); }\n",
        );
        write(
            "test/compare.json",
            "{\"mode\": \"none\", \"memoryLimitMiB\": 512}\n",
        );
        let events = Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
        let sink = events.clone();
        let channel = Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(text) = body {
                sink.lock()
                    .unwrap()
                    .push(serde_json::from_str(&text).unwrap());
            }
            Ok(())
        });
        let target = Target {
            package: "pkg".to_string(),
            // debug.rs のテストが、名前が solution.exe のプロセスを残りとして数えるので、別の名前にする
            bin: "growth".to_string(),
            language: crate::language::Language::Rust,
        };
        let run = || {
            events.lock().unwrap().clear();
            complexity_target(
                &pkg,
                &target,
                &LangSettings::default(),
                (Some(2000), None),
                &Arc::new(AtomicBool::new(false)),
                &channel,
            )
        };
        let steps = || -> Vec<serde_json::Value> {
            let events = events.lock().unwrap();
            let steps = events.iter().filter(|e| e["type"] == "complexityStep");
            steps.map(|e| e["step"].clone()).collect()
        };
        let before = files(&pkg);
        let finish = run();
        let Finish::Measured(summary) = &finish else {
            panic!("{finish:?}\n{:?}", events.lock().unwrap());
        };
        assert_eq!(
            summary.limits,
            ShownLimits {
                time_ms: 2000,
                time_from_problem: true,
                memory_mib: 512,
                memory_from_problem: false,
            }
        );
        assert!(summary.full_ms.is_some() && !summary.estimated);
        let measured = steps();
        assert_eq!(measured.len(), 8);
        assert_eq!(
            (&measured[0]["denominator"], &measured[0]["runs"]),
            (&128.into(), &3.into())
        );
        assert_eq!(measured[0]["inputBytes"], 3);
        assert_eq!(measured[7]["inputBytes"], 5);
        assert_eq!(files(&pkg), before);

        // 解答が落ちる段で止まる（1/4 より大きい段で 0 を渡す）
        write(
            "examples/gen.rs",
            "fn main() { let r: f64 = std::env::args().nth(2).unwrap().parse().unwrap(); println!(\"{}\", if r > 0.25 { 0.0 } else { r * 1280.0 }); }\n",
        );
        let finish = run();
        let Finish::Measured(summary) = &finish else {
            panic!("{finish:?}");
        };
        assert!(
            summary
                .note
                .as_ref()
                .unwrap()
                .contains("割合 1/2 で、解答が異常終了しました")
        );
        assert_eq!(steps().len(), 7);

        // 前の雛形のように、割合を読まない
        write("examples/gen.rs", "fn main() { println!(\"5\"); }\n");
        let before = files(&pkg);
        let finish = run();
        assert!(
            matches!(&finish, Finish::Failed { message } if message.contains("変わりませんでした")),
            "{finish:?}"
        );
        assert!(steps().is_empty());
        assert_eq!(files(&pkg), before);
    }
}
