// 排序键：(类别, 数值键, 文本键)。类别 0 = 数字，1 = 文字，2 = 空值；按元组从左到右比较，
// 因此始终是 数字 < 文字 < 空值，且同类内部有确定的大小关系 —— 这是一个真正的全序，
// 不会再出现“数值比较与字符串比较混用导致的循环”，也就不会触发 sort 的 panic
type SortKey = (u8, u64, String);

// 把 f64 映射成可按无符号整数大小比较的 u64，使整数大小顺序 = 数值大小顺序
// （与 f64::total_cmp 的思路相同；调用前已确保是有限数）
fn f64_to_ordered_bits(x: f64) -> u64 {
    let bits = (x + 0.0).to_bits(); // 加 0.0 把 -0.0 规范成 0.0，让 "0" 与 "-0" 视为相等
    if bits >> 63 == 1 {
        !bits // 负数：全部取反，数值越小（越负）结果越小
    } else {
        bits | (1u64 << 63) // 非负数：最高位置 1，保证排在所有负数之后
    }
}

// 计算某一行在排序列上的排序键
fn sort_key(row: &(usize, Vec<String>), idx: usize) -> SortKey {
    // 取排序列文本；该行没有这一列（行比表头短）时按空串处理，并去掉首尾空白
    let s = row.1.get(idx).map(|s| s.trim()).unwrap_or("");
    // 空值一律排在最后
    if s.is_empty() {
        return (2, 0, String::new());
    }
    match s.parse::<f64>() {
        // 能解析成【有限】数字：按数值排序（"2" 排在 "10" 前面）
        Ok(x) if x.is_finite() => (0, f64_to_ordered_bits(x), String::new()),
        // 其他（包括 "nan"、"inf" 这类能被解析但不是有限数的文本）一律当作文字，忽略大小写比较
        _ => (1, 0, s.to_lowercase()),
    }
}

// 按第 idx 列对 (源行号, 整行数据) 列表排序
// sort_by_cached_key 是稳定排序（键相等的行保持原有相对顺序），并且每行只计算一次排序键，
// 避免了原先每次比较都 to_lowercase() / parse() 的重复开销
pub fn stable_sort(rows: &mut [(usize, Vec<String>)], idx: usize) {
    rows.sort_by_cached_key(|r| sort_key(r, idx));
}
