// Windows の API の小さな包み（Windows 移植の段階 1。docs/windows-port-plan.md 7 章 C3）
//
// - プロセス：pid でプロセスを開き、終わるのを待つ・終わったかを確かめる・止める。標準ライブラリの Child がハンドルを
//   持っている間は、pid は別のプロセスに再利用されない（推測。未確認）
// - Job：子を Job に入れ、止めるときは子孫ごと止める（段階 2 S3。下の「Job」の節）。使用メモリを読む（S4）
// - ファイル：2 つのパスが同じもの（同じボリュームの同じファイルの番号）か。Unix の dev・ino にあたる。
//   止めた直後のビルドの前に、exe が書けるようになるまで待つ（S3b）
// - 時刻：UNIX 時刻（ミリ秒）を手元の時刻の月・日・時・分にする（Unix の localtime_r にあたる）
// - 開く：ShellExecuteW で URL・フォルダを既定のアプリで開く（段階 3 T2。渡す前の確かめは open.rs）
// - 資格情報マネージャー：CredWriteW・CredReadW・CredDeleteW（段階 3 T5。値は session.rs が扱い、ここでは値を文字にしない）

use std::collections::HashMap;
use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::process::{Child, Command};
use std::sync::{Condvar, LazyLock, Mutex, MutexGuard, Once, PoisonError};
use std::time::{Duration, Instant};

use windows_sys::Wdk::Storage::FileSystem::{
    FILE_PIPE_LOCAL_INFORMATION, FilePipeLocalInformation, NtQueryInformationFile,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, DuplicateHandle, ERROR_NOT_FOUND, ERROR_SUCCESS, FILETIME, GetLastError, HANDLE,
    HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, STILL_ACTIVE, SYSTEMTIME, SetHandleInformation,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Credentials::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
    CredDeleteW, CredFree, CredReadW, CredWriteW,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, GetFileInformationByHandle, OPEN_EXISTING,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetExitCodeProcess, GetProcessTimes, INFINITE, InitializeProcThreadAttributeList, OpenProcess,
    OpenThread, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_ACCESS_RIGHTS, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, PROCESS_VM_READ,
    ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, THREAD_SUSPEND_RESUME, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

// target を既定のアプリで開く（段階 3 T2）。ShellExecuteW の戻り値をそのまま返す（32 以下は失敗。判定は open.rs）。
// プログラムも起動できる関数なので、渡すものは open.rs で確かめる
pub fn shell_open(target: &OsStr) -> isize {
    let verb = wide(Path::new("open"));
    let target = wide(Path::new(target));
    // SAFETY: 終わりに 0 の付いた UTF-16 の文字列を渡す。窓・引数・作業フォルダは指定しない（null）
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as isize
    }
}

// 開いたハンドル。捨てるときに閉じる
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: OpenProcess・CreateFileW が返した、まだ閉じていないハンドルを 1 回だけ閉じる
        unsafe {
            CloseHandle(self.0);
        }
    }
}

// ---- プロセス ----

fn open_process(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<Handle> {
    // SAFETY: 引数は値だけ。失敗すれば null が返る
    let handle = unsafe { OpenProcess(access, 0, pid) };
    (!handle.is_null()).then_some(Handle(handle))
}

fn exit_code(handle: &Handle) -> Option<u32> {
    let mut code = 0u32;
    // SAFETY: 開いたハンドルと、書き込み先の u32 を渡す
    (unsafe { GetExitCodeProcess(handle.0, &mut code) } != 0).then_some(code)
}

// 終わるまで待ち、終了コードを返す。開けない・読めないときは None
pub fn wait_for_exit(pid: u32) -> Option<u32> {
    let handle = open_process(pid, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION)?;
    // SAFETY: 開いたハンドルを渡す
    if unsafe { WaitForSingleObject(handle.0, INFINITE) } != WAIT_OBJECT_0 {
        return None;
    }
    exit_code(&handle)
}

// 終わったか（待たない）。開けないときも、終わったものとして扱う
pub fn has_exited(pid: u32) -> bool {
    match open_process(pid, PROCESS_SYNCHRONIZE) {
        // SAFETY: 開いたハンドルを渡す。0 ミリ秒なので待たない
        Some(handle) => (unsafe { WaitForSingleObject(handle.0, 0) }) == WAIT_OBJECT_0,
        None => true,
    }
}

// まだ動いているか（終了コードが STILL_ACTIVE）
pub fn is_alive(pid: u32) -> bool {
    open_process(pid, PROCESS_QUERY_LIMITED_INFORMATION)
        .and_then(|handle| exit_code(&handle))
        .is_some_and(|code| code == STILL_ACTIVE as u32)
}

// 止める（直接の子だけ。子孫は残る）。終了コードは 1 にする。Job に入れていないプロセス（デバッグの対象など）に使う
pub fn terminate(pid: u32) {
    if let Some(handle) = open_process(pid, PROCESS_TERMINATE) {
        // SAFETY: 開いたハンドルを渡す。すでに終わっていれば失敗するだけ
        unsafe {
            TerminateProcess(handle.0, 1);
        }
    }
}

// ---- Job（段階 2 S3。docs/windows-port-plan.md 9.1 の 1） ----
//
// IDE が起動する子（解答・ビルド・言語サーバーなど。process.rs で process_group(0) を付けたもの）は、CREATE_SUSPENDED で
// 止めたまま起動し、start_in_job で Job に入れてから主スレッドを再開する（子が孫を作る前に Job に入る）。
// Job には KILL_ON_JOB_CLOSE を付けるので、IDE が異常に終わって Job のハンドルが閉じても、子と孫は止まる。
// 子孫は Job から抜けられない（JOB_OBJECT_LIMIT_BREAKAWAY_OK を付けない）。
// Job は pid ごとに覚えておき、kill_job（process.rs の kill_group）で TerminateJobObject し、Job が空になるまで待ってから閉じる
// （止めた直後に exe を上書きできるように。4.7）。Unix の作り（回収する前に必ずグループを止める）と同じく、kill_job は
// 子を回収する前に必ず呼ばれる（run・run_pair・lsp の stop・debug の shutdown）。子が自然に終わっていても、残った孫は
// ここで止まる。2 回目からは何もしない。覚えた pid は release_job（process.rs の reap と、lsp の stop〔段階 2 S13〕）で忘れる。
// debug は reap を通らないので、閉じた印だけが残る（同じ pid が再利用されたら上書きする。段階 6 で扱う）。
// 記録には、起動したときのプロセスのハンドルの写しも持ち、使用メモリ（今の WorkingSet と、終わったあとの最大）はそれで読む
// （pid で開き直すと、pid が使い回されたときに別のプロセスを読むおそれがあるため。段階 2 S4）

// IDE が止めたときの終了コード（9.1 の追加 10）。上位の E は「エラー」と「利用者が定める値」の印で、NTSTATUS と重ならない
pub const KILLED_EXIT_CODE: u32 = 0xE0AC_0001;
// 止めたあと、Job の中のプロセスがすべて終わるのを待つ時間の上限
const JOB_EMPTY_WAIT: Duration = Duration::from_secs(5);

struct Job {
    // Job のハンドル。kill_job で止めて閉じたら None
    job: Option<Handle>,
    // 起動したときのプロセスのハンドルの写し（使用メモリを読む）
    process: Handle,
}

// SAFETY: ハンドルはプロセスの中のどのスレッドからでも使え、閉じられる
unsafe impl Send for Handle {}

static JOBS: LazyLock<Mutex<HashMap<u32, Job>>> = LazyLock::new(Default::default);

fn jobs() -> MutexGuard<'static, HashMap<u32, Job>> {
    JOBS.lock().unwrap_or_else(PoisonError::into_inner)
}

// Job に入れる段階（テストで、それぞれの段階の失敗を起こすのに使う）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JobStep {
    Create,
    Assign,
    Resume,
}

