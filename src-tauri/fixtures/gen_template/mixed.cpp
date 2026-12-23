// ランダムテストの生成器の雛形（AtCoder Studio が問題文の「入力」の形式から作りました）
// seed（1 つ目の引数）から小さな入力を作り、標準出力に出します。値の範囲は下の定数で直せます。
//
// 満たしていない制約：見つかりませんでした（決まった語と、値どうしの関係だけを見ています）
#include <algorithm>
#include <cmath>
#include <iostream>
#include <random>
#include <string>
#include <vector>

const long long N_MIN = 1; // 「1 \leq N \leq 5」
const long long N_MAX = 5;
const double X_MIN = 0.0; // 「0 \leq X \leq 100」
const double X_MAX = 10.0;
const std::vector<std::string> S_CHARS = {"a", "b", "c"};
const long long S_LEN_MIN = 1;
const long long S_LEN_MAX = 8;
const std::vector<std::string> C_CHARS = {"L", "R"}; // 「C は L, R のいずれか」
const long long A_MIN = -5; // 「|A_i| \leq 5」
const long long A_MAX = 5;

std::mt19937_64 rng;

// lo 以上 hi 以下の整数（hi が lo より小さければ lo）
long long rand_int(long long lo, long long hi) {
    if (hi <= lo) return lo;
    return std::uniform_int_distribution<long long>(lo, hi)(rng);
}

// lo 以上 hi 以下の、小数 2 桁の実数（文字で返す）
std::string rand_real(double lo, double hi) {
    long long v = rand_int(std::llround(lo * 100), std::llround(hi * 100));
    std::string sign = v < 0 ? "-" : "";
    if (v < 0) v = -v;
    std::string cents = std::to_string(v % 100);
    if (cents.size() < 2) cents = "0" + cents;
    return sign + std::to_string(v / 100) + "." + cents;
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

int main(int argc, char* argv[]) {
    rng.seed(argc > 1 ? std::stoull(argv[1]) : 0ULL);
    long long N = rand_int(N_MIN, N_MAX);
    std::string X = rand_real(X_MIN, X_MAX);
    std::cout << N << ' ' << X << '\n';
    std::string S = rand_string(S_LEN_MIN, S_LEN_MAX, S_CHARS);
    std::cout << S << '\n';
    std::string C = pick(C_CHARS);
    std::cout << C << '\n';
    for (long long k1 = 0; k1 < N; k1++) {
        if (k1 > 0) std::cout << ' ';
        std::cout << rand_int(A_MIN, A_MAX);
    }
    std::cout << '\n';
}
