// 坐标解析测试：覆盖需求中列出的全部写法，以及“最多只有一个符号/方向标记”等规则
use rhumb::coordinate::{parse_coordinate, Axis};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}
fn lng(s: &str) -> f64 {
    parse_coordinate(s, Axis::Longitude).unwrap_or_else(|e| panic!("{s:?} 应当可以解析：{e}"))
}
fn lat(s: &str) -> f64 {
    parse_coordinate(s, Axis::Latitude).unwrap_or_else(|e| panic!("{s:?} 应当可以解析：{e}"))
}
fn lng_err(s: &str) -> String {
    parse_coordinate(s, Axis::Longitude).err().unwrap_or_else(|| panic!("{s:?} 应当报错")).to_string()
}

const DMS: f64 = 5.0 + 15.0 / 60.0 + 30.5 / 3600.0; // 5°15'30.5"
const DM: f64 = 5.0 + 15.5 / 60.0; // 5°15.5'

#[test]
fn decimal_degrees() {
    assert!(close(lng("5.25"), 5.25));
    assert!(close(lng("-5.25"), -5.25));
    assert!(close(lng("+5.25"), 5.25));
    assert!(close(lng("5.25W"), -5.25));
    assert!(close(lng("5.25 E"), 5.25));
    assert!(close(lng("W5.25"), -5.25));
    assert!(close(lat("N5.5"), 5.5));
    assert!(close(lat("5.5 S"), -5.5));
    assert!(close(lng(".5"), 0.5));
    assert_eq!(lng("0"), 0.0);
    // 方向字母不区分大小写
    assert!(close(lng("5.25w"), -5.25));
    assert!(close(lat("n5.5"), 5.5));
}

#[test]
fn dms_with_trailing_direction() {
    // DDD MM' SS.sss" [W|E]
    assert!(close(lng("5 15' 30.5\" E"), DMS));
    assert!(close(lng("5 15' 30.5\" W"), -DMS));
    assert!(close(lng("5°15'30.5\"W"), -DMS));
    assert!(close(lng("5 15' 30.5W"), -DMS), "结尾的 \" 可省略");
}

#[test]
fn dms_with_leading_direction_or_sign() {
    // [W|E]DDD MM' SS.sss"
    assert!(close(lng("W5 15' 30.5\""), -DMS));
    assert!(close(lng("E5 15' 30.5\""), DMS));
    // +/-DDD MM' SS.sss"
    assert!(close(lng("-5 15' 30.5\""), -DMS));
    assert!(close(lng("+5 15' 30.5\""), DMS));
    assert!(close(lat("N5°15'30.5\""), DMS));
}

#[test]
fn degrees_decimal_minutes() {
    // DDD MM.mmm' [W|E]   [W|E]DDD MM.mmm'   +/-DDD MM.mmm'
    assert!(close(lng("5 15.5' W"), -DM));
    assert!(close(lng("5 15.5' E"), DM));
    assert!(close(lng("W5 15.5'"), -DM));
    assert!(close(lng("-5 15.5'"), -DM));
    assert!(close(lng("+5 15.5'"), DM));
    assert!(close(lng("5°15.5'W"), -DM));
    assert!(close(lng("5 15'"), 5.25));
}

#[test]
fn padded_dms() {
    // +/-DDD.MMSSssssss"：5.153050" = 5°15'30.50"
    assert!(close(lng("5.153050\""), 5.0 + 15.0 / 60.0 + 30.5 / 3600.0));
    assert!(close(lng("-5.153050\""), -(5.0 + 15.0 / 60.0 + 30.5 / 3600.0)));
    assert!(close(lng("5.1530\""), 5.0 + 15.0 / 60.0 + 30.0 / 3600.0));
    assert!(close(lng("116.253045\" E"), 116.0 + 25.0 / 60.0 + 30.45 / 3600.0));
    // 不带结尾的 " 时它就是普通十进制度
    assert!(close(lng("5.153050"), 5.15305));
    // 小数点后不足 4 位（没有完整的 MMSS）不是合法的填充格式
    assert!(lng_err("5.153\"").contains("无法识别坐标格式"));
    // 分或秒超出 60
    assert!(lng_err("5.7500\"").contains("0 到 60"));
    assert!(lng_err("5.1575\"").contains("0 到 60"));
}

#[test]
fn optional_metre_unit() {
    assert!(close(lng("5.25 m"), 5.25));
    assert!(close(lng("5.25m"), 5.25));
    assert!(close(lng("5.25 M W"), -5.25));
    assert!(close(lat("N5.25m"), 5.25));
}

#[test]
fn decimal_comma() {
    assert!(close(lng("5,25"), 5.25));
    assert!(close(lng("-5,25"), -5.25));
    assert!(close(lng("5,25W"), -5.25));
    assert!(close(lng("5°15,5'"), DM));
    assert!(close(lng("5 15' 30,5\""), DMS));
    // 多个逗号，或逗号与小数点并存，都不合法
    assert!(lng_err("1,234,5").contains("无法识别坐标格式"));
    assert!(lng_err("1,234.5").contains("无法识别坐标格式"));
}

#[test]
fn only_one_sign_or_direction_marker_is_allowed() {
    for bad in ["--5", "+-5", "-+5", "++5", "-5W", "+5N", "N5W", "W5W", "5NW", "-5.25S", "E-5", "5 15' 30\" -W"] {
        let e = lng_err(bad);
        assert!(e.contains("最多只能出现一个") || e.contains("无法识别") || e.contains("不匹配"), "{bad:?} -> {e}");
    }
    // 明确是“重复标记”的情形给出专门的提示
    for bad in ["--5", "+-5", "-5W", "+5E", "W5W", "5WW"] {
        assert!(lng_err(bad).contains("最多只能出现一个"), "{bad}");
    }
}

#[test]
fn sign_must_be_at_the_start() {
    // + / - 只能在开头；放在结尾不合法
    assert!(lng_err("5-").contains("无法识别坐标格式"));
    assert!(lng_err("5.25+").contains("无法识别坐标格式"));
}

#[test]
fn direction_letters_must_match_the_axis() {
    assert!(parse_coordinate("N5", Axis::Longitude).is_err());
    assert!(parse_coordinate("5S", Axis::Longitude).is_err());
    assert!(parse_coordinate("E5", Axis::Latitude).is_err());
    assert!(parse_coordinate("5W", Axis::Latitude).is_err());
}

#[test]
fn bad_minutes_or_seconds() {
    for bad in ["5 75' 00\"", "5°15'60\"", "5 60'", "5°15.5'30\""] {
        assert!(parse_coordinate(bad, Axis::Longitude).is_err(), "{bad}");
    }
}

#[test]
fn garbage_and_non_ascii_digits_are_errors_never_panics() {
    // 全角数字、阿拉伯-印度数字等（旧版会因 \d 匹配它们、随后 unwrap 失败而 panic），nan/inf/科学计数法也都不接受
    for bad in [
        "５.５", "５°１５'", "٥°١٥'", "nan", "inf", "-inf", "NaN", "1e3", "1E3", "abc", "", "  ", "5°", "°15'", "5.", ".", "5..5", "5 5", "5°15", "N", "-", "+", "m",
        "5°15'30\"\"\"",
    ] {
        assert!(parse_coordinate(bad, Axis::Longitude).is_err(), "{bad:?} 应当报错");
    }
}

#[test]
fn many_calls_work_with_the_cached_regexes() {
    for _ in 0..2000 {
        assert!(close(lng("W5°15'30.5\""), -DMS));
    }
}