// CREATE_SUSPENDED で起動した子を Job に入れ、主スレッドを再開する。再開し終わった時刻を返す（実行時間はここから数える。
// 段階 2 S5d）。失敗したら子を止めて（止まったまま残さない）エラーにする
pub fn start_in_job(child: &Child) -> Result<Instant, String> {
    start_in_job_with(child, |_| false)
}

// fail が true を返した段階で失敗したことにする（テスト用。本番は常に false）
pub(crate) fn start_in_job_with(
    child: &Child,
    fail: impl Fn(JobStep) -> bool,
) -> Result<Instant, String> {
    start_all_in_jobs_with(&[child], |_, step| fail(step)).map_err(|(_, message)| message)
}

// CREATE_SUSPENDED で起動した子をいくつか（run_pair の解答とジャッジ）、それぞれの Job に入れてから、スレッドの一覧を 1 回だけ
// 取って続けて再開する（段階 2 S5d）。再開し終わった時刻を返す。どれか 1 つでも、Job を作る・入れる・再開するのに失敗したら、
// すべての子を止めて、失敗した子の番号とエラーを返す（再開したあとの子も止める。止まったまま残さない）
pub fn start_all_in_jobs(children: &[&Child]) -> Result<Instant, (usize, String)> {
    start_all_in_jobs_with(children, |_, _| false)
}

// fail が true を返した子の番号と段階で失敗したことにする（テスト用。本番は常に false）
pub(crate) fn start_all_in_jobs_with(
    children: &[&Child],
    fail: impl Fn(usize, JobStep) -> bool,
) -> Result<Instant, (usize, String)> {
    let children: Vec<(HANDLE, u32)> = children
        .iter()
        .map(|child| (child.as_raw_handle() as HANDLE, child.id()))
        .collect();
    start_processes_in_jobs(&children, fail)
}

// 上の本体。children は、まだ開いているプロセスのハンドルと pid（標準ライブラリの Child でない子も入れられるように、
// Phase 45 で分けた。中身は変えていない）
fn start_processes_in_jobs(
    children: &[(HANDLE, u32)],
    fail: impl Fn(usize, JobStep) -> bool,
) -> Result<Instant, (usize, String)> {
    // 作った Job のハンドル。作ったらすぐここに入れ、失敗したときは子を止めたあとで閉じる（途中の失敗で先に閉じると、
    // Job に入れたあとの子が KILL_ON_JOB_CLOSE で止まり、終了コードが 0 になる。S5d のテストで見つけた）
    let mut made: Vec<Handle> = Vec::with_capacity(children.len());
    // それぞれの子のプロセスのハンドルの写し
    let mut copies: Vec<Handle> = Vec::with_capacity(children.len());
    let mut start = || {
        for (index, &(process, _)) in children.iter().enumerate() {
            made.push(create_job(&|step| fail(index, step)).map_err(|message| (index, message))?);
            enter_job(&made[index], process, &|step| fail(index, step))
                .map_err(|message| (index, message))?;
            copies.push(duplicate_process(process).map_err(|message| (index, message))?);
        }
        let pids: Vec<u32> = children.iter().map(|&(_, pid)| pid).collect();
        resume_threads(&pids, &fail)?;
        Ok(Instant::now())
    };
    match start() {
        Ok(at) => {
            let mut jobs = jobs();
            for (&(_, pid), (job, copy)) in children.iter().zip(made.into_iter().zip(copies)) {
                jobs.insert(
                    pid,
                    Job {
                        job: Some(job),
                        process: copy,
                    },
                );
            }
            Ok(at)
        }
        Err(error) => {
            // すべての子を止める。Job を閉じる前に止める（先に Job を閉じると KILL_ON_JOB_CLOSE で止まり、終了コードが 0 に
            // なる）。Job は、このあと made を捨てるときに閉じる（再開したあとに子が作った孫は、そこで止まる）
            for &(process, _) in children {
                // SAFETY: 呼び出し側が持つ、まだ開いているプロセスのハンドルを渡す
                unsafe {
                    TerminateProcess(process, KILLED_EXIT_CODE);
                }
            }
            drop(copies);
            drop(made);
            Err(error)
        }
    }
}

fn last_error(what: &str) -> String {
    format!("{what}（{}）", std::io::Error::last_os_error())
}

// Child が持つプロセスのハンドルの写しを作る（使用メモリを読む権限だけ）。Child のハンドルとは別に閉じる
fn duplicate_process(process: HANDLE) -> Result<Handle, String> {
    let mut copy: HANDLE = std::ptr::null_mut();
    // SAFETY: 自分のプロセスの中で、Child が持つ開いているハンドルの写しを作る。書き込み先を渡す
    let copied = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            process,
            GetCurrentProcess(),
            &mut copy,
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
            0,
            0,
        )
    };
    if copied == 0 {
        return Err(last_error("プロセスのハンドルを写せません"));
    }
    Ok(Handle(copy))
}

// プロセスの使用メモリの数（PROCESS_MEMORY_COUNTERS）。読めなければ None
fn memory_counters(process: &Handle) -> Option<PROCESS_MEMORY_COUNTERS> {
    // SAFETY: PROCESS_MEMORY_COUNTERS はゼロで初期化してよい C の構造体。cb に大きさを入れてから渡す
    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: 開いているプロセスのハンドルと、書き込み先とその大きさを渡す
    (unsafe { K32GetProcessMemoryInfo(process.0, &mut counters, counters.cb) } != 0)
        .then_some(counters)
}

// 動いている子の今の使用メモリ（WorkingSetSize。バイト）。起動したときのハンドルの写しで読む（段階 2 S4）。
// Job に入れていない・読めないなら None
pub fn working_set(pid: u32) -> Option<u64> {
    let jobs = jobs();
    memory_counters(&jobs.get(&pid)?.process).map(|counters| counters.WorkingSetSize as u64)
}

// KILL_ON_JOB_CLOSE と DIE_ON_UNHANDLED_EXCEPTION を付けた Job を作る。
// DIE_ON_UNHANDLED_EXCEPTION（段階 2 S5b）：扱われない例外（アクセス違反・0 除算・スタックあふれなど）で落ちたとき、
// Windows のエラー報告（WER）がプロセスを約 4 秒持ったままにして、サンプルテストで RE ではなく TLE と判定されていた。
// これを付けると、すぐ（約 0.1 秒）終わる。終了コードは例外のコードのまま（測定で確認）。
// __fastfail で終わるもの（0xC0000409。C++ の abort・assert・捕まえない例外、Rust の abort）には効かない（測定で確認）
fn create_job(fail: &impl Fn(JobStep) -> bool) -> Result<Handle, String> {
    // SAFETY: 名前もセキュリティ属性もない Job を作る。失敗すれば null が返る
    let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw.is_null() {
        return Err(last_error("Job を作れません"));
    }
    let job = Handle(raw);
    if fail(JobStep::Create) {
        return Err("Job を作れません（テスト）".to_string());
    }
    // SAFETY: JOBOBJECT_EXTENDED_LIMIT_INFORMATION はゼロで初期化してよい C の構造体
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    // SAFETY: 作った Job と、読む構造体とその大きさを渡す
    let set = unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if set == 0 {
        return Err(last_error("Job を設定できません"));
    }
    Ok(job)
}

// 子を Job に入れる（再開はしない）
fn enter_job(job: &Handle, process: HANDLE, fail: &impl Fn(JobStep) -> bool) -> Result<(), String> {
    // SAFETY: 作った Job と、Child が持つプロセスのハンドルを渡す
    if unsafe { AssignProcessToJobObject(job.0, process) } == 0 {
        return Err(last_error("Job に入れられません"));
    }
    if fail(JobStep::Assign) {
        return Err("Job に入れられません（テスト）".to_string());
    }
    #[cfg(test)]
    std::thread::sleep(RESUME_DELAY.get());
    Ok(())
}

