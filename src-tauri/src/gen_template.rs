// ランダムテストの生成器の雛形（Phase 35。元の版の D-259。docs/windows-features-plan.md 18 章・F21）
//
// 問題文の「入力」の形式（input_gen.rs の read_shape）どおりに、seed（1 つ目の引数）から小さな入力を作る生成器を、
// Rust・C++・Python で書く。値の範囲はファイルの頭の定数にし、横に制約の行を書く（F21 の 2）。
// 乱数は、Rust はファイルの中に書く xorshift64（seed を splitmix64 で混ぜる）、C++ は std::mt19937_64、Python は random.Random（F21 の 3）。
// 「相異なる」などの制約は満たさず、頭のコメントに「満たしていない制約」として書く（F21 の 4）。
// クエリ・読めない行は、そこまで作って「書き足してください」のコメントを残す。作る中身の改行は LF だけ

use std::collections::HashSet;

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

// ---- 名前 ----

// 生成器の中の名前（ぶつかると困るもの）
const RUST_RESERVED: &[&str] = &["rng", "seed", "main", "std", "Rng"];
const CPP_RESERVED: &[&str] = &[
    "rng",
    "seed",
    "main",
    "std",
    "argc",
    "argv",
    "rand_int",
    "rand_real",
    "rand_string",
    "pick",
];
const PYTHON_RESERVED: &[&str] = &[
    "rng",
    "main",
    "random",
    "sys",
    "rand_int",
    "rand_real",
    "rand_string",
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
    var.name
        .chars()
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
}

impl Out {
    fn new(language: Language) -> Out {
        Out {
            language,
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
fn value_expr(language: Language, var: &GenVar, cols: Option<&GenLen>) -> String {
    let p = prefix(var);
    let call = |rust: &str, other: &str, args: String| match language {
        Language::Rust => format!("rng.{rust}({args})"),
        Language::Cpp | Language::Python => format!("{other}({args})"),
    };
    match var.kind {
        GenKind::Int => {
            let hi = match &var.cap {
                None => format!("{p}_MAX"),
                Some(cap) => {
                    let name = ident(language, &cap.key, &cap.name);
                    let limit = match cap.offset {
                        0 => name,
                        k if k > 0 => format!("{name} + {k}"),
                        k => format!("{name} - {}", -k),
                    };
                    match language {
                        Language::Rust => format!("{p}_MAX.min({limit})"),
                        Language::Cpp => format!("std::min({p}_MAX, {limit})"),
                        Language::Python => format!("min({p}_MAX, {limit})"),
                    }
                }
            };
            call("int", "rand_int", format!("{p}_MIN, {hi}"))
        }
        GenKind::Real => call("real", "rand_real", format!("{p}_MIN, {p}_MAX")),
        GenKind::Char => call("pick", "pick", format!("{p}_CHARS")),
        GenKind::Str if !single_chars(var) => call("pick", "pick", format!("{p}_CHOICES")),
        GenKind::Str => match cols {
            Some(cols) => {
                let w = len_expr(language, cols);
                call("string", "rand_string", format!("{w}, {w}, {p}_CHARS"))
            }
            None => call(
                "string",
                "rand_string",
                format!("{p}_LEN_MIN, {p}_LEN_MAX, {p}_CHARS"),
            ),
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
fn constants_of(language: Language, var: &GenVar, grid_row: bool) -> Vec<String> {
    let p = prefix(var);
    let comment = var.comment.as_deref().map(quote);
    let comment = comment.as_deref();
    match var.kind {
        GenKind::Int => {
            let (lo, hi) = int_range(var);
            let cap = var
                .cap
                .as_ref()
                .map(|cap| format!("（さらに {} を超えないようにしています）", cap.name));
            vec![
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
            ]
        }
        GenKind::Real => {
            let (lo, hi) = real_range(var);
            vec![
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
            ]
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
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        Rng(if z == 0 { 0x9E37_79B9_7F4A_7C15 } else { z })
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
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
}";

const CPP_HELPERS: &str = "std::mt19937_64 rng;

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
}";

const PYTHON_HELPERS: &str = "rng = random.Random(int(sys.argv[1]) if len(sys.argv) > 1 else 0)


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
    return \"\".join(pick(chars) for _ in range(rand_int(lo, hi)))";

// ファイルの頭（コメント・読み込み）と、定数のあとの部分・main の始まり・終わり
fn prelude(language: Language) -> &'static str {
    match language {
        Language::Rust => "#![allow(dead_code, unused_mut, unused_variables)]",
        Language::Cpp => {
            "#include <algorithm>\n#include <cmath>\n#include <iostream>\n#include <random>\n#include <string>\n#include <vector>"
        }
        Language::Python => "import random\nimport sys",
    }
}

fn main_open(language: Language) -> &'static str {
    match language {
        Language::Rust => {
            "fn main() {\n    let seed: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);\n    let mut rng = Rng::new(seed);"
        }
        Language::Cpp => {
            "int main(int argc, char* argv[]) {\n    rng.seed(argc > 1 ? std::stoull(argv[1]) : 0ULL);"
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
    let value = value_expr(language, var, None);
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
                print_row(
                    out,
                    &len_expr(language, len),
                    &value_expr(language, var, None),
                );
            }
            GenItem::Column { vars, len } => {
                let before = out.open_loop(&len_expr(language, len));
                let values: Vec<String> = vars
                    .iter()
                    .map(|var| value_expr(language, var, None))
                    .collect();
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
                    print_row(
                        out,
                        &len_expr(language, cols),
                        &value_expr(language, var, None),
                    );
                } else {
                    print_values(out, &[value_expr(language, var, Some(cols))]);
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
fn constants(language: Language, shape: &Shape) -> Vec<String> {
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
            lines.extend(constants_of(language, var, grid_row));
        }
    }
    lines
}

// 形から生成器を書く
fn write(shape: &Shape, language: Language) -> String {
    let mut out = Out::new(language);
    for line in header(language, &shape.unmet, None) {
        out.raw(&line);
    }
    out.raw(prelude(language));
    out.raw("");
    let constants = constants(language, shape);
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
    let mut out = Out::new(language);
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
}
