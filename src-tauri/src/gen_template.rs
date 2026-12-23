// ランダムテストの生成器の雛形（Phase 35。元の版の D-259。docs/windows-features-plan.md 18 章・F21）
//
// 問題文の「入力」の形式（input_gen.rs の read_shape）どおりに、seed（1 つ目の引数）から小さな入力を作る生成器を、
// Rust・C++・Python で書く。値の範囲はファイルの頭の定数にし、横に制約の行を書く（F21 の 2）。
// 乱数は、Rust はファイルの中に書く xorshift64（seed を splitmix64 で混ぜる）、C++ は std::mt19937_64、Python は random.Random（F21 の 3）。
// 「相異なる」などの制約は満たさず、頭のコメントに「満たしていない制約」として書く（F21 の 4）。
// 2 つ目の引数（大きさの割合。0 より大きく 1 まで）があれば、個数などを「割合 1 の大きさ」（_FULL の定数）に割合をかけた値にする
// （「計算量」で使う。Phase 43。F33 の 1・2・足す条件 b）。なければ、前と同じ seed で前と同じ入力を作る
// クエリ・読めない行は、そこまで作って「書き足してください」のコメントを残す。作る中身の改行は LF だけ

use std::collections::{HashMap, HashSet};

use crate::input_gen::{self, GenItem, GenKind, GenLen, GenStop, GenVar, Shape};
use crate::language::Language;
use crate::problem::Problem;

// 生成器の中身と、知らせ（問題文がない・形式を読めなかったとき。F21 の 8）
pub fn generator(problem: Option<&Problem>, language: Language) -> (String, Option<String>) {
    let Some(problem) = problem else {
        return (
            bare(language, "問題文が保存されていません"),
            Some(
                "問題文が保存されていないので、生成器は入力の形式を読まずに作りました（seed を読む所だけです。書き足してください）"
                    .to_string(),
            ),
        );
    };
    match input_gen::read_shape(&problem.statement_html, &problem.samples) {
        Ok(shape) => (write(&shape, language), None),
        Err(reason) => (
            bare(language, &reason),
            Some(format!(
                "生成器は入力の形式を読まずに作りました（{reason}。seed を読む所だけです。書き足してください）"
            )),
        ),
    }
}

// ---- 値の範囲（F21 の 2） ----

// 整数の範囲：長さ・個数・ケースの数は 下限〜下限+7（下限が読めなければ 1〜8）、ほかは 下限〜下限+9
// （下限が負なら −10〜10 の、下限より上の所。下限が読めなければ 1〜10）。上限の数が小さければその数まで。範囲は空にしない
fn int_range(var: &GenVar) -> (i64, i64) {
    let (lo, hi) = if var.count {
        let lo = var.lower.unwrap_or(1);
        (lo, lo.saturating_add(7))
    } else {
        match var.lower {
            None => (1, 10),
            Some(lower) if lower < 0 => (lower.max(-10), 10),
            Some(lower) => (lower, lower.saturating_add(9)),
        }
    };
    let hi = var.upper.map_or(hi, |upper| hi.min(upper));
    (lo, hi.max(lo))
}

// 実数の範囲：下限〜下限+10（下限が読めなければ 1 から）。上限の数が小さければその数まで
fn real_range(var: &GenVar) -> (i64, i64) {
    let lo = var.lower.unwrap_or(1);
    let hi = lo.saturating_add(10);
    let hi = var.upper.map_or(hi, |upper| hi.min(upper));
    (lo, hi.max(lo))
}

// 文字列の長さ（1〜8）
const STR_LEN: (i64, i64) = (1, 8);
// 選択肢がないときの文字
const DEFAULT_CHARS: [&str; 3] = ["a", "b", "c"];

// 1 文字ずつの選択肢か（"Yes"・"No" のような語の選択肢なら false）
fn single_chars(var: &GenVar) -> bool {
    var.choices
        .as_ref()
        .is_none_or(|choices| choices.iter().all(|c| c.chars().count() == 1))
}

fn chars_of(var: &GenVar) -> Vec<String> {
    match &var.choices {
        Some(choices) if single_chars(var) => choices.clone(),
        _ => DEFAULT_CHARS.iter().map(|c| c.to_string()).collect(),
    }
}

// ---- 割合 1 の大きさ（Phase 43。F33 の 1・2・足す条件 b） ----

// 上限を読めない個数・文字列の長さの、仮の値
const PROVISIONAL: i64 = 100_000;
// 1 つの入力に入れる値の数（文字列は文字の数）の上限。テストケース全部を合わせた数
const TOTAL_LIMIT: i128 = 1_000_000;
// 実数の範囲の大きさの上限（小数 2 桁にするときに桁があふれないように）
const REAL_LIMIT: i64 = 1_000_000_000_000;

const NOTE_PROVISIONAL: &str = "上限を読めなかったので、仮の値です";
const NOTE_REDUCED: &str = "値の数が全部で 10^6 を超えないように、制約より小さくしています";

// 1 つの値を、割合を渡したときにどう作るか（文字列では長さ）。scaled なら hi に割合をかけた値、そうでなければ lo〜hi の乱数
#[derive(Debug, Clone, Copy)]
struct Full {
    scaled: bool,
    lo: i64,
    hi: i64,
    note: Option<&'static str>,
}

fn full_of(fulls: &HashMap<String, Full>, name: &str) -> i64 {
    fulls.get(&prefix_of(name)).map_or(1, |full| full.hi)
}

// 長さを決める文字列か（語の選択肢なら長さはない）
fn sized_text(var: &GenVar) -> bool {
    var.kind == GenKind::Str && single_chars(var)
}

// 個数・長さに使う値の名前（表の列の数のように、count の印が付かないものもあるので、並びの長さからも集める）
fn length_names(shape: &Shape) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut add = |len: &GenLen| names.extend(len.name.as_deref().map(prefix_of));
    for item in &shape.items {
        match item {
            GenItem::Line(_) => {}
            GenItem::Row { len, .. } | GenItem::Column { len, .. } => add(len),
            GenItem::Grid { rows, cols, .. } => {
                add(rows);
                add(cols);
            }
        }
    }
    for item in &shape.items {
        if let GenItem::Line(vars) = item {
            names.extend(vars.iter().filter(|var| var.count).map(prefix));
        }
    }
    names
}

// 値の数（ケースの数 × 1 ケースの値の数。個数の値そのものは数えない）。limit は、個数と文字列の長さ（ケースの数を変えるときは、それも）の上限
fn total_values(
    shape: &Shape,
    fulls: &HashMap<String, Full>,
    sized: &HashSet<String>,
    lengths: &HashSet<String>,
    limit: i64,
) -> i128 {
    let size = |name: &str| {
        let key = prefix_of(name);
        let full = full_of(fulls, name);
        i128::from(if sized.contains(&key) {
            full.min(limit)
        } else {
            full
        })
    };
    let len = |len: &GenLen| match &len.name {
        Some(name) => (i128::from(len.coef) * size(name) + i128::from(len.offset)).max(0),
        None => i128::from(len.offset.max(0)),
    };
    let weight = |var: &GenVar| {
        if lengths.contains(&prefix(var)) {
            0
        } else if sized_text(var) && sized.contains(&prefix(var)) {
            size(&var.name)
        } else {
            1
        }
    };
    let mut total: i128 = 0;
    for item in &shape.items {
        total = total.saturating_add(match item {
            GenItem::Line(vars) => vars.iter().map(weight).sum(),
            GenItem::Row { var, len: n } => len(n).saturating_mul(weight(var)),
            GenItem::Column { vars, len: n } => {
                len(n).saturating_mul(vars.iter().map(weight).sum())
            }
            GenItem::Grid { rows, cols, .. } => len(rows).saturating_mul(len(cols)),
        });
    }
    let cases = shape.cases.as_ref().map_or(1, |var| size(&var.name));
    cases.saturating_mul(total)
}