// テスト用（段階 2 S5d）：Job に入れてから再開するまでに、このスレッドで、この時間だけ待つ（Job に入れるのが遅いときにあたる）。
// スレッドごとの値なので、同時に動くほかのテストには効かない。テストのときだけコンパイルする
#[cfg(test)]
thread_local! {
    pub(crate) static RESUME_DELAY: std::cell::Cell<Duration> =
        const { std::cell::Cell::new(Duration::ZERO) };
}

// pids のプロセスのスレッドを、pids の順に再開する。スレッドの一覧は 1 回だけ取る（約 47 ms かかる。S13 の測定）。
// CREATE_SUSPENDED で起動したばかりなので、スレッドはそれぞれ主スレッドの 1 つだけ（推測）。
// 標準ライブラリは起動したあと主スレッドのハンドルを閉じるので、スレッドの一覧から探す。
// 失敗したら、その子の番号とエラーを返す（それより前の子は再開したまま。止めるのは呼ぶ側）
fn resume_threads(
    pids: &[u32],
    fail: &impl Fn(usize, JobStep) -> bool,
) -> Result<(), (usize, String)> {
    // SAFETY: 引数は値だけ。失敗すれば INVALID_HANDLE_VALUE が返る
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err((0, last_error("スレッドの一覧を取れません")));
    }
    let snapshot = Handle(snapshot);
    // それぞれの子のスレッドの id
    let mut threads: Vec<Vec<u32>> = vec![Vec::new(); pids.len()];
    // SAFETY: THREADENTRY32 はゼロで初期化してよい C の構造体。dwSize に大きさを入れてから渡す
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
    // SAFETY: 取った一覧と、書き込み先を渡す
    let mut more = unsafe { Thread32First(snapshot.0, &mut entry) } != 0;
    while more {
        if let Some(index) = pids.iter().position(|pid| *pid == entry.th32OwnerProcessID) {
            threads[index].push(entry.th32ThreadID);
        }
        // SAFETY: 取った一覧と、書き込み先を渡す
        more = unsafe { Thread32Next(snapshot.0, &mut entry) } != 0;
    }
    for (index, ids) in threads.iter().enumerate() {
        if fail(index, JobStep::Resume) {
            return Err((index, "主スレッドを再開できません（テスト）".to_string()));
        }
        if ids.is_empty() {
            return Err((index, "主スレッドが見つかりません".to_string()));
        }
        for id in ids {
            // SAFETY: 引数は値だけ。失敗すれば null が返る
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, *id) };
            if thread.is_null() {
                return Err((index, last_error("主スレッドを開けません")));
            }
            let thread = Handle(thread);
            // SAFETY: 開いたスレッドのハンドルを渡す。失敗すれば u32::MAX が返る
            if unsafe { ResumeThread(thread.0) } == u32::MAX {
                return Err((index, last_error("主スレッドを再開できません")));
            }
        }
    }
    Ok(())
}

// pid の子の Job の中を、すべて止める（直接の子と孫）。Job が空になるまで待ってから閉じる。
// 2 回目からは何もしない。Job に入れていない pid なら、作りの誤りなので debug では止め、release では直接の子だけを止める
pub fn kill_job(pid: u32) {
    let job = {
        let mut jobs = jobs();
        match jobs.get_mut(&pid) {
            Some(entry) => match entry.job.take() {
                Some(job) => job,
                None => return,
            },
            None => {
                drop(jobs);
                debug_assert!(
                    false,
                    "Job に入れていないプロセス（pid {pid}）を止めようとした"
                );
                terminate(pid);
                return;
            }
        }
    };
    // SAFETY: 開いている Job のハンドルを渡す
    unsafe {
        TerminateJobObject(job.0, KILLED_EXIT_CODE);
    }
    wait_until_empty(&job);
}

