// ランダムテストの生成器の雛形（AtCoder Studio が問題文の「入力」の形式から作りました）
// seed（1 つ目の引数）から小さな入力を作り、標準出力に出します。値の範囲は下の定数で直せます。
//
// 満たしていない制約（必要なら直してください）：
// - 「1 \leq X_i \lt Y_i \leq N」
#include <algorithm>
#include <cmath>
#include <iostream>
#include <random>
#include <string>
#include <vector>

const long long N_MIN = 2; // 「2 \leq N \leq 10」
const long long N_MAX = 10;
const long long M_MIN = 1; // 「1 \leq M \leq 10」
const long long M_MAX = 8;
const long long X_MIN = 1; // 「1 \leq X_i \lt Y_i \leq N」
const long long X_MAX = 10; // （さらに N を超えないようにしています）
const long long Y_MIN = 2; // 「1 \leq X_i \lt Y_i \leq N」
const long long Y_MAX = 11; // （さらに N を超えないようにしています）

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
    long long M = rand_int(M_MIN, M_MAX);
    std::cout << N << ' ' << M << '\n';
    for (long long k1 = 0; k1 < M; k1++) {
        std::cout << rand_int(X_MIN, std::min(X_MAX, N - 1)) << ' ' << rand_int(Y_MIN, std::min(Y_MAX, N)) << '\n';
    }
}