// 形の中の値ごとに、割合を渡したときの作り方を決める。
// - 個数と、1 行に並ぶ 1 つの整数・文字列の長さは割合で変え、並びの中の値はいつも制約の範囲いっぱい
// - テストケースが複数のとき：中に個数がなければ、ケースの数だけを変える。「総和」の制約があれば、ケースは下限の数にする。
//   なければ、ケースの数は上限のまま
fn full_sizes(shape: &Shape) -> HashMap<String, Full> {
    let line_vars = || {
        shape.items.iter().flat_map(|item| match item {
            GenItem::Line(vars) => vars.as_slice(),
            _ => &[],
        })
    };
    let lengths = length_names(shape);
    let is_length = |var: &GenVar| lengths.contains(&prefix(var));
    let has_size = line_vars().any(|var| is_length(var) || sized_text(var));
    let has_sum = shape.unmet.iter().any(|line| {
        ["総和", "\\sum", "Σ"]
            .iter()
            .any(|word| line.contains(word))
    });
    let cases_scaled = shape.cases.is_some() && !has_size;
    let mut fulls: HashMap<String, Full> = HashMap::new();
    // 値の数を決めるもの（多すぎるときに小さくする）
    let mut sized: HashSet<String> = HashSet::new();

    if let Some(var) = &shape.cases {
        let lower = var.lower.unwrap_or(1).max(1);
        let (hi, note) = match var.upper {
            _ if !cases_scaled && has_sum => (lower, None),
            Some(upper) => (upper.max(lower), None),
            None if cases_scaled => (PROVISIONAL, Some(NOTE_PROVISIONAL)),
            None => (lower, None),
        };
        fulls.insert(
            prefix(var),
            Full {
                scaled: cases_scaled,
                lo: hi,
                hi,
                note,
            },
        );
        if cases_scaled {
            sized.insert(prefix(var));
        }
    }
    let add = |var: &GenVar, in_line: bool, fulls: &mut HashMap<String, Full>| -> bool {
        let key = prefix(var);
        if fulls.contains_key(&key) {
            return false;
        }
        // 上限の数。なければ、上限になる先に出てきた値から
        let upper = var.upper.or_else(|| {
            var.cap
                .as_ref()
                .map(|cap| full_of(fulls, &cap.name).saturating_add(cap.offset))
        });
        let scaled = in_line && !cases_scaled;
        let full = match var.kind {
            GenKind::Int => {
                let small = int_range(var);
                let (hi, note) = match upper {
                    Some(upper) => (upper, None),
                    None if is_length(var) => (PROVISIONAL, Some(NOTE_PROVISIONAL)),
                    None => (small.1, None),
                };
                let lo = var.lower.unwrap_or(small.0.min(hi));
                Full {
                    scaled,
                    lo,
                    hi: hi.max(lo),
                    note,
                }
            }
            GenKind::Real => {
                let small = real_range(var);
                let lo = var.lower.unwrap_or(small.0).clamp(-REAL_LIMIT, REAL_LIMIT);
                let hi = upper.unwrap_or(small.1).clamp(lo, REAL_LIMIT);
                Full {
                    scaled: false,
                    lo,
                    hi,
                    note: None,
                }
            }
            GenKind::Str if sized_text(var) => {
                let hi = var.upper.unwrap_or(PROVISIONAL).max(1);
                Full {
                    scaled,
                    lo: hi,
                    hi,
                    note: var.upper.is_none().then_some(NOTE_PROVISIONAL),
                }
            }
            GenKind::Char | GenKind::Str => return false,
        };
        fulls.insert(key, full);
        true
    };
    // 長さの上限を読めない、並びの中の文字列：残りの数から長さを決める（下）
    let mut texts: Vec<(String, &GenLen)> = Vec::new();
    for item in &shape.items {
        match item {
            GenItem::Line(vars) => {
                for var in vars {
                    if add(var, true, &mut fulls) && (is_length(var) || sized_text(var)) {
                        sized.insert(prefix(var));
                    }
                }
            }
            GenItem::Row { var, len } => {
                if add(var, false, &mut fulls) && sized_text(var) {
                    match var.upper {
                        Some(_) => drop(sized.insert(prefix(var))),
                        None => texts.push((prefix(var), len)),
                    }
                }
            }
            GenItem::Column { vars, len } => {
                for var in vars {
                    if add(var, false, &mut fulls) && sized_text(var) {
                        match var.upper {
                            Some(_) => drop(sized.insert(prefix(var))),
                            None => texts.push((prefix(var), len)),
                        }
                    }
                }
            }
            GenItem::Grid { var, .. } => {
                add(var, false, &mut fulls);
            }
        }
    }

    // 値の数が多すぎるときは、個数・長さに同じ上限を付ける（収まるいちばん大きい上限を二分探索で決める）
    let largest = sized
        .iter()
        .filter_map(|key| fulls.get(key))
        .map(|full| full.hi)
        .max()
        .unwrap_or(1);
    if total_values(shape, &fulls, &sized, &lengths, largest) > TOTAL_LIMIT {
        let (mut fits, mut over) = (1, largest);
        while over - fits > 1 {
            let middle = fits + (over - fits) / 2;
            if total_values(shape, &fulls, &sized, &lengths, middle) <= TOTAL_LIMIT {
                fits = middle;
            } else {
                over = middle;
            }
        }
        for key in &sized {
            if let Some(full) = fulls.get_mut(key)
                && full.hi > fits
            {
                let text = full.lo == full.hi;
                full.hi = if text { fits } else { fits.max(full.lo) };
                full.lo = full.lo.min(full.hi);
                full.note = Some(NOTE_REDUCED);
            }
        }
    }
    if !texts.is_empty() {
        let used = total_values(shape, &fulls, &sized, &lengths, i64::MAX);
        let cases = shape
            .cases
            .as_ref()
            .map_or(1, |var| i128::from(full_of(&fulls, &var.name)));
        let lines: i128 = texts
            .iter()
            .map(|(_, len)| {
                let n = len.name.as_deref().map_or(0, |name| full_of(&fulls, name));
                i128::from(len.coef) * i128::from(n) + i128::from(len.offset)
            })
            .sum::<i128>()
            .saturating_mul(cases)
            .max(1);
        let room = ((TOTAL_LIMIT - used).max(0) / lines + 1).min(i128::from(PROVISIONAL)) as i64;
        for (key, _) in &texts {
            if let Some(full) = fulls.get_mut(key) {
                (full.lo, full.hi) = (room, room);
            }
        }
    }
    fulls
}

// ---- 名前 ----

// 生成器の中の名前（ぶつかると困るもの）
const RUST_RESERVED: &[&str] = &["rng", "seed", "scale", "main", "std", "Rng"];
const CPP_RESERVED: &[&str] = &[
    "rng",
    "seed",
    "main",
    "std",
    "argc",
    "argv",
    "scale",
    "rand_int",
    "rand_real",
    "rand_string",
    "rand_size",
    "rand_value",
    "rand_real_value",
    "rand_text",
    "rand_word",
    "pick",
];
const PYTHON_RESERVED: &[&str] = &[
    "rng",
    "main",
    "random",
    "sys",
    "scale",
    "read_scale",
    "float",
    "rand_int",
    "rand_real",
    "rand_string",
    "rand_size",
    "rand_value",
    "rand_real_value",
    "rand_text",
    "rand_word",
    "pick",
    "print",
    "range",
    "min",
    "max",
    "int",
    "str",
    "len",
    "round",
    "abs",
    "input",
    "sum",
    "list",
    "map",
    "id",
    "type",
];

// 値の変数の名前：Rust は小文字の名前、C++・Python は問題文のままの名前。予約語などとぶつかれば末尾に _
fn ident(language: Language, key: &str, name: &str) -> String {
    let (base, keywords, reserved) = match language {
        Language::Rust => (key, input_gen::KEYWORDS, RUST_RESERVED),
        Language::Cpp => (name, input_gen::CPP_KEYWORDS, CPP_RESERVED),
        Language::Python => (name, input_gen::PYTHON_KEYWORDS, PYTHON_RESERVED),
    };
    if keywords.contains(&base) || reserved.contains(&base) {
        format!("{base}_")
    } else {
        base.to_string()
    }
}

// 定数の名前の頭（問題文のままの名前を大文字にしたもの。S_X → S_X）
fn prefix(var: &GenVar) -> String {
    prefix_of(&var.name)
}

fn prefix_of(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect()
}

// 長さの式
fn len_expr(language: Language, len: &GenLen) -> String {
    let (Some(key), Some(name)) = (&len.key, &len.name) else {
        return len.offset.to_string();
    };
    let name = ident(language, key, name);
    let term = if len.coef == 1 {
        name
    } else {
        format!("{} * {name}", len.coef)
    };
    match len.offset {
        0 => term,
        k if k > 0 => format!("{term} + {k}"),
        k => format!("{term} - {}", -k),
    }
}