// Job の中で動いているプロセスが 0 になるまで待つ（最大 JOB_EMPTY_WAIT）。TerminateJobObject は終わるのを待たずに返る（推測）
fn wait_until_empty(job: &Handle) {
    let until = Instant::now() + JOB_EMPTY_WAIT;
    loop {
        // SAFETY: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION はゼロで初期化してよい C の構造体
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: 開いている Job と、書き込み先とその大きさを渡す
        let read = unsafe {
            QueryInformationJobObject(
                job.0,
                JobObjectBasicAccountingInformation,
                (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        if read == 0 || info.ActiveProcesses == 0 || Instant::now() >= until {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

// 回収した子の記録を忘れ、最大使用メモリ（PeakWorkingSetSize。バイト）を返す。終わったあとに、起動したときのハンドルの
// 写しで読む（段階 2 S4）。読めなければ None。kill_job を呼ばずに回収した（作りの誤り）なら、debug では止め、release では
// Job を閉じる（KILL_ON_JOB_CLOSE で残りが止まる）
pub fn release_job(pid: u32) -> Option<u64> {
    let entry = jobs().remove(&pid);
    debug_assert!(
        entry.as_ref().is_some_and(|entry| entry.job.is_none()),
        "kill_job を呼ばずに回収した、または Job に入れていないプロセス（pid {pid}）"
    );
    memory_counters(&entry?.process).map(|counters| counters.PeakWorkingSetSize as u64)
}

// テスト用：pid の Job の記録が残っているか（段階 2 S13）
#[cfg(test)]
pub(crate) fn has_job_record(pid: u32) -> bool {
    jobs().contains_key(&pid)
}

// テスト用：pid の子孫（pid と exe の名前）。プロセスの一覧を 1 回だけ取り、親の pid をたどる（段階 4 T5。
// 本物の言語サーバーを止めたあとに子孫が残らないことを確かめる）。pid の使い回しは考えない
#[cfg(test)]
pub(crate) fn descendants(pid: u32) -> Vec<(u32, String)> {
    let mut all: Vec<(u32, u32, String)> = Vec::new();
    // SAFETY: 引数は値だけ。失敗すれば INVALID_HANDLE_VALUE が返る
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let snapshot = Handle(snapshot);
    // SAFETY: PROCESSENTRY32W はゼロで初期化してよい C の構造体。dwSize に大きさを入れてから渡す
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: 取った一覧と、書き込み先を渡す
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) } != 0;
    while more {
        let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
        all.push((
            entry.th32ProcessID,
            entry.th32ParentProcessID,
            String::from_utf16_lossy(&entry.szExeFile[..len]),
        ));
        // SAFETY: 取った一覧と、書き込み先を渡す
        more = unsafe { Process32NextW(snapshot.0, &mut entry) } != 0;
    }
    let mut found: Vec<(u32, String)> = Vec::new();
    let mut frontier = vec![pid];
    while let Some(parent) = frontier.pop() {
        for (child, child_parent, name) in &all {
            if *child_parent == parent
                && *child != pid
                && !found.iter().any(|(known, _)| known == child)
            {
                found.push((*child, name.clone()));
                frontier.push(*child);
            }
        }
    }
    found
}

// テスト用のジャンクション（段階 4 T2 で lsp.rs のテストに作り、T3 で sources.rs のテストからも使うためにここへ移した）。
// 管理者は要らない（段階 1 で確認済み）。link と target は一時フォルダの中だけ。
// テストが落ちても残らないように、Drop でジャンクションそのものだけを remove_dir で消す（指す先の中身はたどらない）
#[cfg(test)]
pub(crate) struct TestJunction(std::path::PathBuf);

#[cfg(test)]
impl TestJunction {
    pub(crate) fn new(link: &std::path::Path, target: &std::path::Path) -> TestJunction {
        use std::os::windows::process::CommandExt;
        let link = crate::trust::without_verbatim(link);
        let target = crate::trust::without_verbatim(target);
        let _ = std::fs::remove_dir(&link);
        let status = crate::process::command("cmd")
            .raw_arg(format!(
                r#"/C mklink /J "{}" "{}""#,
                link.display(),
                target.display()
            ))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "ジャンクションを作れない");
        TestJunction(link)
    }
}

#[cfg(test)]
impl Drop for TestJunction {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.0);
    }
}

// テスト用：止めずに Job のハンドルを閉じる（IDE が異常に終わったときにあたる）
#[cfg(test)]
pub(crate) fn close_job_without_terminating(pid: u32) {
    let entry = jobs().remove(&pid);
    drop(entry);
}

// ---- 落ちた子のエラー報告を止める（段階 2 S5c。docs/windows-port-plan.md の S5c の行） ----
//
// __fastfail（0xC0000409。Rust の abort、C++ の abort・assert・捕まえない例外）で落ちると、Job の
// DIE_ON_UNHANDLED_EXCEPTION は効かず、Windows のエラー報告（WER）の WerFault.exe が、落ちた子を約 4 秒
// 持ったままにする（サンプルテストで TLE になっていた）。その WerFault.exe は、落ちた子が親で、Job の外にある（測定）。
// 子の終わりを待っている間に、親が直接の子の WerFault.exe を探して止めると、子はすぐ 0xC0000409 のまま終わる（測定で
// 131〜160 ms）。WER のサービス（WerSvc）が起動した WerFault.exe は、親が違うので止めない。
// 子が終わる前に探すので、子の pid はほかのプロセスに使い回されていない。それでも、前に同じ pid を使っていたプロセスの
// 子を止めないように、子より前に作られたものは止めない。
//
// 見張りは IDE 全体で 1 つのスレッド（S5c の直し）。子ごとに一覧を取ると、テストのように子が同時に多いとき、一覧を取る処理
// どうしやプロセスを作る処理が待ち合わせになって遅れた（作り直しありで cargo test 全体を 5 回ずつ：子ごとに探すと 1 回、
// 探さないと 0 回落ちた）。見張る子は CrashReporterWatch で登録・解除する。見張りのスレッドは、最初の登録のときに作られ、
// 登録がある間だけ CRASH_REPORTER_POLL ごとに一覧を 1 回取る。登録がなくなったら、次の登録まで Condvar で眠る
// （スレッドは終わらせない。眠っている間は CPU を使わない）

// 一覧を取る間隔。プロセスの一覧を取るのに中央値 約 8 ms かかる（測定）ので、毎回は探さない
const CRASH_REPORTER_POLL: Duration = Duration::from_millis(100);
// 子が始まって（登録して）からこの時間は探さない。WerFault.exe は早くても約 120 ms で起動する（測定）ので、すぐ終わる子は
// 一度も一覧を取らずに済む
const CRASH_REPORTER_DELAY: Duration = Duration::from_millis(100);

// プロセスの一覧の 1 行
#[derive(Debug, Clone)]
pub(crate) struct ProcessEntry {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    // 作られた時刻（FILETIME の 100 ナノ秒の数）。読めなければ 0
    pub created: u64,
}

// entries のうち、止めてよい WerFault.exe の pid：親が child で、child より前に作られていないもの
pub(crate) fn crash_reporters_of(
    entries: &[ProcessEntry],
    child: u32,
    child_created: u64,
) -> Vec<u32> {
    entries
        .iter()
        .filter(|entry| {
            entry.parent == child
                && entry.name.eq_ignore_ascii_case("WerFault.exe")
                && entry.created >= child_created
        })
        .map(|entry| entry.pid)
        .collect()
}

// プロセスの作られた時刻（FILETIME の 100 ナノ秒の数）。読めなければ None
fn created_time(process: HANDLE) -> Option<u64> {
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: 開いているプロセスのハンドルと、書き込み先を渡す
    let read =
        unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) };
    (read != 0)
        .then(|| (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

// 今のプロセスの一覧のうち、名前が WerFault.exe のもの（作られた時刻つき）
fn crash_reporter_entries() -> Vec<ProcessEntry> {
    let mut entries = Vec::new();
    // SAFETY: 引数は値だけ。失敗すれば INVALID_HANDLE_VALUE が返る
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return entries;
    }
    let snapshot = Handle(snapshot);
    // SAFETY: PROCESSENTRY32W はゼロで初期化してよい C の構造体。dwSize に大きさを入れてから渡す
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: 取った一覧と、書き込み先を渡す
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) } != 0;
    while more {
        let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
        let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
        if name.eq_ignore_ascii_case("WerFault.exe") {
            let created = open_process(entry.th32ProcessID, PROCESS_QUERY_LIMITED_INFORMATION)
                .and_then(|process| created_time(process.0))
                .unwrap_or(0);
            entries.push(ProcessEntry {
                pid: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                name,
                created,
            });
        }
        // SAFETY: 取った一覧と、書き込み先を渡す
        more = unsafe { Process32NextW(snapshot.0, &mut entry) } != 0;
    }
    entries
}

// 見張る子：pid → (登録した時刻, 子の作られた時刻)
type Watched = HashMap<u32, (Instant, u64)>;

// 見張る子の一覧と、登録を見張りのスレッドに知らせる Condvar
static WATCHED: LazyLock<(Mutex<Watched>, Condvar)> =
    LazyLock::new(|| (Mutex::new(HashMap::new()), Condvar::new()));
// 見張りのスレッドを作るのは 1 回だけ
static WATCHER: Once = Once::new();

fn watched() -> MutexGuard<'static, Watched> {
    WATCHED.0.lock().unwrap_or_else(PoisonError::into_inner)
}

