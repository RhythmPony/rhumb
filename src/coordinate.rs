use crate::error::{Result, RhumbError};
use regex::Regex; // 正则表达式，用来识别“度分秒 / 度分”格式 // 引入错误类型与 Result 别名

// 坐标轴类型：用来检查方向字母是否与轴匹配（经度只能配 E/W，纬度只能配 N/S）
#[derive(Clone, Copy)]
pub enum Axis {
    Longitude, // 经度
    Latitude,  // 纬度
}

// 把单元格文本解析为十进制度；支持 -5.25、5.25W、N5.5、5°15'30"W、5°15.5'W 等写法
// !!!序号支持以下格式
//十进制度
//度分秒(DDD MM' SS.sss" [W|E])
//度分秒 ([W|E]DDD MM' SS.sss")
//度分秒 (+/-DDD MM' SS.sss")
//度分 (DDD MM.mmm' [W|E])
//度分 ([W|E]DDD MM.mmm')
//度分 (+/-DDD MM.mmm')
//填充的 DMS 格式(+/-DDD.MMSSssssss")
//米 [m]（可选）
pub fn parse_coordinate(raw: &str, axis: Axis) -> Result<f64> {
    let mut s = raw.trim().to_string(); // 去首尾空白并复制成可修改的 String
                                        // 空文本直接报错
    if s.is_empty() {
        return Err(RhumbError::Coordinate("坐标为空".into()));
    }
    // 统一各种相似符号：分用 '，秒用 "，度用 °
    //   ′ ’ ` → '    ″ “ ” → "    连续两个单引号 '' → "    º（序数符号）→ °
    s = s
        .replace('′', "'")
        .replace('’', "'")
        .replace('`', "'")
        .replace('″', "\"")
        .replace('“', "\"")
        .replace('”', "\"")
        .replace("''", "\"")
        .replace('º', "°");
    let upper = s.to_ascii_uppercase(); // 大写副本，仅用于判断方向字母（ASCII 大写不改变字节长度）
    let mut dir: Option<char> = None; // 方向字母 N/S/E/W（如果有）
                                      // 情况一：方向字母在开头（N5.5）
    if let Some(c) = upper.chars().next() {
        if "NSEW".contains(c) {
            dir = Some(c);
            s = s[1..].trim().to_string(); // 去掉开头那个字母（它是 1 字节的 ASCII，按字节切片安全）
        }
    }
    // 情况二：开头没有，再看结尾（5.25W）
    if dir.is_none() {
        if let Some(c) = s.chars().last() {
            let c = c.to_ascii_uppercase(); // !!!上面已经把s转为大写了，为什么这里还要转一次
            if "NSEW".contains(c) {
                dir = Some(c);
                s.pop(); // 去掉末尾字母
                s = s.trim().to_string();
            }
        }
    }
    let mut sign = 1.0; // 符号，默认为正
    let mut explicit_sign: Option<char> = None; // 数值前显式写的 + 或 -
    if s.starts_with('-') {
        sign = -1.0;
        explicit_sign = Some('-');
        s = s[1..].trim().to_string(); // 去掉负号
    } else if s.starts_with('+') {
        explicit_sign = Some('+');
        s = s[1..].trim().to_string(); // 去掉正号
    }
    // 如果有方向字母，则由它决定符号，并检查它与显式符号、与坐标轴是否冲突
    // !!!不需要这么麻烦
    // !!!字符串中最多只能存在[+/N/E]和[-/W/S]中的一个
    // !!!+/-必须位于非空字符串开头（优先）
    // !!!N/S/W/E必须位于开头或结尾（次要）
    // !!!找到一上字符以后将其去除
    // !!!然后尝试把剩下的部分转为度分秒再转十进制
    // !!!不符合的格式报错（应该是合理的吧）
    if let Some(d) = dir {
        let ds = if d == 'W' || d == 'S' { -1.0 } else { 1.0 }; // 西经、南纬为负
                                                                // 显式符号与方向字母矛盾（例如 -5W 或 +5S）→ 报错
        if explicit_sign == Some('-') && ds > 0.0 || explicit_sign == Some('+') && ds < 0.0 {
            return Err(RhumbError::Coordinate("正负号与方向字母矛盾".into()));
        }
        // 方向字母与轴不匹配（经度写了 N/S，或纬度写了 E/W）→ 报错
        if (matches!(axis, Axis::Longitude) && (d == 'N' || d == 'S'))
            || (matches!(axis, Axis::Latitude) && (d == 'E' || d == 'W'))
        {
            return Err(RhumbError::Coordinate("方向字母与坐标轴不匹配".into()));
        }
        sign = ds;
    }
    // 度分秒：5°15'30" 或 5°15'30（结尾的 " 可省略）
    // 【可优化】正则每次调用都重新编译，数十万行数据时很慢；应放进 std::sync::LazyLock / OnceLock 只编译一次
    // !!!帮我优化，直接作为静态常量放模块最上方？
    // 【BUG 隐患】\d 在 Rust regex 中默认匹配全部 Unicode 数字（含全角数字“５”），
    //   但后面的 parse::<f64>().unwrap() 解析不了它们，会 panic（release 下 panic=abort 直接崩溃）；应改为 [0-9]
    // !!!帮我解决
    let dms =
        Regex::new(r#"^\s*(\d+(?:\.\d+)?)\s*°\s*(\d+(?:\.\d+)?)\s*'\s*(\d+(?:\.\d+)?)\s*"?\s*$"#)
            .unwrap();
    // 度分：5°15.5'
    let dm = Regex::new(r"^\s*(\d+(?:\.\d+)?)\s*°\s*(\d+(?:\.\d+)?)\s*'\s*$").unwrap();
    // 依次尝试度分秒、度分；都不是则按普通十进制数处理。三个分支都得到 (度, 分, 秒)，纯十进制数则直接返回
    let (value, minutes, seconds) = if let Some(c) = dms.captures(&s) {
        // 度分秒：三个捕获组依次是 度、分、秒
        (
            c[1].parse::<f64>().unwrap(),
            c[2].parse::<f64>().unwrap(),
            c[3].parse::<f64>().unwrap(),
        )
    } else if let Some(c) = dm.captures(&s) {
        // 度分：秒记为 0
        (
            c[1].parse::<f64>().unwrap(),
            c[2].parse::<f64>().unwrap(),
            0.0,
        )
    } else {
        // 十进制：解析失败则提示“无法识别坐标格式”并带上原始文本
        // 【可优化】不支持小数逗号（"5,25"）和“度分秒”汉字写法（5度15分30秒）
        // !!!小数逗号需要支持，汉字不需要
        let v = s
            .parse::<f64>()
            .map_err(|_| RhumbError::Coordinate(format!("无法识别坐标格式：{raw}")))?;
        // "inf" / "nan" 等也能被解析，这里拒绝非有限数
        if !v.is_finite() {
            return Err(RhumbError::Coordinate("坐标不是有限数值".into()));
        }
        // 取绝对值再乘以前面确定的符号（因此 "--5" 这种输入也被当成 -5 接受）
        // !!!如上所说只接受唯一的[+/-/N/S/W/E]
        return Ok(sign * v.abs());
    };
    // 度分秒的“分”和“秒”必须在 [0, 60) 内
    if minutes < 0.0 || minutes >= 60.0 || seconds < 0.0 || seconds >= 60.0 {
        return Err(RhumbError::Coordinate(
            "度分秒中的分或秒超出 0 到 60 的范围".into(),
        ));
    }
    // 换算成十进制度：度 + 分/60 + 秒/3600，再乘符号
    Ok(sign * (value + minutes / 60.0 + seconds / 3600.0))
}