// 文字の並びの書き方（3 つの言語で同じ。選択肢は空白のない ASCII なので、\ と " だけを直す）
fn quoted(items: &[String]) -> Vec<String> {
    items
        .iter()
        .map(|item| format!("\"{}\"", item.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect()
}

// コメントに書く制約の行（「」で囲む。C++ で行の終わりの \ が次の行をつながないように）
fn quote(line: &str) -> String {
    format!("「{line}」")
}

fn comment_mark(language: Language) -> &'static str {
    match language {
        Language::Python => "#",
        Language::Rust | Language::Cpp => "//",
    }
}

// ---- 書く ----

struct Out {
    language: Language,
    lines: Vec<String>,
    depth: usize,
    // 文（コメントでない行）を書いた数（Python で空の for に pass を入れる）
    statements: usize,
    // 割合を渡したときの作り方（定数の名前の頭 → 作り方）
    fulls: HashMap<String, Full>,
}

impl Out {
    fn new(language: Language, fulls: HashMap<String, Full>) -> Out {
        Out {
            language,
            fulls,
            lines: Vec::new(),
            depth: 0,
            statements: 0,
        }
    }

    fn raw(&mut self, text: &str) {
        self.lines.push(text.to_string());
    }

    fn line(&mut self, text: &str) {
        self.lines
            .push(format!("{}{text}", "    ".repeat(self.depth)));
        self.statements += 1;
    }

    fn comment(&mut self, text: &str) {
        let mark = comment_mark(self.language);
        self.lines
            .push(format!("{}{mark} {text}", "    ".repeat(self.depth)));
    }

    // len 回の繰り返しを開く
    fn open_loop(&mut self, len: &str) -> usize {
        let line = match self.language {
            Language::Rust => format!("for _ in 0..{len} {{"),
            Language::Cpp => {
                let k = format!("k{}", self.depth);
                format!("for (long long {k} = 0; {k} < {len}; {k}++) {{")
            }
            Language::Python => format!("for _ in range({len}):"),
        };
        self.line(&line);
        self.depth += 1;
        self.statements
    }

    fn close_loop(&mut self, before: usize) {
        if self.language == Language::Python && self.statements == before {
            self.line("pass");
        }
        self.depth -= 1;
        if self.language != Language::Python {
            self.line("}");
        }
    }

    fn text(&self) -> String {
        let mut text = self.lines.join("\n");
        text.push('\n');
        text
    }
}

// 1 つの値を作る式（cols があれば、その文字の数の文字列。間なしの格子の 1 行）
fn value_expr(out: &Out, var: &GenVar, cols: Option<&GenLen>) -> String {
    let language = out.language;
    let p = prefix(var);
    let scaled = out.fulls.get(&p).is_some_and(|full| full.scaled);
    let call = |rust: &str, other: &str, args: String| match language {
        Language::Rust => format!("rng.{rust}({args})"),
        Language::Cpp | Language::Python => format!("{other}({args})"),
    };
    match var.kind {
        GenKind::Int => {
            // 先に出てきた値を超えないようにする（なければ、そのまま）
            let limit = var.cap.as_ref().map(|cap| {
                let name = ident(language, &cap.key, &cap.name);
                match cap.offset {
                    0 => name,
                    k if k > 0 => format!("{name} + {k}"),
                    k => format!("{name} - {}", -k),
                }
            });
            let capped = |constant: String| match (&limit, language) {
                (None, _) => constant,
                (Some(limit), Language::Rust) => format!("{constant}.min({limit})"),
                (Some(limit), Language::Cpp) => format!("std::min({constant}, {limit})"),
                (Some(limit), Language::Python) => format!("min({constant}, {limit})"),
            };
            let hi = capped(format!("{p}_MAX"));
            if scaled {
                let limit = limit.clone().unwrap_or_else(|| format!("{p}_FULL"));
                call(
                    "size",
                    "rand_size",
                    format!("{p}_MIN, {hi}, {p}_FULL, {limit}"),
                )
            } else {
                let full = capped(format!("{p}_FULL_MAX"));
                call(
                    "value",
                    "rand_value",
                    format!("{p}_MIN, {hi}, {p}_FULL_MIN, {full}"),
                )
            }
        }
        GenKind::Real => call(
            "real_value",
            "rand_real_value",
            format!("{p}_MIN, {p}_MAX, {p}_FULL_MIN, {p}_FULL_MAX"),
        ),
        GenKind::Char => call("pick", "pick", format!("{p}_CHARS")),
        GenKind::Str if !single_chars(var) => call("pick", "pick", format!("{p}_CHOICES")),
        GenKind::Str => match cols {
            Some(cols) => {
                let w = len_expr(language, cols);
                call("string", "rand_string", format!("{w}, {w}, {p}_CHARS"))
            }
            None => {
                let (rust, other) = if scaled {
                    ("text", "rand_text")
                } else {
                    ("word", "rand_word")
                };
                call(
                    rust,
                    other,
                    format!("{p}_LEN_MIN, {p}_LEN_MAX, {p}_LEN_FULL, {p}_CHARS"),
                )
            }
        },
    }
}

// 定数の 1 行
fn constant(
    language: Language,
    name: &str,
    value: &str,
    kind: &str,
    comment: Option<&str>,
) -> String {
    let line = match (language, kind) {
        (Language::Rust, "int") => format!("const {name}: i64 = {value};"),
        (Language::Rust, "real") => format!("const {name}: f64 = {value};"),
        (Language::Rust, _) => format!("const {name}: &[&str] = &[{value}];"),
        (Language::Cpp, "int") => format!("const long long {name} = {value};"),
        (Language::Cpp, "real") => format!("const double {name} = {value};"),
        (Language::Cpp, _) => format!("const std::vector<std::string> {name} = {{{value}}};"),
        (Language::Python, "list") => format!("{name} = [{value}]"),
        (Language::Python, _) => format!("{name} = {value}"),
    };
    match (comment, language) {
        (None, _) => line,
        (Some(comment), Language::Python) => format!("{line}  # {comment}"),
        (Some(comment), _) => format!("{line} // {comment}"),
    }
}

// 1 つの値の定数（grid_row なら、文字列の長さは列の数で決まるので長さの定数を書かない）
fn constants_of(
    language: Language,
    var: &GenVar,
    grid_row: bool,
    fulls: &HashMap<String, Full>,
) -> Vec<String> {
    let p = prefix(var);
    let full = fulls.get(&p).copied();
    // 割合を渡したときの定数（Phase 43）
    let with_full = |mut lines: Vec<String>, name: String, kind: &str| {
        let Some(full) = full else {
            return lines;
        };
        let write = |value: i64| match kind {
            "real" => format!("{value}.0"),
            _ => value.to_string(),
        };
        let note = |text: &str| match full.note {
            Some(note) => format!("{text}（{note}）"),
            None => text.to_string(),
        };
        if full.scaled || var.kind == GenKind::Str {
            let what = if full.scaled {
                "割合 1 の大きさ"
            } else {
                "割合を渡したときの長さ"
            };
            lines.push(constant(
                language,
                &format!("{name}_FULL"),
                &write(full.hi),
                kind,
                Some(&note(what)),
            ));
        } else {
            lines.push(constant(
                language,
                &format!("{name}_FULL_MIN"),
                &write(full.lo),
                kind,
                Some(&note("割合を渡したときの範囲")),
            ));
            lines.push(constant(
                language,
                &format!("{name}_FULL_MAX"),
                &write(full.hi),
                kind,
                None,
            ));
        }
        lines
    };
    let comment = var.comment.as_deref().map(quote);
    let comment = comment.as_deref();
    match var.kind {
        GenKind::Int => {
            let (lo, hi) = int_range(var);
            let cap = var
                .cap
                .as_ref()
                .map(|cap| format!("（さらに {} を超えないようにしています）", cap.name));
            let lines = vec![
                constant(
                    language,
                    &format!("{p}_MIN"),
                    &lo.to_string(),
                    "int",
                    comment,
                ),
                constant(
                    language,
                    &format!("{p}_MAX"),
                    &hi.to_string(),
                    "int",
                    cap.as_deref(),
                ),
            ];
            with_full(lines, p.clone(), "int")
        }
        GenKind::Real => {
            let (lo, hi) = real_range(var);
            let lines = vec![
                constant(
                    language,
                    &format!("{p}_MIN"),
                    &format!("{lo}.0"),
                    "real",
                    comment,
                ),
                constant(
                    language,
                    &format!("{p}_MAX"),
                    &format!("{hi}.0"),
                    "real",
                    None,
                ),
            ];
            with_full(lines, p.clone(), "real")
        }
        GenKind::Char => vec![constant(
            language,
            &format!("{p}_CHARS"),
            &quoted(&chars_of(var)).join(", "),
            "list",
            comment,
        )],
        GenKind::Str if !single_chars(var) => vec![constant(
            language,
            &format!("{p}_CHOICES"),
            &quoted(var.choices.as_deref().unwrap_or_default()).join(", "),
            "list",
            comment,
        )],
        GenKind::Str => {
            let mut lines = vec![constant(
                language,
                &format!("{p}_CHARS"),
                &quoted(&chars_of(var)).join(", "),
                "list",
                comment,
            )];
            if !grid_row {
                lines.push(constant(
                    language,
                    &format!("{p}_LEN_MIN"),
                    &STR_LEN.0.to_string(),
                    "int",
                    None,
                ));
                lines.push(constant(
                    language,
                    &format!("{p}_LEN_MAX"),
                    &STR_LEN.1.to_string(),
                    "int",
                    None,
                ));
                lines = with_full(lines, format!("{p}_LEN"), "int");
            }
            lines
        }
    }
}

// 頭のコメント
fn header(language: Language, unmet: &[String], bare_reason: Option<&str>) -> Vec<String> {
    let c = comment_mark(language);
    let mut lines = vec![
        format!(
            "{c} ランダムテストの生成器の雛形（AtCoder Studio が問題文の「入力」の形式から作りました）"
        ),
        format!(
            "{c} seed（1 つ目の引数）から小さな入力を作り、標準出力に出します。値の範囲は下の定数で直せます。"
        ),
        format!(
            "{c} 2 つ目の引数に大きさの割合（0 より大きく 1 まで）があれば、個数などを、名前が _FULL の定数に割合をかけた値にします（「計算量」で使います）。"
        ),
        c.to_string(),
    ];
    if let Some(reason) = bare_reason {
        lines.push(format!(
            "{c} 入力の形式を読めませんでした（{reason}）。seed から入力を作るコードを、main に書き足してください。"
        ));
        return lines;
    }
    if unmet.is_empty() {
        lines.push(format!(
            "{c} 満たしていない制約：見つかりませんでした（決まった語と、値どうしの関係だけを見ています）"
        ));
    } else {
        lines.push(format!(
            "{c} 満たしていない制約（必要なら直してください）："
        ));
        lines.extend(unmet.iter().map(|line| format!("{c} - {}", quote(line))));
    }
    lines
}

// 乱数と、値を作る関数（3 つの言語）
fn helpers(language: Language) -> &'static str {
    match language {
        Language::Rust => RUST_HELPERS,
        Language::Cpp => CPP_HELPERS,
        Language::Python => PYTHON_HELPERS,
    }
}

const RUST_HELPERS: &str =
    "// 乱数：seed を splitmix64 で混ぜてから、xorshift64 で作る（外部のクレートを使わない）
struct Rng {
    state: u64,
    // 大きさの割合（なければ、小さな入力を作る）
    scale: Option<f64>,
}

impl Rng {
    fn new(seed: u64, scale: Option<f64>) -> Rng {
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let state = if z == 0 { 0x9E37_79B9_7F4A_7C15 } else { z };
        Rng { state, scale }
    }

    fn next(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    // lo 以上 hi 以下の整数（hi が lo より小さければ lo）
    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        let span = (hi as i128 - lo as i128 + 1) as u128;
        (lo as i128 + (self.next() as u128 % span) as i128) as i64
    }