// 見張りのスレッド。登録がなければ眠り、登録がある間は CRASH_REPORTER_POLL ごとに、登録から CRASH_REPORTER_DELAY
// たった子について、プロセスの一覧を 1 回だけ取って、親がその子の WerFault.exe を止める
fn watch_crash_reporters() {
    loop {
        {
            let mut children = watched();
            while children.is_empty() {
                children = WATCHED
                    .1
                    .wait(children)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
        std::thread::sleep(CRASH_REPORTER_POLL);
        let due: Vec<(u32, u64)> = watched()
            .iter()
            .filter(|(_, (since, _))| since.elapsed() >= CRASH_REPORTER_DELAY)
            .map(|(pid, (_, created))| (*pid, *created))
            .collect();
        if due.is_empty() {
            continue;
        }
        let entries = crash_reporter_entries();
        for (pid, created) in due {
            for reporter in crash_reporters_of(&entries, pid, created) {
                if let Some(process) = open_process(reporter, PROCESS_TERMINATE) {
                    // SAFETY: 開いたハンドルを渡す。すでに終わっていれば失敗するだけ
                    unsafe {
                        TerminateProcess(process.0, 1);
                    }
                }
            }
        }
    }
}

// 子を見張る間だけ持つもの（process.rs の run・run_pair。時間の上限がある実行〔解答・ジャッジ・生成器・愚直解〕だけ。
// ビルドや構文の確かめは、長く動くうえ IDE が判定するものではないので、見張らない）。作ると登録し、捨てると解除する。
// 子の作られた時刻は、Job の記録のハンドルの写しで読む（Job に入れていない子なら登録しない）
pub struct CrashReporterWatch {
    pid: Option<u32>,
}

impl CrashReporterWatch {
    pub fn new(pid: u32) -> Self {
        let created = {
            let jobs = jobs();
            jobs.get(&pid).and_then(|job| created_time(job.process.0))
        };
        let Some(created) = created else {
            return CrashReporterWatch { pid: None };
        };
        WATCHER.call_once(|| {
            let _ = std::thread::Builder::new()
                .name("crash-reporter-watch".to_string())
                .spawn(watch_crash_reporters);
        });
        watched().insert(pid, (Instant::now(), created));
        WATCHED.1.notify_one();
        CrashReporterWatch { pid: Some(pid) }
    }
}

impl Drop for CrashReporterWatch {
    fn drop(&mut self) {
        if let Some(pid) = self.pid {
            watched().remove(&pid);
        }
    }
}

// ---- 自分で入力して実行（Phase 45。docs/windows-features-plan.md 29 章） ----
//
// 標準入出力はパイプのまま、標準出力と標準エラーだけを、プログラムに端末（文字デバイス）と思わせて起動する。
// C のランタイム（UCRT・msvcrt）は、起動のときに STARTUPINFO の lpReserved2 から、ファイル記述子の印とハンドルを受け取る。
// ここで FDEV を付けると _isatty が真になり、printf や cout が端末と同じように、ためずに出す。この形を使うのは manual.rs だけ
//（今の「実行」・テスト・デバッグは、標準ライブラリの Command のまま。足す条件 g）。
// 標準ライブラリの Command は lpReserved2 を渡せないので、CreateProcessW を直接呼ぶ。引数・環境変数・作業フォルダの作り方は
// 標準ライブラリ（1.98.1 の library/std/src/sys/process/windows.rs・args/windows.rs）と同じにする（足す条件 e）

// パイプの大きさ（標準入力・標準出力・標準エラーとも）
const PIPE_SIZE: u32 = 64 * 1024;

// 標準入力のパイプの、書く側。プログラムが読みに来て待つと、書ける空き（WriteQuotaAvailable）が、読もうとしている大きさだけ
// 減る。空きが減っているのは、渡したものがまだ残っているか、読みに来て待っているかのどちらか。待っているときに 1 バイトだけ
// 渡せば、そのバイトはすぐ読む側へ渡って残らないので、減っていれば待っていると分かる（29.2 で試した）
pub struct InputPipe {
    file: std::fs::File,
    full: u32,
}

impl InputPipe {
    // 書ける空き。読めなければ None
    fn quota(&self) -> Option<u32> {
        // SAFETY: どちらもゼロで初期化してよい C の構造体
        let mut info: FILE_PIPE_LOCAL_INFORMATION = unsafe { std::mem::zeroed() };
        let mut status: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
        // SAFETY: 開いているハンドルと、書き込み先とその大きさを渡す
        let result = unsafe {
            NtQueryInformationFile(
                self.file.as_raw_handle() as HANDLE,
                &mut status,
                (&mut info as *mut FILE_PIPE_LOCAL_INFORMATION).cast(),
                std::mem::size_of::<FILE_PIPE_LOCAL_INFORMATION>() as u32,
                FilePipeLocalInformation,
            )
        };
        (result == 0).then_some(info.WriteQuotaAvailable)
    }

    // プログラムが読みに来て待っているか（1 バイトずつ、待っているときだけ渡してきたときに正しい）
    pub fn reader_waits(&self) -> bool {
        self.quota().is_some_and(|quota| quota < self.full)
    }

    pub fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        std::io::Write::write_all(&mut self.file, bytes)
    }
}

// パイプを作る（読む側・書く側。どちらも子には受け継がれない）
fn pipe() -> Result<(std::fs::File, std::fs::File), String> {
    let (mut read, mut write): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: 書き込み先を渡す。属性は既定（受け継がない）
    if unsafe { CreatePipe(&mut read, &mut write, std::ptr::null(), PIPE_SIZE) } == 0 {
        return Err(last_error("パイプを作れません"));
    }
    // SAFETY: 今作った、ほかに持ち主のないハンドル
    Ok(unsafe {
        (
            std::fs::File::from_raw_handle(read.cast()),
            std::fs::File::from_raw_handle(write.cast()),
        )
    })
}

fn input_pipe() -> Result<(std::fs::File, InputPipe), String> {
    let (read, file) = pipe()?;
    let mut input = InputPipe { file, full: 0 };
    // まだだれも読んでいないので、空きの全部になる。読めないとき（0）は、reader_waits がいつも false になる
    input.full = input.quota().unwrap_or(0);
    Ok((read, input))
}

// 入力の所に来たかを見る方法が、この機械で使えるか。プログラムを動かす前に、アプリの中のパイプで確かめる（足す条件 a）
pub fn can_tell_waiting() -> bool {
    use std::io::Read;
    const LIMIT: Duration = Duration::from_secs(2);
    let Ok((mut read, mut input)) = input_pipe() else {
        return false;
    };
    let full = input.full;
    let mut byte = [0u8; 1];
    // 置いたものの分だけ減り、読むと戻る
    if full == 0
        || input.reader_waits()
        || input.write(b"a").is_err()
        || input.quota() != Some(full - 1)
        || read.read_exact(&mut byte).is_err()
        || input.reader_waits()
    {
        return false;
    }
    // 読みに来て待つと減り、1 バイト渡すと、すぐ渡って戻る
    let (sender, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        let _ = sender.send(read.read(&mut buffer).ok());
    });
    let until = Instant::now() + LIMIT;
    while !input.reader_waits() {
        if Instant::now() > until {
            // 書く側を閉じるので、待っているスレッドは終わる
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    input.write(b"b").is_ok() && !input.reader_waits() && done.recv_timeout(LIMIT) == Ok(Some(1))
}

// 出力のパイプから、今届いている分だけを読む（待たない）。なければ空。プログラムが閉じていても空
pub fn read_available(source: &mut std::fs::File) -> Vec<u8> {
    use std::io::Read;
    let mut available = 0;
    // SAFETY: 開いているハンドルと、書き込み先を渡す。中身は読み出さない
    let peeked = unsafe {
        PeekNamedPipe(
            source.as_raw_handle() as HANDLE,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut available,
            std::ptr::null_mut(),
        )
    };
    if peeked == 0 || available == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0; available as usize];
    let read = source.read(&mut buffer).unwrap_or(0);
    buffer.truncate(read);
    buffer
}

// 起動した子。pid は、process を持っている間は使い回されない
pub struct TerminalChild {
    process: OwnedHandle,
    pub pid: u32,
    pub started: Instant,
    pub stdout: std::fs::File,
    pub stderr: std::fs::File,
}

impl TerminalChild {
    pub fn exited(&self) -> bool {
        // SAFETY: 開いているプロセスのハンドルを渡す
        unsafe { WaitForSingleObject(self.process.as_raw_handle() as HANDLE, 0) == WAIT_OBJECT_0 }
    }
}

// 引数 1 つを、標準ライブラリと同じ決まりで足す
fn push_argument(line: &mut Vec<u16>, argument: &OsStr) {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let bytes = argument.as_encoded_bytes();
    let quoted = bytes.is_empty() || bytes.iter().any(|byte| matches!(byte, b' ' | b'\t'));
    if quoted {
        line.push(QUOTE);
    }
    let mut backslashes = 0;
    for unit in argument.encode_wide() {
        if unit == BACKSLASH {
            backslashes += 1;
        } else {
            if unit == QUOTE {
                line.extend(std::iter::repeat_n(BACKSLASH, backslashes + 1));
            }
            backslashes = 0;
        }
        line.push(unit);
    }
    if quoted {
        line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
        line.push(QUOTE);
    }
}

// 命令の行（終わりに 0 を付ける）。プログラムの名前は、いつも " で囲む
fn command_line(command: &Command) -> Vec<u16> {
    let mut line = vec![b'"' as u16];
    line.extend(command.get_program().encode_wide());
    line.push(b'"' as u16);
    for argument in command.get_args() {
        line.push(b' ' as u16);
        push_argument(&mut line, argument);
    }
    line.push(0);
    line
}

// 環境変数の一覧（名前=値 を 0 で区切り、終わりにもう 1 つ 0）。親から受け継いだものに、command の変更を重ねる
// （名前の大文字と小文字は区別しない）
fn environment_block(command: &Command) -> Vec<u16> {
    let upper = |name: &OsStr| name.to_string_lossy().to_uppercase();
    let mut variables: std::collections::BTreeMap<String, (OsString, OsString)> =
        std::env::vars_os()
            .map(|(name, value)| (upper(&name), (name, value)))
            .collect();
    for (name, value) in command.get_envs() {
        let key = upper(name);
        match value {
            Some(value) => {
                // 名前の書き方は、もうあるものを残す（標準ライブラリと同じ）
                variables
                    .entry(key)
                    .or_insert_with(|| (name.to_os_string(), OsString::new()))
                    .1 = value.to_os_string();
            }
            None => {
                variables.remove(&key);
            }
        }
    }
    let mut block = Vec::new();
    for (name, value) in variables.into_values() {
        block.extend(name.encode_wide());
        block.push(b'=' as u16);
        block.extend(value.encode_wide());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

// 作業フォルダ。\\?\ の形は作業フォルダに使えないので外す（標準ライブラリと同じ）
fn working_folder(path: &Path) -> Vec<u16> {
    let text = path.as_os_str().to_string_lossy();
    let plain = match text.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => OsString::from(format!(r"\\{share}")),
            None => OsString::from(rest),
        },
        None => path.as_os_str().to_os_string(),
    };
    plain.encode_wide().chain([0]).collect()
}

// 子に渡すハンドルだけを受け継がせるための一覧（同じときに起動したほかの子のパイプを、この子が持たないように）
struct HandleList {
    // usize の並びにして、ハンドルと同じ区切りにそろえる
    buffer: Vec<usize>,
    _handles: Box<[HANDLE; 3]>,
}

impl HandleList {
    fn new(handles: [HANDLE; 3]) -> Result<HandleList, String> {
        let handles = Box::new(handles);
        let mut size = 0;
        // SAFETY: 要る大きさを聞くだけ（失敗が返るが、size に入る）
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size) };
        let mut buffer = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
        // SAFETY: 聞いた大きさ以上の場所を渡す
        if unsafe { InitializeProcThreadAttributeList(buffer.as_mut_ptr().cast(), 1, 0, &mut size) }
            == 0
        {
            return Err(last_error("渡すハンドルの一覧を作れません"));
        }
        let mut list = HandleList {
            buffer,
            _handles: handles,
        };
        // SAFETY: 作った一覧に、list と一緒に生きるハンドルの並びを入れる
        if unsafe {
            UpdateProcThreadAttribute(
                list.buffer.as_mut_ptr().cast(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                list._handles.as_ptr().cast(),
                std::mem::size_of_val(&*list._handles),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        } == 0
        {
            return Err(last_error("渡すハンドルの一覧を作れません"));
        }
        Ok(list)
    }
}

impl Drop for HandleList {
    fn drop(&mut self) {
        // SAFETY: 作り終えた一覧を 1 回だけ片付ける
        unsafe { DeleteProcThreadAttributeList(self.buffer.as_mut_ptr().cast()) };
    }
}

// command を、標準出力と標準エラーを端末と思わせて起動する（子と、標準入力の書く側を返す）。止めたまま起動し、Job に入れてから動かす（process.rs の run と同じ）。
// どの段階で失敗しても、止まったままのプロセスを残さない。終わったら、process.rs の kill_group と reap で片付ける。
// fail が true を返した段階で失敗したことにする（テスト用。本番は常に false）
pub fn spawn_like_terminal(
    command: &Command,
    fail: impl Fn(JobStep) -> bool,
) -> Result<(TerminalChild, InputPipe), String> {
    const FOPEN: u8 = 0x01;
    const FPIPE: u8 = 0x08;
    const FDEV: u8 = 0x40;
    const FTEXT: u8 = 0x80;
    let program = Path::new(command.get_program());
    // 標準ライブラリは、絶対パスでなければ PATH を探し、.bat なら cmd.exe で動かす。この関数はどちらもしない
    if !program.is_absolute() {
        return Err("プログラムの場所が絶対パスではありません".to_string());
    }
    if program.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("bat") || extension.eq_ignore_ascii_case("cmd")
    }) {
        return Err(".bat・.cmd は「自分で入力して実行」では動かせません".to_string());
    }
    let (child_in, stdin) = input_pipe()?;
    let (stdout, child_out) = pipe()?;
    let (stderr, child_err) = pipe()?;
    let ends = [&child_in, &child_out, &child_err].map(|file| file.as_raw_handle() as HANDLE);
    // 数（4 バイト）・印（1 つ 1 バイト）・ハンドル（1 つ 8 バイト）の順に、すき間なく並べる
    let mut reserved: Vec<u8> = 3u32.to_ne_bytes().to_vec();
    reserved.extend([
        FOPEN | FPIPE | FTEXT,
        FOPEN | FDEV | FTEXT,
        FOPEN | FDEV | FTEXT,
    ]);
    for end in ends {
        reserved.extend((end as usize).to_ne_bytes());
    }

    let application = wide(program);
    let mut line = command_line(command);
    let environment = environment_block(command);
    let folder = command.get_current_dir().map(working_folder);
    let mut list = HandleList::new(ends)?;
    // SAFETY: どちらもゼロで初期化してよい C の構造体
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    let mut made: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = ends[0];
    startup.StartupInfo.hStdOutput = ends[1];
    startup.StartupInfo.hStdError = ends[2];
    startup.StartupInfo.cbReserved2 = reserved.len() as u16;
    startup.StartupInfo.lpReserved2 = reserved.as_mut_ptr();
    startup.lpAttributeList = list.buffer.as_mut_ptr().cast();
    for end in ends {
        // SAFETY: 開いているハンドルを渡す。起動のあと、子の側はすぐ閉じる
        if unsafe { SetHandleInformation(end, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
            return Err(last_error("パイプを子に渡せません"));
        }
    }
    // SAFETY: 文字列はどれも 0 で終わり、渡したものは呼び出しの間ずっと生きている
    let created = unsafe {
        CreateProcessW(
            application.as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            CREATE_SUSPENDED
                | CREATE_NO_WINDOW
                | CREATE_UNICODE_ENVIRONMENT
                | EXTENDED_STARTUPINFO_PRESENT,
            environment.as_ptr().cast(),
            folder
                .as_ref()
                .map_or(std::ptr::null(), |folder| folder.as_ptr()),
            (&startup as *const STARTUPINFOEXW).cast(),
            &mut made,
        )
    };
    if created == 0 {
        return Err(last_error("CreateProcessW に失敗しました"));
    }
    // SAFETY: 起動が返した、ほかに持ち主のないハンドル
    let process = unsafe {
        drop(OwnedHandle::from_raw_handle(made.hThread.cast()));
        OwnedHandle::from_raw_handle(made.hProcess.cast())
    };
    drop((child_in, child_out, child_err));
    // 失敗したら、start_processes_in_jobs が子を止める
    let started =
        start_processes_in_jobs(&[(made.hProcess, made.dwProcessId)], |_, step| fail(step))
            .map_err(|(_, message)| message)?;
    Ok((
        TerminalChild {
            process,
            pid: made.dwProcessId,
            started,
            stdout,
            stderr,
        },
        stdin,
    ))
}

