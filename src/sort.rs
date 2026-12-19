use std::cmp::Ordering; // 比较结果枚举：Less / Equal / Greater

// 按第 idx 列对 (源行号, 整行数据) 列表排序。slice::sort_by 是稳定排序：键相等的行保持原有相对顺序
// 【可优化】参数写成 &mut [(usize, Vec<String>)] 更通用（clippy: ptr_arg），调用处无需改动
pub fn stable_sort(rows: &mut Vec<(usize, Vec<String>)>, idx: usize) {
    rows.sort_by(|a, b| {
        // 取出两行在排序列上的文本；该行没有这一列（行比表头短）时按空串处理，并去掉首尾空白
        let av = a.1.get(idx).map(|s| s.trim()).unwrap_or("");
        let bv = b.1.get(idx).map(|s| s.trim()).unwrap_or("");
        // 先看是否为空：空值一律排在最后
        match (av.is_empty(), bv.is_empty()) {
            (true, false) => Ordering::Greater, // a 为空、b 非空：a 排后面
            (false, true) => Ordering::Less,    // a 非空、b 为空：a 排前面
            // 两者都空，或都非空：进入真正的比较
            _ => match (av.parse::<f64>(), bv.parse::<f64>()) {
                // 两边都能解析成数字：按数值大小比较（所以 "2" 排在 "10" 前面）
                // 【BUG 隐患】"nan" 也能被解析为 NaN，partial_cmp 返回 None，被当作 Equal，破坏比较的传递性
                // !!!这个问题能解决吗？先判断NaN?
                (Ok(x), Ok(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
                // 只要有一边不是数字：忽略大小写按字符串字典序比较
                // 【BUG 隐患】数字与文字混排时，“数值比较”和“字符串比较”混用，不构成全序
                //   例："9"<"10"（数值）、"10"<"1a"（字符串）、"1a"<"9"（字符串）形成环；
                //   Rust 1.81+ 的 sort_by 检测到不一致的比较函数可能 panic（本项目 panic="abort"，会直接崩溃）
                // !!!这个问题怎么解决呢？让用户指定排序列只能用全数字的列？
                // 【可优化】每次比较都 to_lowercase() 分配新字符串，数据量大时较慢，可预先计算排序键
                // !!!帮我优化
                _ => av.to_lowercase().cmp(&bv.to_lowercase()),
            },
        }
    });
}