    // lo 以上 hi 以下の、小数 2 桁の実数（文字で返す）
    fn real(&mut self, lo: f64, hi: f64) -> String {
        let v = self.int((lo * 100.0).round() as i64, (hi * 100.0).round() as i64);
        let sign = if v < 0 { \"-\" } else { \"\" };
        format!(\"{sign}{}.{:02}\", v.abs() / 100, v.abs() % 100)
    }

    fn pick(&mut self, items: &[&str]) -> String {
        items[self.int(0, items.len() as i64 - 1) as usize].to_string()
    }

    // 長さ lo〜hi の、chars の文字からなる文字列
    fn string(&mut self, lo: i64, hi: i64, chars: &[&str]) -> String {
        let len = self.int(lo, hi);
        (0..len).map(|_| self.pick(chars)).collect()
    }

    // 個数など：割合がなければ lo〜hi の乱数、あれば full に割合をかけた値（lo 以上 limit 以下）
    fn size(&mut self, lo: i64, hi: i64, full: i64, limit: i64) -> i64 {
        match self.scale {
            None => self.int(lo, hi),
            Some(scale) => ((full as f64 * scale + 0.5).floor() as i64).max(lo).min(limit),
        }
    }

    // 並びの中の値など：割合がなければ lo〜hi、あれば full_lo〜full_hi の乱数
    fn value(&mut self, lo: i64, hi: i64, full_lo: i64, full_hi: i64) -> i64 {
        match self.scale {
            None => self.int(lo, hi),
            Some(_) => self.int(full_lo, full_hi),
        }
    }

    fn real_value(&mut self, lo: f64, hi: f64, full_lo: f64, full_hi: f64) -> String {
        match self.scale {
            None => self.real(lo, hi),
            Some(_) => self.real(full_lo, full_hi),
        }
    }

    // 文字列：割合があれば、長さは full に割合をかけた数
    fn text(&mut self, lo: i64, hi: i64, full: i64, chars: &[&str]) -> String {
        let len = self.size(lo, hi, full, full);
        self.string(len, len, chars)
    }

    // 並びの中の文字列：割合があれば、長さはいつも full
    fn word(&mut self, lo: i64, hi: i64, full: i64, chars: &[&str]) -> String {
        let len = self.value(lo, hi, full, full);
        self.string(len, len, chars)
    }
}";

const CPP_HELPERS: &str = "std::mt19937_64 rng;
// 大きさの割合（0 なら、小さな入力を作る）
double scale = 0;

// lo 以上 hi 以下の整数（hi が lo より小さければ lo）
long long rand_int(long long lo, long long hi) {
    if (hi <= lo) return lo;
    return std::uniform_int_distribution<long long>(lo, hi)(rng);
}

// lo 以上 hi 以下の、小数 2 桁の実数（文字で返す）
std::string rand_real(double lo, double hi) {
    long long v = rand_int(std::llround(lo * 100), std::llround(hi * 100));
    std::string sign = v < 0 ? \"-\" : \"\";
    if (v < 0) v = -v;
    std::string cents = std::to_string(v % 100);
    if (cents.size() < 2) cents = \"0\" + cents;
    return sign + std::to_string(v / 100) + \".\" + cents;
}

std::string pick(const std::vector<std::string>& items) {
    return items[rand_int(0, (long long)items.size() - 1)];
}

// 長さ lo〜hi の、chars の文字からなる文字列
std::string rand_string(long long lo, long long hi, const std::vector<std::string>& chars) {
    std::string s;
    long long len = rand_int(lo, hi);
    for (long long i = 0; i < len; i++) s += pick(chars);
    return s;
}

// 個数など：割合がなければ lo〜hi の乱数、あれば full に割合をかけた値（lo 以上 limit 以下）
long long rand_size(long long lo, long long hi, long long full, long long limit) {
    if (scale <= 0) return rand_int(lo, hi);
    return std::min(std::max((long long)std::floor((double)full * scale + 0.5), lo), limit);
}

// 並びの中の値など：割合がなければ lo〜hi、あれば full_lo〜full_hi の乱数
long long rand_value(long long lo, long long hi, long long full_lo, long long full_hi) {
    return scale <= 0 ? rand_int(lo, hi) : rand_int(full_lo, full_hi);
}

std::string rand_real_value(double lo, double hi, double full_lo, double full_hi) {
    return scale <= 0 ? rand_real(lo, hi) : rand_real(full_lo, full_hi);
}

// 文字列：割合があれば、長さは full に割合をかけた数
std::string rand_text(long long lo, long long hi, long long full, const std::vector<std::string>& chars) {
    long long len = rand_size(lo, hi, full, full);
    return rand_string(len, len, chars);
}

// 並びの中の文字列：割合があれば、長さはいつも full
std::string rand_word(long long lo, long long hi, long long full, const std::vector<std::string>& chars) {
    long long len = rand_value(lo, hi, full, full);
    return rand_string(len, len, chars);
}";

const PYTHON_HELPERS: &str = "rng = random.Random(int(sys.argv[1]) if len(sys.argv) > 1 else 0)


def read_scale():
    # 大きさの割合（なければ、小さな入力を作る）
    try:
        value = float(sys.argv[2])
    except (IndexError, ValueError):
        return None
    return value if value > 0 else None


scale = read_scale()


def rand_int(lo, hi):
    # lo 以上 hi 以下の整数（hi が lo より小さければ lo）
    return lo if hi <= lo else rng.randint(lo, hi)


def rand_real(lo, hi):
    # lo 以上 hi 以下の、小数 2 桁の実数（文字で返す）
    v = rand_int(round(lo * 100), round(hi * 100))
    return (\"-\" if v < 0 else \"\") + f\"{abs(v) // 100}.{abs(v) % 100:02d}\"


def pick(items):
    return items[rand_int(0, len(items) - 1)]


def rand_string(lo, hi, chars):
    # 長さ lo〜hi の、chars の文字からなる文字列
    return \"\".join(pick(chars) for _ in range(rand_int(lo, hi)))


def rand_size(lo, hi, full, limit):
    # 個数など：割合がなければ lo〜hi の乱数、あれば full に割合をかけた値（lo 以上 limit 以下）
    if scale is None:
        return rand_int(lo, hi)
    return min(max(int(full * scale + 0.5), lo), limit)


def rand_value(lo, hi, full_lo, full_hi):
    # 並びの中の値など：割合がなければ lo〜hi、あれば full_lo〜full_hi の乱数
    return rand_int(lo, hi) if scale is None else rand_int(full_lo, full_hi)


def rand_real_value(lo, hi, full_lo, full_hi):
    return rand_real(lo, hi) if scale is None else rand_real(full_lo, full_hi)


def rand_text(lo, hi, full, chars):
    # 文字列：割合があれば、長さは full に割合をかけた数
    size = rand_size(lo, hi, full, full)
    return rand_string(size, size, chars)


def rand_word(lo, hi, full, chars):
    # 並びの中の文字列：割合があれば、長さはいつも full
    size = rand_value(lo, hi, full, full)
    return rand_string(size, size, chars)";

// ファイルの頭（コメント・読み込み）と、定数のあとの部分・main の始まり・終わり
fn prelude(language: Language) -> &'static str {
    match language {
        Language::Rust => "#![allow(dead_code, unused_mut, unused_variables)]",
        Language::Cpp => {
            "#include <algorithm>\n#include <cmath>\n#include <cstdlib>\n#include <iostream>\n#include <random>\n#include <string>\n#include <vector>"
        }
        Language::Python => "import random\nimport sys",
    }
}

fn main_open(language: Language) -> &'static str {
    match language {
        Language::Rust => {
            "fn main() {\n    let seed: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);\n    let scale: Option<f64> = std::env::args().nth(2).and_then(|s| s.parse().ok()).filter(|scale| *scale > 0.0);\n    let mut rng = Rng::new(seed, scale);"
        }
        Language::Cpp => {
            "int main(int argc, char* argv[]) {\n    rng.seed(argc > 1 ? std::stoull(argv[1]) : 0ULL);\n    if (argc > 2) scale = std::atof(argv[2]);"
        }
        Language::Python => "def main():",
    }
}

fn main_close(language: Language) -> &'static str {
    match language {
        Language::Rust | Language::Cpp => "}",
        Language::Python => "\n\nmain()",
    }
}

// 1 つの値を作って変数に入れ、あとで使えるようにする
fn bind(out: &mut Out, var: &GenVar) {
    let language = out.language;
    let name = ident(language, &var.key, &var.name);
    let value = value_expr(out, var, None);
    let line = match language {
        Language::Rust => format!("let {name} = {value};"),
        Language::Cpp => {
            let ty = if var.kind == GenKind::Int {
                "long long"
            } else {
                "std::string"
            };
            format!("{ty} {name} = {value};")
        }
        Language::Python => format!("{name} = {value}"),
    };
    out.line(&line);
}

// 値の並びを 1 行に出す（values は式）
fn print_values(out: &mut Out, values: &[String]) {
    let line = match out.language {
        Language::Rust => format!(
            "println!(\"{}\", {});",
            vec!["{}"; values.len()].join(" "),
            values.join(", ")
        ),
        Language::Cpp => format!("std::cout << {} << '\\n';", values.join(" << ' ' << ")),
        Language::Python => format!("print({})", values.join(", ")),
    };
    out.line(&line);
}

// 同じ式を len 個、1 行に出す
fn print_row(out: &mut Out, len: &str, value: &str) {
    match out.language {
        Language::Rust => out.line(&format!(
            "println!(\"{{}}\", (0..{len}).map(|_| {value}.to_string()).collect::<Vec<_>>().join(\" \"));"
        )),
        Language::Cpp => {
            let k = format!("k{}", out.depth);
            out.line(&format!("for (long long {k} = 0; {k} < {len}; {k}++) {{"));
            out.depth += 1;
            out.line(&format!("if ({k} > 0) std::cout << ' ';"));
            out.line(&format!("std::cout << {value};"));
            out.depth -= 1;
            out.line("}");
            out.line("std::cout << '\\n';");
        }
        Language::Python => out.line(&format!("print(*[{value} for _ in range({len})])")),
    }
}