// ---- 書けるようになるまで待つ（段階 2 S3b。docs/windows-port-plan.md 4.7） ----
//
// 止めた直後の前の実行の exe は、Job が空になり、直接の子の終わりを待ったあとでも、10〜40 ms ほど書けないことがある
// （原因は未確認）。ビルドの前に、書き込みで開けるようになるまで待つ。開いてすぐ閉じるだけで、作らない・切り詰めない・
// 書かないので、中身も更新日時も変わらない

// ビルドの前に待つ時間の上限（全部の exe で合わせて）
pub const WRITABLE_WAIT: Duration = Duration::from_secs(2);
// 試し直す間隔
const WRITABLE_POLL: Duration = Duration::from_millis(10);

// path を書き込みで開けるようになるまで、最大 limit 待つ（少なくとも 1 回は試す）。
// 開けた・ない・共有違反とアクセス拒否のほかのエラー（あとのビルドに任せる）なら true。
// limit を過ぎても共有違反（32）かアクセス拒否（5）なら false
pub fn wait_until_writable(path: &Path, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    loop {
        match std::fs::OpenOptions::new().write(true).open(path) {
            Ok(_) => return true,
            Err(error) if matches!(error.raw_os_error(), Some(5 | 32)) => {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return false;
                }
                std::thread::sleep(left.min(WRITABLE_POLL));
            }
            Err(_) => return true,
        }
    }
}

