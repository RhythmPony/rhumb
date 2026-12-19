use crate::error::{Result, RhumbError};
use regex::Regex; // 正则表达式
use std::sync::LazyLock; // 惰性静态变量（Rust 1.80+）：第一次使用时才初始化，之后一直复用，不会每次解析都重新编译正则 // 引入错误类型与 Result 别名

// ---- 各种坐标写法对应的正则（放在模块最上方作为静态常量，全程只编译一次）----
// 数字一律写成 [0-9]，不用 \d：\d 会匹配全角数字等所有 Unicode 数字，它们无法被 f64 解析（旧版会因此 panic）

// 十进制度：5   5.25   .5
static DD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]+(?:\.[0-9]+)?|\.[0-9]+)$").unwrap());
// 度分秒：DDD MM' SS.sss"（度与分之间可以是 ° 或空白；结尾的 " 可省略），如 5 15' 30.5"   5°15'30"
static DMS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^([0-9]+)(?:\s*°\s*|\s+)([0-9]+)\s*'\s*([0-9]+(?:\.[0-9]+)?)\s*"?$"#).unwrap()
});
// 度分：DDD MM.mmm'，如 5 15.5'   5°15.5'
static DM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]+)(?:\s*°\s*|\s+)([0-9]+(?:\.[0-9]+)?)\s*'$").unwrap());
// 填充的 DMS：DDD.MMSSssssss"（小数点后依次是 2 位分、2 位秒、若干位秒的小数），必须以 " 结尾以区别于十进制度
// 例：5.153050" = 5°15'30.50"
static PADDED_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^([0-9]+)\.([0-9]{2})([0-9]{2})([0-9]*)"$"#).unwrap());

// 坐标轴类型：用来检查方向字母是否与轴匹配（经度只能配 E/W，纬度只能配 N/S）
#[derive(Clone, Copy)]
pub enum Axis {
    Longitude, // 经度
    Latitude,  // 纬度
}

// 把正则捕获到的数字文本转成 f64；失败返回错误而不是 panic
fn num(s: &str, raw: &str) -> Result<f64> {
    s.parse::<f64>()
        .map_err(|_| RhumbError::Coordinate(format!("无法识别坐标格式：{raw}")))
}