fn write_items(out: &mut Out, items: &[GenItem]) {
    let language = out.language;
    for item in items {
        match item {
            GenItem::Line(vars) => {
                for var in vars {
                    bind(out, var);
                }
                let names: Vec<String> = vars
                    .iter()
                    .map(|var| ident(language, &var.key, &var.name))
                    .collect();
                print_values(out, &names);
            }
            GenItem::Row { var, len } => {
                let value = value_expr(out, var, None);
                print_row(out, &len_expr(language, len), &value);
            }
            GenItem::Column { vars, len } => {
                let before = out.open_loop(&len_expr(language, len));
                let values: Vec<String> =
                    vars.iter().map(|var| value_expr(out, var, None)).collect();
                print_values(out, &values);
                out.close_loop(before);
            }
            GenItem::Grid {
                var,
                rows,
                cols,
                spaced,
            } => {
                let before = out.open_loop(&len_expr(language, rows));
                if *spaced {
                    let value = value_expr(out, var, None);
                    print_row(out, &len_expr(language, cols), &value);
                } else {
                    let value = value_expr(out, var, Some(cols));
                    print_values(out, &[value]);
                }
                out.close_loop(before);
            }
        }
    }
}

fn write_stop(out: &mut Out, stop: &Option<GenStop>) {
    match stop {
        None => {}
        Some(GenStop::Query(name)) => out.comment(&format!(
            "クエリ（{name} 個）は作っていません。ここに書き足してください"
        )),
        Some(GenStop::Cases) => {
            out.comment("テストケースの形式を読めませんでした。ここに書き足してください")
        }
        Some(GenStop::Unreadable { place, line }) => out.comment(&format!(
            "{place}の {line} 行目から先は読めませんでした。ここに書き足してください"
        )),
    }
}

// 定数（出てくる順。同じ名前は 1 度だけ）
fn constants(language: Language, shape: &Shape, fulls: &HashMap<String, Full>) -> Vec<String> {
    let mut vars: Vec<(&GenVar, bool)> = Vec::new();
    if let Some(var) = &shape.cases {
        vars.push((var, false));
    }
    for item in &shape.items {
        match item {
            GenItem::Line(list) | GenItem::Column { vars: list, .. } => {
                vars.extend(list.iter().map(|var| (var, false)))
            }
            GenItem::Row { var, .. } => vars.push((var, false)),
            GenItem::Grid { var, spaced, .. } => vars.push((var, !spaced)),
        }
    }
    let mut seen = HashSet::new();
    let mut lines = Vec::new();
    for (var, grid_row) in vars {
        if seen.insert(prefix(var)) {
            lines.extend(constants_of(language, var, grid_row, fulls));
        }
    }
    lines
}

// 形から生成器を書く
fn write(shape: &Shape, language: Language) -> String {
    let mut out = Out::new(language, full_sizes(shape));
    for line in header(language, &shape.unmet, None) {
        out.raw(&line);
    }
    out.raw(prelude(language));
    out.raw("");
    let constants = constants(language, shape, &out.fulls);
    for line in &constants {
        out.raw(line);
    }
    if !constants.is_empty() {
        out.raw("");
    }
    out.raw(helpers(language));
    out.raw("");
    if language == Language::Python {
        out.raw("");
    }
    out.raw(main_open(language));
    out.depth = 1;
    let start = out.statements;
    match &shape.cases {
        Some(cases) => {
            bind(&mut out, cases);
            let name = ident(language, &cases.key, &cases.name);
            print_values(&mut out, std::slice::from_ref(&name));
            let before = out.open_loop(&name);
            write_items(&mut out, &shape.items);
            write_stop(&mut out, &shape.stop);
            out.close_loop(before);
        }
        None => {
            write_items(&mut out, &shape.items);
            write_stop(&mut out, &shape.stop);
        }
    }
    if language == Language::Python && out.statements == start {
        out.line("pass");
    }
    out.depth = 0;
    out.raw(main_close(language));
    out.text()
}