// ---- レジストリ（段階 2 S7。読むだけで、書かない） ----

// 読むキーの根
#[derive(Debug, Clone, Copy)]
pub enum RegistryRoot {
    CurrentUser,
    LocalMachine,
}

// root の subkey の value（None なら既定の値）の文字列（REG_SZ）を、64 ビットの見え方で読む。
// キー・値がない、文字列でない、読めないときは None
pub fn registry_string(root: RegistryRoot, subkey: &str, value: Option<&str>) -> Option<OsString> {
    let root = match root {
        RegistryRoot::CurrentUser => HKEY_CURRENT_USER,
        RegistryRoot::LocalMachine => HKEY_LOCAL_MACHINE,
    };
    let subkey = wide(Path::new(subkey));
    let value = value.map(|value| wide(Path::new(value)));
    let value_ptr = value
        .as_ref()
        .map_or(std::ptr::null(), |value| value.as_ptr());
    let flags = RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY;
    let mut size: u32 = 0;
    // SAFETY: 終わりに 0 の付いた UTF-16 の名前（値の名前は null でもよい）と、大きさの書き込み先を渡す。データは受け取らない
    let status = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value_ptr,
            flags,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS || size == 0 {
        return None;
    }
    let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
    // SAFETY: 上と同じ名前と、size バイトの書き込み先とその大きさを渡す
    let status = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value_ptr,
            flags,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let length = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    Some(OsString::from_wide(&buffer[..length]))
}

// ---- 資格情報マネージャー ----

// 値の大きさの上限（バイト）
pub const CREDENTIAL_BLOB_LIMIT: usize = CRED_MAX_CREDENTIAL_BLOB_SIZE as usize;

// テストのビルドでは、名前に .test- のないものには API を呼ばない（session.rs の refuse_the_real_name の、もう 1 段の守り）
#[cfg(test)]
fn refuse_non_test_target(target: &str) {
    assert!(
        target.contains(".test-"),
        "テストから、テスト用でない名前の資格情報に触れようとしました"
    );
}

#[cfg(not(test))]
fn refuse_non_test_target(_target: &str) {}

// CredReadW が返したもの。捨てるときに、失敗の経路も含めて必ず CredFree する
struct Credential(*mut CREDENTIALW);

impl Drop for Credential {
    fn drop(&mut self) {
        // SAFETY: CredReadW が返した、まだ解放していないものを 1 回だけ解放する
        unsafe { CredFree(self.0 as *const c_void) }
    }
}

impl Credential {
    fn blob(&self) -> Vec<u8> {
        // SAFETY: CredReadW が返したものは、CredFree するまで読める
        unsafe {
            let credential = &*self.0;
            if credential.CredentialBlob.is_null() || credential.CredentialBlobSize == 0 {
                return Vec::new();
            }
            std::slice::from_raw_parts(
                credential.CredentialBlob,
                credential.CredentialBlobSize as usize,
            )
            .to_vec()
        }
    }
}

// 項目がなければ Ok(None)。ほかのエラーは番号を返す
fn read_credential(target: &str) -> Result<Option<Credential>, u32> {
    refuse_non_test_target(target);
    let name = wide(Path::new(target));
    let mut found = std::ptr::null_mut();
    // SAFETY: 終わりに 0 の付いた UTF-16 の名前と、結果の書き込み先を渡す
    if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) } != 0 {
        return Ok(Some(Credential(found)));
    }
    // SAFETY: 引数はない
    match unsafe { GetLastError() } {
        ERROR_NOT_FOUND => Ok(None),
        code => Err(code),
    }
}

// target の値を blob にする（なければ作り、あれば置き換える）。エラーは番号だけを返す
pub fn credential_write(target: &str, user_name: &str, blob: &[u8]) -> Result<(), u32> {
    refuse_non_test_target(target);
    let mut name = wide(Path::new(target));
    let mut user = wide(Path::new(user_name));
    let credential = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        Comment: std::ptr::null_mut(),
        LastWritten: FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        },
        CredentialBlobSize: blob.len() as u32,
        // API は読むだけ（CREDENTIALW の形が *mut を求める）
        CredentialBlob: blob.as_ptr() as *mut u8,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: std::ptr::null_mut(),
        UserName: user.as_mut_ptr(),
    };
    // SAFETY: 中のポインタは、この呼び出しの間生きている
    if unsafe { CredWriteW(&credential, 0) } != 0 {
        return Ok(());
    }
    // SAFETY: 引数はない
    Err(unsafe { GetLastError() })
}

// target の値。項目がなければ None
pub fn credential_read(target: &str) -> Result<Option<Vec<u8>>, u32> {
    Ok(read_credential(target)?.map(|credential| credential.blob()))
}

// target があるか。API は値も返すが、写さずにすぐ解放する
pub fn credential_exists(target: &str) -> Result<bool, u32> {
    Ok(read_credential(target)?.is_some())
}

// target を消す。項目がなければ false
pub fn credential_delete(target: &str) -> Result<bool, u32> {
    refuse_non_test_target(target);
    let name = wide(Path::new(target));
    // SAFETY: 終わりに 0 の付いた UTF-16 の名前を渡す
    if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } != 0 {
        return Ok(true);
    }
    // SAFETY: 引数はない
    match unsafe { GetLastError() } {
        ERROR_NOT_FOUND => Ok(false),
        code => Err(code),
    }
}

// テストだけ：項目の UserName と Persist
#[cfg(test)]
pub(crate) fn credential_user_and_persist(target: &str) -> Option<(String, u32)> {
    let credential = read_credential(target).ok()??;
    // SAFETY: CredReadW が返したものは、CredFree するまで読める。UserName は終わりに 0 の付いた UTF-16
    unsafe {
        let found = &*credential.0;
        let mut length = 0;
        while *found.UserName.add(length) != 0 {
            length += 1;
        }
        let user = String::from_utf16_lossy(std::slice::from_raw_parts(found.UserName, length));
        Some((user, found.Persist))
    }
}

// ---- ファイル ----