// 把单元格文本解析为十进制度。规则：
//   1. 字符串里最多只能出现一个符号/方向标记：[+ N E]（为正）或 [- W S]（为负）；
//   2. + / - 只能位于字符串开头（优先）；N/S/E/W 只能位于开头或结尾；
//   3. 找到标记后把它去掉，剩下的部分按 十进制度 / 度分秒 / 度分 / 填充的 DMS 解析；格式不符就报错；
//   4. 数值末尾可带单位 m（可选，忽略）；没有小数点时，逗号视为小数点（5,25 = 5.25）。
pub fn parse_coordinate(raw: &str, axis: Axis) -> Result<f64> {
    // 去首尾空白并整体转为大写：之后方向字母、单位 m 都只需要按大写判断（数字和符号不受影响）
    let mut s = raw.trim().to_ascii_uppercase();
    // 空文本直接报错
    if s.is_empty() {
        return Err(RhumbError::Coordinate("坐标为空".into()));
    }
    // 统一各种相似符号：分用 '，秒用 "，度用 °
    //   ′ ’ ` → '    ″ “ ” → "    连续两个单引号 '' → "    º ˚ → °
    s = s
        .replace(['′', '’', '`'], "'")
        .replace(['″', '“', '”'], "\"")
        .replace("''", "\"")
        .replace(['º', '˚'], "°");

    // ---- 找出并去掉唯一的符号/方向标记 ----
    let mut marker: Option<char> = None; // 找到的标记
    let first = s.chars().next().unwrap_or(' '); // 第一个字符（s 非空）
    let last = s.chars().last().unwrap_or(' '); // 最后一个字符
    if first == '+' || first == '-' || "NSEW".contains(first) {
        // 在开头：+ - 优先，N S E W 次之（二者在开头的处理一样）
        marker = Some(first);
        s = s[1..].trim().to_string(); // 标记都是 1 字节的 ASCII，按字节切片安全
    } else if "NSEW".contains(last) {
        // 开头没有，N S E W 还可以位于结尾（5.25W）；+ - 不允许放在结尾
        marker = Some(last);
        s.pop();
        s = s.trim().to_string();
    }
    // 找到标记并去掉后，开头或结尾若还有标记，说明出现了不止一个（如 --5、+5N、N5W）→ 报错
    // （没找到标记时不做这项检查：例如结尾的 "5-" 会在后面按“格式无法识别”报错）
    let is_marker = |c: char| "+-NSEW".contains(c);
    if marker.is_some()
        && (s.chars().next().map(is_marker).unwrap_or(false)
            || s.chars().last().map(is_marker).unwrap_or(false))
    {
        return Err(RhumbError::Coordinate(
            "正负号/方向字母最多只能出现一个".into(),
        ));
    }
    // 方向字母要与坐标轴匹配：经度只能是 E/W，纬度只能是 N/S
    if let Some(d) = marker {
        if (matches!(axis, Axis::Longitude) && (d == 'N' || d == 'S'))
            || (matches!(axis, Axis::Latitude) && (d == 'E' || d == 'W'))
        {
            return Err(RhumbError::Coordinate("方向字母与坐标轴不匹配".into()));
        }
    }
    // 符号：- W S 为负，其余（+ N E 或没有标记）为正
    let sign = if matches!(marker, Some('-') | Some('W') | Some('S')) {
        -1.0
    } else {
        1.0
    };

    // ---- 处理单位和小数逗号 ----
    // 数值末尾可带单位 m（已转大写为 M）：去掉它
    if s.ends_with('M') {
        s.pop();
        s = s.trim().to_string();
    }
    // 没有小数点时，把逗号当作小数点：5,25 → 5.25，5°15,5' → 5°15.5'；1,234,5 变成 1.234.5，随后因格式不符而报错
    if !s.contains('.') {
        s = s.replace(',', ".");
    }

    // ---- 按格式解析，得到十进制度的绝对值 ----
    let value = if let Some(c) = PADDED_RE.captures(&s) {
        // 填充的 DMS：DDD.MMSSssssss"；秒 = SS 加上其后的小数部分
        let deg = num(&c[1], raw)?;
        let min = num(&c[2], raw)?;
        let sec = if c[4].is_empty() {
            num(&c[3], raw)?
        } else {
            num(&format!("{}.{}", &c[3], &c[4]), raw)?
        };
        dms_to_degrees(deg, min, sec)?
    } else if let Some(c) = DMS_RE.captures(&s) {
        // 度分秒：三个捕获组依次是 度、分、秒
        dms_to_degrees(num(&c[1], raw)?, num(&c[2], raw)?, num(&c[3], raw)?)?
    } else if let Some(c) = DM_RE.captures(&s) {
        // 度分：秒记为 0
        dms_to_degrees(num(&c[1], raw)?, num(&c[2], raw)?, 0.0)?
    } else if DD_RE.is_match(&s) {
        // 十进制度（正则已保证是有限的普通数字，nan / inf / 科学计数法都不会通过）
        num(&s, raw)?
    } else {
        // 所有格式都不符合
        return Err(RhumbError::Coordinate(format!("无法识别坐标格式：{raw}")));
    };
    Ok(sign * value) // 符号单独处理，value 一定 >= 0
}

// 度分秒 → 十进制度（绝对值）；分和秒必须在 [0, 60) 内
fn dms_to_degrees(deg: f64, min: f64, sec: f64) -> Result<f64> {
    if !(0.0..60.0).contains(&min) || !(0.0..60.0).contains(&sec) {
        return Err(RhumbError::Coordinate(
            "度分秒中的分或秒超出 0 到 60 的范围".into(),
        ));
    }
    Ok(deg + min / 60.0 + sec / 3600.0) // 度 + 分/60 + 秒/3600
}