// 形式を読めなかったときの生成器（seed を読む所と、書き足してくださいのコメントだけ）
fn bare(language: Language, reason: &str) -> String {
    let mut out = Out::new(language, HashMap::new());
    for line in header(language, &[], Some(reason)) {
        out.raw(&line);
    }
    out.raw(prelude(language));
    out.raw("");
    out.raw(helpers(language));
    out.raw("");
    if language == Language::Python {
        out.raw("");
    }
    out.raw(main_open(language));
    out.depth = 1;
    out.comment("ここに、seed から入力を作って出すコードを書き足してください");
    if language == Language::Python {
        out.line("pass");
    }
    out.depth = 0;
    out.raw(main_close(language));
    out.text()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problem::Sample;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    // 手で書いた問題文（実際の問題文は使わない。input_gen.rs のテストと同じ形）
    fn statement(input_pres: &[&str], constraints: &[&str]) -> String {
        let pres: String = input_pres
            .iter()
            .map(|pre| format!("<pre>{pre}</pre>"))
            .collect();
        let items: String = constraints
            .iter()
            .map(|c| format!("<li><var>{c}</var></li>"))
            .collect();
        format!(
            "<div class=\"part\"><section><h3>制約</h3><ul>{items}</ul></section></div>\
             <div class=\"part\"><section><h3>入力</h3><p>入力は以下の形式で与えられる。</p>{pres}</section></div>"
        )
    }

    fn problem(html: String) -> Problem {
        Problem {
            title: "偽の問題".to_string(),
            time_limit: "2 sec".to_string(),
            memory_limit: "1024 MiB".to_string(),
            statement_html: html,
            samples: Vec::new(),
        }
    }

    fn text(html: &str, language: Language) -> String {
        let (text, note) = generator(Some(&problem(html.to_string())), language);
        assert_eq!(note, None, "{text}");
        text
    }

    const ROW: &str =
        "<var>N</var>\n<var>A_1</var> <var>A_2</var> <var>\\ldots</var> <var>A_N</var>";
    const GRID: &str = "<var>H</var> <var>W</var>\n<var>S_{1,1}S_{1,2}\\ldots S_{1,W}</var>\n<var>\\vdots</var>\n<var>S_{H,1}S_{H,2}\\ldots S_{H,W}</var>";
    const CASES: &str = "<var>T</var>\n<var>\\text{case}_1</var>\n<var>\\text{case}_2</var>\n<var>\\vdots</var>\n<var>\\text{case}_T</var>";
    const QUERY: &str = "<var>N</var> <var>Q</var>\n<var>A_1</var> <var>\\ldots</var> <var>A_N</var>\n<var>\\text{query}_1</var>\n<var>\\text{query}_2</var>\n<var>\\vdots</var>\n<var>\\text{query}_Q</var>";
    const PAIRS: &str = "<var>N</var> <var>M</var>\n<var>X_1</var> <var>Y_1</var>\n<var>\\vdots</var>\n<var>X_M</var> <var>Y_M</var>";
    const MIXED: &str = "<var>N</var> <var>X</var>\n<var>S</var>\n<var>C</var>\n<var>A_1</var> <var>\\ldots</var> <var>A_N</var>";

    // AC35-01・02：値の範囲は頭の定数。長さに使う値は 下限〜下限+7、ほかの整数は下限が負なら −10〜10（F21 の 2）。横に制約の行
    #[test]
    fn writes_ranges_as_constants() {
        let html = statement(
            &[ROW],
            &[
                "1 \\leq N \\leq 2 \\times 10^5",
                "-10^9 \\leq A_i \\leq 10^9",
            ],
        );
        let rust = text(&html, Language::Rust);
        for line in [
            "const N_MIN: i64 = 1; // 「1 \\leq N \\leq 2 \\times 10^5」",
            "const N_MAX: i64 = 8;",
            "const A_MIN: i64 = -10; // 「-10^9 \\leq A_i \\leq 10^9」",
            "const A_MAX: i64 = 10;",
        ] {
            assert!(rust.contains(line), "{line}\n{rust}");
        }
        let cpp = text(&html, Language::Cpp);
        assert!(cpp.contains("const long long N_MIN = 1;"), "{cpp}");
        assert!(cpp.contains("const long long A_MAX = 10;"), "{cpp}");
        assert!(cpp.contains("std::mt19937_64"), "{cpp}");
        let python = text(&html, Language::Python);
        assert!(python.contains("N_MAX = 8\n"), "{python}");
        assert!(python.contains("A_MIN = -10  #"), "{python}");
        assert!(python.contains("random.Random("), "{python}");
        // Rust の乱数はファイルの中に書く（外部のクレートを使わない）
        assert!(
            rust.contains("xorshift64") && rust.contains("splitmix64"),
            "{rust}"
        );
        assert!(!rust.contains("use rand"), "{rust}");
    }

    // F21 の 2 の a〜c：上限の数が小さければその数まで（長さに使う値も）、下限が読めなければ 1〜10、「<」は 1 ずらす、
    // 上限が先に出てきた値ならその値まで
    #[test]
    fn narrows_ranges_by_upper_bounds() {
        let html = statement(
            &[
                "<var>N</var> <var>K</var> <var>M</var> <var>Y</var>\n<var>X_1</var> <var>\\ldots</var> <var>X_N</var>",
            ],
            &[
                "1 \\leq N \\leq 3",
                "2 \\leq K \\lt 5",
                "M \\leq 100",
                "-5 \\leq Y \\leq 5",
                "1 \\leq X_i \\leq N",
            ],
        );
        let rust = text(&html, Language::Rust);
        for line in [
            "const N_MIN: i64 = 1;",
            "const N_MAX: i64 = 3;",
            "const K_MIN: i64 = 2;",
            "const K_MAX: i64 = 4;",
            "const M_MIN: i64 = 1;",
            "const M_MAX: i64 = 10;",
            "const Y_MIN: i64 = -5;",
            "const Y_MAX: i64 = 5;",
            "const X_MIN: i64 = 1;",
            "const X_MAX: i64 = 10;",
            "X_MAX.min(n)",
        ] {
            assert!(rust.contains(line), "{line}\n{rust}");
        }
        assert!(text(&html, Language::Cpp).contains("std::min(X_MAX, N)"));
        assert!(text(&html, Language::Python).contains("min(X_MAX, N)"));
    }

    // AC35-04・F21 の 2 の d・e：文字の選択肢（「. または #」「… からなる」「… のいずれか」）。間なしの格子の行は W 文字
    #[test]
    fn reads_character_choices() {
        let grid = statement(
            &[GRID],
            &["1 \\leq H, W \\leq 10", "S_{i,j} は . または # である"],
        );
        let rust = text(&grid, Language::Rust);
        assert!(
            rust.contains("const S_CHARS: &[&str] = &[\".\", \"#\"];"),
            "{rust}"
        );
        assert!(rust.contains("rng.string(w, w, S_CHARS)"), "{rust}");
        let cpp = text(&grid, Language::Cpp);
        assert!(
            cpp.contains("const std::vector<std::string> S_CHARS = {\".\", \"#\"};"),
            "{cpp}"
        );
        let python = text(&grid, Language::Python);
        assert!(python.contains("S_CHARS = [\".\", \"#\"]"), "{python}");

        let made_of = statement(
            &["<var>S</var>\n<var>C</var>"],
            &["S は 0 と 1 からなる文字列", "C は L, R のいずれか"],
        );
        let rust = text(&made_of, Language::Rust);
        assert!(
            rust.contains("const S_CHARS: &[&str] = &[\"0\", \"1\"];"),
            "{rust}"
        );
        assert!(
            rust.contains("const C_CHARS: &[&str] = &[\"L\", \"R\"];"),
            "{rust}"
        );
        // 選択肢がなければ英小文字 a〜c。文字列の長さは 1〜8
        let plain = statement(&["<var>S</var>"], &["S は英小文字からなる文字列"]);
        let rust = text(&plain, Language::Rust);
        assert!(
            rust.contains("const S_CHARS: &[&str] = &[\"a\", \"b\", \"c\"];"),
            "{rust}"
        );
        assert!(rust.contains("const S_LEN_MIN: i64 = 1;"), "{rust}");
        assert!(rust.contains("const S_LEN_MAX: i64 = 8;"), "{rust}");
    }

    // AC35-06・F21 の 4：「相異なる」などの語を含む行と、値どうしの関係の行は「満たしていない制約」。先に出てきた値までの上限は満たす
    #[test]
    fn lists_unmet_constraints() {
        let html = statement(
            &[PAIRS],
            &[
                "2 \\leq N \\leq 10",
                "1 \\leq M \\leq 10",
                "1 \\leq X_i \\lt Y_i \\leq N",
                "(X_i, Y_i) は相異なる",
                "与えられるグラフは連結",
            ],
        );
        for language in [Language::Rust, Language::Cpp, Language::Python] {
            let text = text(&html, language);
            assert!(text.contains("満たしていない制約"), "{text}");
            for line in [
                "「1 \\leq X_i \\lt Y_i \\leq N」",
                "「(X_i, Y_i) は相異なる」",
                "「与えられるグラフは連結」",
            ] {
                assert!(text.contains(line), "{line}\n{text}");
            }
            let header: String = text.lines().take_while(|l| !l.contains("_MIN")).collect();
            assert!(!header.contains("「2 \\leq N \\leq 10」"), "{text}");
        }
        let row = statement(&[ROW], &["1 \\leq N \\leq 10", "1 \\leq A_i \\leq N"]);
        let rust = text(&row, Language::Rust);
        assert!(!rust.contains("- 「1 \\leq A_i \\leq N」"), "{rust}");
    }

    // AC35-05：複数のテストケースは T と各ケース
    #[test]
    fn writes_test_cases() {
        let html = statement(
            &[CASES, ROW],
            &[
                "1 \\leq T \\leq 10",
                "1 \\leq N \\leq 10",
                "1 \\leq A_i \\leq 10",
            ],
        );
        let rust = text(&html, Language::Rust);
        assert!(rust.contains("const T_MAX: i64 = 8;"), "{rust}");
        assert!(rust.contains("for _ in 0..t {"), "{rust}");
        let python = text(&html, Language::Python);
        assert!(python.contains("for _ in range(T):"), "{python}");
    }

    // AC35-07：クエリはその前まで作り、「書き足してください」のコメントを残す
    #[test]
    fn stops_before_queries() {
        let html = statement(
            &[QUERY, "<var>1</var> <var>x</var>"],
            &["1 \\leq N, Q \\leq 10", "1 \\leq A_i \\leq 10"],
        );
        for language in [Language::Rust, Language::Cpp, Language::Python] {
            let text = text(&html, language);
            assert!(text.contains("クエリ（Q 個）"), "{text}");
            assert!(text.contains("書き足してください"), "{text}");
            assert!(text.contains("Q_MAX"), "{text}");
        }
    }

    // F21 の 8：問題文がないときは、seed を読む所とコメントだけの生成器を作り、知らせる。作る中身は LF だけ（足す条件 b）
    #[test]
    fn writes_a_bare_generator_without_a_statement() {
        for language in [Language::Rust, Language::Cpp, Language::Python] {
            let (text, note) = generator(None, language);
            assert!(text.contains("書き足してください"), "{text}");
            assert!(note.is_some_and(|note| note.contains("問題文")));
            assert!(!text.contains('\r'));
        }
        let html = statement(&[MIXED], &["1 \\leq N \\leq 5"]);
        for language in [Language::Rust, Language::Cpp, Language::Python] {
            assert!(!text(&html, language).contains('\r'));
        }
    }

    // ---- 作った生成器を本当にコンパイルして動かす（F21 の 9。足す条件 c・d） ----

    // テストの一時フォルダ（テストの中で片づける）
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = std::env::temp_dir()
                .join(format!("atcoder-studio-gen-{name}-{}", std::process::id()));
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

    // 今ある上限の定数（limit）で動かし、0 で終われば (標準出力, 標準エラー)
    fn run(mut command: Command, dir: &Path, limit: Duration) -> (String, String) {
        command.current_dir(dir);
        let cancel = Arc::new(AtomicBool::new(false));
        let result = crate::process::run(
            command,
            None,
            &crate::process::Limits {
                time: Some(limit),
                output: crate::process::OUTPUT_LIMIT,
                memory: None,
            },
            &cancel,
            |_, _| {},
        )
        .unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&result.stderr).into_owned();
        assert!(
            matches!(result.outcome, crate::process::Outcome::Exited(0)),
            "{:?}\n{stderr}",
            result.outcome
        );
        (stdout, stderr)
    }

    // 偽の問題文と、出力の値の範囲の確かめ（行ごとの字句を受け取る）
    type Check = fn(&[Vec<String>]);

    fn numbers(line: &[String]) -> Vec<i64> {
        line.iter().map(|t| t.parse().unwrap()).collect()
    }

    fn cases() -> Vec<(&'static str, String, Check)> {
        vec![
            (
                "row",
                statement(
                    &[ROW],
                    &["1 \\leq N \\leq 10^5", "-10^9 \\leq A_i \\leq 10^9"],
                ),
                |lines| {
                    let n = numbers(&lines[0])[0];
                    assert!((1..=8).contains(&n), "{lines:?}");
                    let a = numbers(&lines[1]);
                    assert_eq!(a.len() as i64, n);
                    assert!(a.iter().all(|v| (-10..=10).contains(v)), "{lines:?}");
                },
            ),
            (
                "pairs",
                statement(
                    &[PAIRS],
                    &[
                        "2 \\leq N \\leq 10",
                        "1 \\leq M \\leq 10",
                        "1 \\leq X_i \\lt Y_i \\leq N",
                    ],
                ),
                |lines| {
                    let first = numbers(&lines[0]);
                    let (n, m) = (first[0], first[1]);
                    // N は長さに使わない値なので 2〜10（上限の 10 まで）、M は長さなので 1〜8
                    assert!((2..=10).contains(&n) && (1..=8).contains(&m), "{lines:?}");
                    assert_eq!(lines.len() as i64, 1 + m);
                    for line in &lines[1..] {
                        let xy = numbers(line);
                        assert!((1..n).contains(&xy[0]), "{lines:?}");
                        assert!((2..=n).contains(&xy[1]), "{lines:?}");
                    }
                },
            ),
            (
                "grid",
                statement(
                    &[GRID],
                    &["1 \\leq H, W \\leq 10", "S_{i,j} は . または # である"],
                ),
                |lines| {
                    let hw = numbers(&lines[0]);
                    assert_eq!(lines.len() as i64, 1 + hw[0]);
                    for line in &lines[1..] {
                        assert_eq!(line.len(), 1);
                        assert_eq!(line[0].len() as i64, hw[1]);
                        assert!(line[0].chars().all(|c| c == '.' || c == '#'), "{lines:?}");
                    }
                },
            ),
            (
                "cases",
                statement(
                    &[CASES, ROW],
                    &[
                        "1 \\leq T \\leq 10",
                        "1 \\leq N \\leq 10",
                        "1 \\leq A_i \\leq 10",
                    ],
                ),
                |lines| {
                    let t = numbers(&lines[0])[0];
                    assert!((1..=8).contains(&t), "{lines:?}");
                    assert_eq!(lines.len() as i64, 1 + 2 * t);
                },
            ),
            (
                "query",
                statement(
                    &[QUERY, "<var>1</var> <var>x</var>"],
                    &["1 \\leq N, Q \\leq 10", "1 \\leq A_i \\leq 10"],
                ),
                |lines| {
                    assert_eq!(lines.len(), 2, "{lines:?}");
                    let nq = numbers(&lines[0]);
                    assert_eq!(numbers(&lines[1]).len() as i64, nq[0]);
                },
            ),
            (
                "mixed",
                statement(
                    &[MIXED],
                    &[
                        "1 \\leq N \\leq 5",
                        "0 \\leq X \\leq 100",
                        "X は実数",
                        "S は英小文字からなる文字列",
                        "C は L, R のいずれか",
                        "|A_i| \\leq 5",
                    ],
                ),
                |lines| {
                    let x = &lines[0][1];
                    let (whole, cents) = x.split_once('.').unwrap();
                    assert_eq!(cents.len(), 2, "{x}");
                    assert!((0..=10).contains(&whole.parse::<i64>().unwrap()), "{x}");
                    assert!(!x.starts_with('-'), "{x}");
                    let s = &lines[1][0];
                    assert!((1..=8).contains(&s.len()) && s.chars().all(|c| "abc".contains(c)));
                    assert!(lines[2][0] == "L" || lines[2][0] == "R", "{lines:?}");
                    assert!(numbers(&lines[3]).iter().all(|v| (-5..=5).contains(v)));
                },
            ),
        ]
    }

    const SEEDS: [u64; 5] = [0, 1, 2, 12345, u64::MAX];

    // 出力が形式どおり（Python の入力のコードの、行の分かれ方まで見る確かめで読める）で、範囲の中か
    fn check_output(name: &str, html: &str, output: &str, check: Check) {
        // Windows の C++・Python の出力は CRLF の見込み（F21 の 10）。確かめる前に LF にする
        let output = output.replace("\r\n", "\n");
        let generated = crate::input_gen::generate_for(
            html,
            &[Sample {
                input: output.clone(),
                output: String::new(),
            }],
            Language::Python,
        )
        .unwrap();
        assert_eq!(
            generated.samples_matched, 1,
            "{name}\n{output}\n{:?}",
            generated.notes
        );
        let lines: Vec<Vec<String>> = output
            .lines()
            .map(|line| line.split_whitespace().map(str::to_string).collect())
            .collect();
        check(&lines);
    }

    fn rustc() -> Option<PathBuf> {
        let name = format!("rustc{}", std::env::consts::EXE_SUFFIX);
        crate::toolchain::find_cargo()
            .map(|cargo| cargo.with_file_name(&name))
            .filter(|path| path.is_file())
    }

    #[test]
    fn runs_rust_generators() {
        let Some(rustc) = rustc() else {
            eprintln!("rustc がないので飛ばします");
            return;
        };
        let dir = TempDir::new("rust");
        for (name, html, check) in cases() {
            let source = text(&html, Language::Rust);
            std::fs::write(dir.0.join(format!("{name}.rs")), &source).unwrap();
            let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
            let mut build = crate::process::command(&rustc);
            build.args([
                "--edition",
                "2024",
                "-C",
                "debuginfo=0",
                "-o",
                &exe,
                &format!("{name}.rs"),
            ]);
            let (_, stderr) = run(build, &dir.0, crate::cpp::SYNTAX_LIMIT);
            assert!(!stderr.contains("warning"), "{name}\n{stderr}");
            for seed in SEEDS {
                let mut program = crate::process::command(dir.0.join(&exe));
                program.arg(seed.to_string());
                let (output, _) = run(program, &dir.0, crate::process::RUN_TIME_LIMIT);
                check_output(name, &html, &output, check);
            }
        }
    }

    // C++ のコンパイラ（Windows は PATH と決まった場所の g++.exe、ほかはアプリと同じ g++-15）
    fn gpp() -> Option<PathBuf> {
        #[cfg(windows)]
        let found = crate::cpp::local_gpp_for_test();
        #[cfg(not(windows))]
        let found = crate::cpp::find_compiler(&crate::cpp::CppSettings::default()).ok();
        found
    }

    #[test]
    fn runs_cpp_generators() {
        let Some(gpp) = gpp() else {
            eprintln!("g++ がないので飛ばします");
            return;
        };
        let dir = TempDir::new("cpp");
        for (name, html, check) in cases() {
            let source = text(&html, Language::Cpp);
            std::fs::write(dir.0.join(format!("{name}.cpp")), &source).unwrap();
            let exe = PathBuf::from(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            let mut build = crate::process::command(&gpp);
            // 提出用と同じ引数（ランダムテストの example のビルドと同じ。D-212）に、clangd の注意と同じ -Wall -Wextra を足す
            build.args(crate::cpp::build_args_for(
                &format!("{name}.cpp"),
                &exe,
                &crate::cpp::CppSettings::default(),
            ));
            build.args(["-Wall", "-Wextra"]);
            let (_, stderr) = run(build, &dir.0, crate::cpp::SYNTAX_LIMIT);
            assert!(!stderr.contains("warning"), "{name}\n{stderr}");
            for seed in SEEDS {
                let mut program = crate::process::command(dir.0.join(&exe));
                program.arg(seed.to_string());
                let (output, _) = run(program, &dir.0, crate::process::RUN_TIME_LIMIT);
                check_output(name, &html, &output, check);
            }
        }
    }

    #[test]
    fn runs_python_generators() {
        let Some(python) = crate::python::interpreters_for_test()
            .into_iter()
            .find(|(kind, _)| *kind == crate::python::Interpreter::Cpython)
            .map(|(_, path)| path)
        else {
            eprintln!("CPython がないので飛ばします");
            return;
        };
        let dir = TempDir::new("python");
        for (name, html, check) in cases() {
            let source = text(&html, Language::Python);
            std::fs::write(dir.0.join(format!("{name}.py")), &source).unwrap();
            for seed in SEEDS {
                let mut program = crate::process::command(&python);
                program.args(["-I", "-B", &format!("{name}.py"), &seed.to_string()]);
                let (output, _) = run(program, &dir.0, crate::process::RUN_TIME_LIMIT);
                check_output(name, &html, &output, check);
            }
        }
    }

    // ---- 大きさの割合（2 つ目の引数。Phase 43。F33 の 1・2・足す条件 b） ----

    // 偽の問題文と、割合 1 の大きさ（字句の列に対する確かめ）。割合 1/128 と 1/2 では、個数が割合どおりになるかを見る
    fn full_constant(source: &str, name: &str) -> i64 {
        let start = source
            .find(&format!("{name}: i64 = "))
            .unwrap_or_else(|| panic!("{name}\n{source}"));
        let rest = &source[start + name.len() + ": i64 = ".len()..];
        rest[..rest.find(';').unwrap()].parse().unwrap()
    }

    #[test]
    fn decides_full_sizes_from_constraints() {
        let rust = |pres: &[&str], constraints: &[&str]| {
            text(&statement(pres, constraints), Language::Rust)
        };
        // 個数と 1 つの値は制約の上限、並びの中の値は制約の範囲いっぱい
        let row = rust(
            &[ROW],
            &[
                "1 \\leq N \\leq 2 \\times 10^5",
                "-10^9 \\leq A_i \\leq 10^9",
            ],
        );
        assert_eq!(full_constant(&row, "N_FULL"), 200_000);
        assert_eq!(full_constant(&row, "A_FULL_MIN"), -1_000_000_000);
        assert_eq!(full_constant(&row, "A_FULL_MAX"), 1_000_000_000);
        assert!(!row.contains("仮の値"), "{row}");
        // 上限を読めない個数は仮の値（コメントに書く）
        let unknown = rust(&[ROW], &["1 \\leq A_i \\leq 5"]);
        assert_eq!(full_constant(&unknown, "N_FULL"), 100_000);
        assert!(unknown.contains("仮の値"), "{unknown}");
        // 表はますの数が 10^6 を超えない所まで
        let grid = rust(
            &[GRID],
            &["1 \\leq H, W \\leq 10^5", "S_{i,j} は . または # である"],
        );
        assert_eq!(full_constant(&grid, "H_FULL"), 1000);
        assert_eq!(full_constant(&grid, "W_FULL"), 1000);
        assert!(grid.contains("小さくしています"), "{grid}");
        // 文字列：|S| の上限。なければ仮の値
        let string = rust(
            &["<var>S</var>"],
            &["1 \\leq |S| \\leq 300", "S は英小文字からなる文字列"],
        );
        assert_eq!(full_constant(&string, "S_LEN_FULL"), 300);
        let string = rust(&["<var>S</var>"], &["S は英小文字からなる文字列"]);
        assert_eq!(full_constant(&string, "S_LEN_FULL"), 100_000);
    }

    #[test]
    fn decides_full_sizes_of_test_cases() {
        let rust = |body: &str, constraints: &[&str]| {
            text(&statement(&[CASES, body], constraints), Language::Rust)
        };
        // 「総和」がある：ケースは下限の数にして、中を大きくする
        let sum = rust(
            ROW,
            &[
                "1 \\leq T \\leq 10^5",
                "1 \\leq N \\leq 2 \\times 10^5",
                "N の総和は 2 \\times 10^5 以下",
            ],
        );
        assert_eq!(full_constant(&sum, "T_FULL_MAX"), 1);
        assert_eq!(full_constant(&sum, "N_FULL"), 200_000);
        // 「総和」がない：ケースの数は上限のまま、中を大きくする
        let fixed = rust(ROW, &["1 \\leq T \\leq 100", "1 \\leq N \\leq 1000"]);
        assert_eq!(full_constant(&fixed, "T_FULL_MAX"), 100);
        assert_eq!(full_constant(&fixed, "N_FULL"), 1000);
        // 足す条件 b：10^6 は、ケースの数 × 中の大きさ
        let capped = rust(ROW, &["1 \\leq T \\leq 100", "1 \\leq N \\leq 10^5"]);
        assert_eq!(full_constant(&capped, "T_FULL_MAX"), 100);
        assert_eq!(full_constant(&capped, "N_FULL"), 10_000);
        // 中に個数がない：ケースの数を変え、中の値は範囲いっぱい
        let scalars = rust(
            "<var>A</var> <var>B</var>",
            &["1 \\leq T \\leq 2 \\times 10^5", "1 \\leq A, B \\leq 10^9"],
        );
        assert_eq!(full_constant(&scalars, "T_FULL"), 200_000);
        assert_eq!(full_constant(&scalars, "A_FULL_MAX"), 1_000_000_000);
    }

    // 割合を渡したときの確かめ：N（1 行目の頭）と、値の数
    type Scaled = (&'static str, String, fn(f64, &[Vec<String>]));

    fn scaled_cases() -> Vec<Scaled> {
        fn part(full: f64, scale: f64) -> i64 {
            ((full * scale).round() as i64).max(1)
        }
        vec![
            (
                "scaled_row",
                statement(
                    &[
                        "<var>N</var> <var>K</var>\n<var>A_1</var> <var>\\ldots</var> <var>A_N</var>",
                    ],
                    &[
                        "1 \\leq N \\leq 3000",
                        "1 \\leq K \\leq N",
                        "10^8 \\leq A_i \\leq 10^9",
                    ],
                ),
                |scale, lines| {
                    let n = part(3000.0, scale);
                    // K の上限は N なので、K も同じ割合で大きくなる
                    assert_eq!(numbers(&lines[0]), vec![n, n]);
                    let a = numbers(&lines[1]);
                    assert_eq!(a.len() as i64, n);
                    assert!(a.iter().all(|v| (100_000_000..=1_000_000_000).contains(v)));
                },
            ),
            (
                "scaled_grid",
                statement(
                    &[GRID],
                    &["1 \\leq H, W \\leq 200", "S_{i,j} は . または # である"],
                ),
                |scale, lines| {
                    let n = part(200.0, scale);
                    assert_eq!(numbers(&lines[0]), vec![n, n]);
                    assert_eq!(lines.len() as i64, 1 + n);
                    assert!(lines[1..].iter().all(|line| line[0].len() as i64 == n));
                },
            ),
            (
                "scaled_cases",
                statement(
                    &[CASES, "<var>S</var>\n<var>X</var>"],
                    &[
                        "2 \\leq T \\leq 10",
                        "S は英小文字からなる文字列",
                        "1 \\leq |S| \\leq 500",
                        "S の長さの総和は 1000 以下",
                        "0 \\leq X \\leq 100",
                        "X は実数",
                    ],
                ),
                |scale, lines| {
                    assert_eq!(numbers(&lines[0]), vec![2]);
                    assert_eq!(lines.len(), 5);
                    assert_eq!(lines[1][0].len() as i64, part(500.0, scale));
                    let x: f64 = lines[2][0].parse().unwrap();
                    assert!((0.0..=100.0).contains(&x));
                },
            ),
        ]
    }

    const SCALES: [&str; 3] = ["0.0078125", "0.5", "1"];

    fn lines_of(output: &str) -> Vec<Vec<String>> {
        output
            .lines()
            .map(|line| line.split_whitespace().map(str::to_string).collect())
            .collect()
    }

    // 言語ごとに、作って動かす。run_one は（名前・引数）から標準出力を返す
    fn check_scaled(
        name: &str,
        check: fn(f64, &[Vec<String>]),
        run_one: &dyn Fn(&[&str]) -> String,
    ) {
        for scale in SCALES {
            let output = run_one(&["7", scale]);
            check(scale.parse().unwrap(), &lines_of(&output));
            // 同じ seed と割合なら同じ入力
            assert_eq!(output, run_one(&["7", scale]), "{name} {scale}");
        }
        // 読めない割合は、渡さないときと同じ
        assert_eq!(run_one(&["7", "x"]), run_one(&["7"]), "{name}");
    }

    // 直す前の雛形の出力（fixtures/gen_template/outputs.json。Phase 43 の T3 で、直す前の雛形から控えたもの）。AC43-03
    fn outputs_before(language: &str, name: &str, seed: u64) -> String {
        let seed = seed.to_string();
        let all: Vec<serde_json::Value> = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/gen_template/outputs.json"
        )))
        .unwrap();
        all.iter()
            .find(|item| {
                item["language"] == language && item["name"] == name && item["seed"] == seed
            })
            .and_then(|item| item["output"].as_str())
            .unwrap()
            .to_string()
    }

    #[test]
    fn scales_rust_generators_and_keeps_the_old_outputs() {
        let Some(rustc) = rustc() else {
            eprintln!("rustc がないので飛ばします");
            return;
        };
        let dir = TempDir::new("rust-scale");
        let build = |name: &str, html: &str| {
            std::fs::write(dir.0.join(format!("{name}.rs")), text(html, Language::Rust)).unwrap();
            let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
            let mut build = crate::process::command(&rustc);
            build.args(["--edition", "2024", "-o", &exe, &format!("{name}.rs")]);
            let (_, stderr) = run(build, &dir.0, crate::cpp::SYNTAX_LIMIT);
            assert!(!stderr.contains("warning"), "{name}\n{stderr}");
            dir.0.join(exe)
        };
        let output = |exe: &Path, args: &[&str]| {
            let mut program = crate::process::command(exe);
            program.args(args);
            run(program, &dir.0, crate::process::RUN_TIME_LIMIT).0
        };
        for (name, html, _) in cases() {
            let exe = build(name, &html);
            for seed in SEEDS {
                assert_eq!(
                    output(&exe, &[&seed.to_string()]),
                    outputs_before("rust", name, seed),
                    "{name} {seed}"
                );
            }
        }
        for (name, html, check) in scaled_cases() {
            let exe = build(name, &html);
            check_scaled(name, check, &|args| output(&exe, args));
        }
    }

    #[test]
    fn scales_python_generators_and_keeps_the_old_outputs() {
        let Some(python) = crate::python::interpreters_for_test()
            .into_iter()
            .find(|(kind, _)| *kind == crate::python::Interpreter::Cpython)
            .map(|(_, path)| path)
        else {
            eprintln!("CPython がないので飛ばします");
            return;
        };
        let dir = TempDir::new("python-scale");
        let output = |name: &str, args: &[&str]| {
            let mut program = crate::process::command(&python);
            program.args(["-I", "-B", &format!("{name}.py")]);
            program.args(args);
            run(program, &dir.0, crate::process::RUN_TIME_LIMIT)
                .0
                .replace("\r\n", "\n")
        };
        let write = |name: &str, html: &str| {
            std::fs::write(
                dir.0.join(format!("{name}.py")),
                text(html, Language::Python),
            )
            .unwrap();
        };
        for (name, html, _) in cases() {
            write(name, &html);
            for seed in SEEDS {
                assert_eq!(
                    output(name, &[&seed.to_string()]),
                    outputs_before("python", name, seed),
                    "{name} {seed}"
                );
            }
        }
        for (name, html, check) in scaled_cases() {
            write(name, &html);
            check_scaled(name, check, &|args| output(name, args));
        }
    }

    // C++ の乱数の範囲の決め方は、標準ライブラリによって違ってよいので、直す前の雛形そのもの（fixtures）を同じコンパイラで作って比べる
    #[test]
    fn scales_cpp_generators_and_keeps_the_old_outputs() {
        let Some(gpp) = gpp() else {
            eprintln!("g++ がないので飛ばします");
            return;
        };
        let dir = TempDir::new("cpp-scale");
        let build = |name: &str, source: &str| {
            std::fs::write(dir.0.join(format!("{name}.cpp")), source).unwrap();
            let exe = PathBuf::from(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            let mut build = crate::process::command(&gpp);
            build.args(crate::cpp::build_args_for(
                &format!("{name}.cpp"),
                &exe,
                &crate::cpp::CppSettings::default(),
            ));
            build.args(["-Wall", "-Wextra"]);
            let (_, stderr) = run(build, &dir.0, crate::cpp::SYNTAX_LIMIT);
            assert!(!stderr.contains("warning"), "{name}\n{stderr}");
            dir.0.join(exe)
        };
        let output = |exe: &Path, args: &[&str]| {
            let mut program = crate::process::command(exe);
            program.args(args);
            run(program, &dir.0, crate::process::RUN_TIME_LIMIT)
                .0
                .replace("\r\n", "\n")
        };
        let before = [
            (
                "mixed",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/fixtures/gen_template/mixed.cpp"
                )),
            ),
            (
                "pairs",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/fixtures/gen_template/pairs.cpp"
                )),
            ),
        ];
        for (name, html, _) in cases() {
            let Some((_, old)) = before.iter().find(|(before, _)| *before == name) else {
                continue;
            };
            let old = build(&format!("old_{name}"), old);
            let new = build(name, &text(&html, Language::Cpp));
            for seed in SEEDS {
                let seed = seed.to_string();
                assert_eq!(
                    output(&new, &[&seed]),
                    output(&old, &[&seed]),
                    "{name} {seed}"
                );
            }
        }
        for (name, html, check) in scaled_cases() {
            let exe = build(name, &text(&html, Language::Cpp));
            check_scaled(name, check, &|args| output(&exe, args));
        }
    }
}