// 終わりに 0 の付いた UTF-16
fn wide(path: &Path) -> Vec<u16> {
    OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

// リンクはたどらずに、そのもの自体を開き、ボリュームのシリアル番号とファイルの番号を返す
fn file_id(path: &Path) -> Option<(u32, u32, u32)> {
    let name = wide(path);
    // SAFETY: 終わりに 0 の付いた UTF-16 の名前を渡す。読み取るのは属性だけ
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let handle = Handle(handle);
    // SAFETY: BY_HANDLE_FILE_INFORMATION はゼロで初期化してよい C の構造体で、書き込み先として渡すだけ
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: 開いたハンドルと、書き込み先を渡す
    if unsafe { GetFileInformationByHandle(handle.0, &mut info) } == 0 {
        return None;
    }
    Some((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

// 2 つのパスが同じもの（リンクならリンク自体）を指すか。どちらかを開けなければ false。
// 限界：ReFS の 128 ビットのファイルの番号の上位は見ない（未確認）
pub fn same_entry(a: &Path, b: &Path) -> bool {
    match (file_id(a), file_id(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

// 名前の変更で置き換える（fs::rename）。Windows では、同じファイルをほかのスレッド・プロセスが同時に置き換えている・開いていると、
// 「アクセスが拒否されました」（5）・「共有違反」（32）で失敗する（同時に保存するテストで確認済み）。その間だけ少し待って試し直す
// （docs/windows-port-plan.md 3.3。待つのは合わせて最大で約 2 秒）
// 諦めたときのエラーには、試し直した回数とかかった時間を書き足す（段階 2 S10c。同時の保存の失敗の原因を調べる）。
// 5・32 の試し直しを使い切って諦めたときは、ほかのプログラムが使っている可能性も案内する（段階 2 S10d。IDE の中の
// 同時の保存は storage::save_lock で 1 つずつにしているので、残るのは IDE の外のものが開いている場合と考える）
pub fn rename_replacing(from: &Path, to: &Path) -> std::io::Result<()> {
    const RETRIES: u32 = 100;
    const WAIT: std::time::Duration = std::time::Duration::from_millis(20);
    let started = Instant::now();
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(error) if matches!(error.raw_os_error(), Some(5 | 32)) && tries < RETRIES => {
                tries += 1;
                std::thread::sleep(WAIT);
            }
            Err(error) if tries > 0 => {
                let gave_up = matches!(error.raw_os_error(), Some(5 | 32));
                return Err(std::io::Error::new(
                    error.kind(),
                    format!(
                        "{error}。{tries} 回試し直した（{} ms）{}",
                        started.elapsed().as_millis(),
                        if gave_up {
                            "。ほかのプログラム（ウイルス対策など）が使っている可能性があります"
                        } else {
                            ""
                        }
                    ),
                ));
            }
            result => return result,
        }
    }
}

// ---- 時刻 ----

// 1601-01-01 から 1970-01-01 までの、100 ナノ秒の数
const UNIX_EPOCH_IN_FILETIME: u64 = 116_444_736_000_000_000;

// UNIX 時刻（ミリ秒）を、手元の時刻の（月, 日, 時, 分）にする。変えられなければ None。
// 限界：手元のタイムゾーンの、今の規則で変える（過去の夏時間の扱いが localtime_r と同じかは未確認）
pub fn local_month_day_time(ms: u64) -> Option<(u16, u16, u16, u16)> {
    let ticks = ms
        .checked_mul(10_000)?
        .checked_add(UNIX_EPOCH_IN_FILETIME)?;
    let file_time = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: SYSTEMTIME はゼロで初期化してよい C の構造体で、書き込み先として渡すだけ
    let mut utc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut local: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: 読む FILETIME と、書き込み先を渡す
    if unsafe { FileTimeToSystemTime(&file_time, &mut utc) } == 0 {
        return None;
    }
    // SAFETY: タイムゾーンは null（今のタイムゾーン）。読む時刻と、書き込み先を渡す
    if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) } == 0 {
        return None;
    }
    Some((local.wMonth, local.wDay, local.wHour, local.wMinute))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_and_terminates_processes() {
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "exit 7"])
            .spawn()
            .unwrap();
        assert_eq!(wait_for_exit(child.id()), Some(7));
        assert!(has_exited(child.id()));
        assert!(!is_alive(child.id()));
        child.wait().unwrap();

        // 待ち続けるプロセス（ping は cmd を通さず直接起動する）
        let mut child = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        assert!(is_alive(child.id()));
        assert!(!has_exited(child.id()));
        terminate(child.id());
        assert_eq!(wait_for_exit(child.id()), Some(1));
        child.wait().unwrap();
    }

    #[test]
    fn tells_the_same_file() {
        let dir = std::env::temp_dir().join(format!("atcoder-studio-win-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        // 大文字・小文字だけが違う名前は同じもの
        assert!(same_entry(&dir.join("a.txt"), &dir.join("A.TXT")));
        assert!(!same_entry(&dir.join("a.txt"), &dir.join("b.txt")));
        assert!(!same_entry(&dir.join("a.txt"), &dir.join("none.txt")));
        // ハードリンクは同じもの（Unix の dev・ino と同じ）
        std::fs::hard_link(dir.join("a.txt"), dir.join("hard.txt")).unwrap();
        assert!(same_entry(&dir.join("a.txt"), &dir.join("hard.txt")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // テスト用のフォルダ。捨てるときに消す
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!(
                "atcoder-studio-writable-{}-{name}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // 段階 2 S5c：止めるのは、親が落ちた子で、子よりあとに作られた WerFault.exe だけ（名前は大文字・小文字を区別しない）
    #[test]
    fn picks_only_crash_reporters_started_by_the_child() {
        let entry = |pid: u32, parent: u32, name: &str, created: u64| ProcessEntry {
            pid,
            parent,
            name: name.to_string(),
            created,
        };
        let entries = [
            entry(1, 100, "WerFault.exe", 1_500),
            // サービス（WerSvc）が起動したものは止めない
            entry(2, 200, "WerFault.exe", 1_500),
            // 名前が違う
            entry(3, 100, "notepad.exe", 1_500),
            entry(4, 100, "werfault.EXE", 1_600),
            // 子より前に作られた（同じ pid を前に使っていたプロセスの子）
            entry(5, 100, "WerFault.exe", 900),
        ];
        assert_eq!(crash_reporters_of(&entries, 100, 1_000), vec![1, 4]);
    }

    #[test]
    fn does_not_wait_for_a_missing_file() {
        let dir = TempDir::new("missing");
        let started = Instant::now();
        assert!(wait_until_writable(
            &dir.0.join("none.exe"),
            Duration::from_secs(2)
        ));
        assert!(started.elapsed() < Duration::from_millis(50));
    }

    #[test]
    fn waits_while_another_handle_denies_writing() {
        // 共有を許さずに開いている間は書けない。limit まで待って false。閉じればすぐ true
        let dir = TempDir::new("held");
        let path = dir.0.join("main.exe");
        std::fs::write(&path, b"exe").unwrap();
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&path)
                .unwrap()
        };
        let started = Instant::now();
        let writable = wait_until_writable(&path, Duration::from_millis(300));
        let waited = started.elapsed();
        drop(held);
        assert!(!writable, "開いている間に書けることになった");
        assert!(waited >= Duration::from_millis(300), "{waited:?}");
        let started = Instant::now();
        assert!(wait_until_writable(&path, Duration::from_secs(2)));
        assert!(started.elapsed() < Duration::from_millis(100));
        assert_eq!(std::fs::read(&path).unwrap(), b"exe");
    }

    #[test]
    fn waits_while_the_program_runs_without_changing_it() {
        // 動いている exe には書けない。止めれば 2 秒のうちに書けるようになる。確かめても中身と更新日時は変わらない
        let dir = TempDir::new("running");
        let path = dir.0.join("victim.exe");
        std::fs::copy(crate::process::test_child_path(), &path).unwrap();
        let before = std::fs::read(&path).unwrap();
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        let mut child = std::process::Command::new(&path)
            .arg("sleep:30000")
            .spawn()
            .unwrap();
        let while_running = wait_until_writable(&path, Duration::from_millis(300));
        child.kill().unwrap();
        child.wait().unwrap();
        let started = Instant::now();
        let after_stop = wait_until_writable(&path, WRITABLE_WAIT);
        let waited = started.elapsed();
        assert!(!while_running, "動いている間に書けることになった");
        assert!(after_stop, "止めてから {waited:?} たっても書けない");
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            modified
        );
    }

    #[test]
    fn converts_unix_time_to_local_time() {
        // 1 分後は、分が 1 つ進む（59 分なら 0 分）
        let base = 1_761_000_000_000u64;
        let (_, _, _, minute) = local_month_day_time(base).unwrap();
        let (_, _, _, next) = local_month_day_time(base + 60_000).unwrap();
        assert_eq!(next, (minute + 1) % 60);
        let (month, day, hour, minute) = local_month_day_time(base).unwrap();
        assert!((1..=12).contains(&month) && (1..=31).contains(&day));
        assert!(hour < 24 && minute < 60);
    }
}
