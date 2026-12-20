// 命令行解析测试
use rhumb::{
    cli::{help_text, parse_args, print_option_help, split_line, usage_line, Command, Settings},
    pipeline::Args,
};

fn a(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// 解析成功并取出 Args
fn run(v: &[&str]) -> Args {
    match parse_args(a(v)).unwrap() {
        Command::Run(x) => x,
        other => panic!("应当是 Run，实际：{other:?}"),
    }
}

// 解析成显示帮助，取出要查看的参数名
fn help(v: &[&str]) -> Vec<String> {
    match parse_args(a(v)).unwrap() {
        Command::Help(t) => t,
        other => panic!("应当是 Help，实际：{other:?}"),
    }
}

fn err(v: &[&str]) -> String {
    parse_args(a(v)).unwrap_err().to_string()
}

#[test]
fn no_args_enters_interactive_mode_and_question_mark_is_help() {
    assert!(matches!(parse_args(vec![]).unwrap(), Command::Interactive));
    assert!(help(&["?"]).is_empty());
}

#[test]
fn dash_h_and_long_help_are_gone() {
    assert!(err(&["-h"]).contains("未知参数：-h"));
    assert!(err(&["--help"]).contains("未知参数：--help"));
    // 单独的 help 也不是帮助
    assert!(err(&["help"]).contains("未知参数：help"));
}

#[test]
fn help_followed_by_option_names_shows_those_options() {
    assert_eq!(help(&["?", "-i", "name"]), ["-i", "name"]);
    assert_eq!(help(&["?", "seq"]), ["seq"]);
    assert_eq!(help(&["?", "-o"]), ["-o"]);
}

#[test]
fn help_is_only_valid_as_the_first_argument() {
    let e = err(&["-i", "a.csv", "?"]);
    assert!(e.contains("只能作为第一个参数"), "{e}");
}

#[test]
fn question_mark_or_help_word_as_a_value_is_just_a_value() {
    let args = run(&["-i", "a.csv", "-d", "Help", "-n", "help"]);
    assert_eq!(args.output_dir, "Help");
    assert_eq!(args.name, "help");
}

#[test]
fn option_help_lookup() {
    // 已知参数名（带不带横线都行）可以显示；长参数名与未知的报错
    assert!(print_option_help(&a(&["-i", "sequence", "-ics", "ocs", "-o", "-lng", "lat"])).is_err()); // sequence 不是参数名
    assert!(print_option_help(&a(&["-i", "seq", "-ics", "ocs", "-o", "-lng", "lat", "-n", "d"])).is_ok());
    let e = print_option_help(&a(&["-i", "--input"])).unwrap_err().to_string();
    assert!(e.contains("没有名为 --input 的参数"), "{e}");
    let e = print_option_help(&a(&["-cs"])).unwrap_err().to_string();
    assert!(e.contains("没有名为 -cs 的参数"), "{e}");
}

#[test]
fn all_short_options_are_parsed() {
    let x = run(&["-i", "a.csv", "-d", "out", "-n", "P", "-ics", "CGCS2000", "-ocs", "EPSG:32630", "-seq", "ID", "-lng", "X", "-lat", "Y", "-o", "y"]);
    assert_eq!((x.input.as_str(), x.output_dir.as_str(), x.name.as_str()), ("a.csv", "out", "P"));
    assert_eq!(x.input_crs.as_deref(), Some("CGCS2000"));
    assert_eq!(x.output_crs.as_deref(), Some("EPSG:32630"));
    assert_eq!(x.seq.as_deref(), Some("ID"));
    assert_eq!((x.lng.as_deref(), x.lat.as_deref()), (Some("X"), Some("Y")));
    assert!(x.overwrite);
}

#[test]
fn defaults_when_optional_options_are_omitted() {
    let x = run(&["-i", "a.csv", "-d", "out", "-n", "P"]);
    assert_eq!((x.input_crs, x.output_crs, x.seq, x.lng, x.lat), (None, None, None, None, None));
    assert!(!x.overwrite);
}

#[test]
fn long_options_and_old_cs_option_are_gone() {
    for bad in ["--input", "--directory", "--name", "--coordinate-system", "--sequence", "--longitude", "--latitude", "--override", "-cs"] {
        assert!(err(&[bad, "x"]).contains(&format!("未知参数：{bad}")), "{bad}");
    }
}

#[test]
fn override_values() {
    assert!(!run(&["-i", "a", "-d", "o", "-n", "P"]).overwrite, "默认不覆盖");
    for (v, expect) in [("y", true), ("Y", true), ("yes", true), ("n", false), ("N", false), ("no", false)] {
        assert_eq!(run(&["-i", "a", "-d", "o", "-n", "P", "-o", v]).overwrite, expect, "{v}");
    }
    for bad in ["maybe", "", "1", "true"] {
        assert!(err(&["-i", "a", "-d", "o", "-n", "P", "-o", bad]).contains("-o 只接受 y 或 n"), "{bad}");
    }
}

#[test]
fn missing_required_arguments_are_named() {
    assert!(err(&["-i", "a.csv", "-d", "out"]).contains("缺少必需参数 -n"));
    assert!(err(&["-d", "out", "-n", "P"]).contains("缺少必需参数 -i"));
    assert!(err(&["-i", "a.csv", "-n", "P"]).contains("缺少必需参数 -d"));
}

#[test]
fn missing_value_unknown_and_duplicate_on_the_command_line() {
    assert!(err(&["-i"]).contains("缺少取值"));
    assert!(err(&["-x", "1"]).contains("未知参数"));
    assert!(err(&["-i", "a", "-i", "b"]).contains("重复"));
}

#[test]
fn illegal_output_names() {
    for bad in ["", "  ", "a/b", "a\\b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "..", "a..b", "name.", "name ", "a\tb"] {
        assert!(parse_args(a(&["-i", "a.csv", "-d", "out", "-n", bad])).is_err(), "{bad:?} 应当被拒绝");
    }
    for good in ["Points", "控制点", "a.b", "a_b-1", "P 1"] {
        assert!(parse_args(a(&["-i", "a.csv", "-d", "out", "-n", good])).is_ok(), "{good:?} 应当被接受");
    }
}

#[test]
fn usage_line_matches_the_required_text() {
    assert_eq!(
        usage_line(),
        "用法：rhumb -i input_path -d output_directory -n output_name [-ics <input_coordinate_system>] [-ocs <output_coordinate_system>] [-seq <sequence_field>] [-lng <longitude_field>] [-lat <latitude_field>] [-o <y|n>]"
    );
}

#[test]
fn help_text_has_no_long_options_or_dash_h() {
    let h = help_text();
    assert!(h.contains("-ics") && h.contains("-ocs"));
    for gone in ["--", "-h,", "-cs "] {
        assert!(!h.contains(gone), "帮助里不应再出现 {gone:?}");
    }
}

// ---- 交互模式：Settings 的合并、覆盖、恢复默认 ----

#[test]
fn settings_accumulate_override_and_reset() {
    let mut s = Settings::new();
    assert_eq!(s.missing_required(), ["-i", "-d", "-n"]);
    s.apply(&a(&["-i", "a.csv"]), true).unwrap();
    s.apply(&a(&["-d", "out", "-n", "P"]), true).unwrap();
    assert!(s.missing_required().is_empty());
    // 重复输入覆盖；同一行里重复也是后者覆盖
    s.apply(&a(&["-n", "Q", "-ocs", "4326", "-ocs", "32630", "-o", "y"]), true).unwrap();
    let x = s.to_args().unwrap();
    assert_eq!((x.name.as_str(), x.output_crs.as_deref(), x.overwrite), ("Q", Some("32630"), true));
    // 可选参数写成空串 → 恢复默认；必需参数写空串报错且不改变原值
    s.apply(&a(&["-ocs", ""]), true).unwrap();
    assert_eq!(s.to_args().unwrap().output_crs, None);
    assert!(s.apply(&a(&["-i", ""]), true).unwrap_err().to_string().contains("不能为空"));
    assert_eq!(s.to_args().unwrap().input, "a.csv");
}

#[test]
fn a_bad_line_changes_nothing() {
    let mut s = Settings::new();
    s.apply(&a(&["-i", "a.csv", "-d", "out", "-n", "P"]), true).unwrap();
    // 前半行合法、后半行非法：整行都不生效
    assert!(s.apply(&a(&["-ics", "4490", "-o", "maybe"]), true).is_err());
    assert!(s.apply(&a(&["-seq", "ID", "-zzz", "1"]), true).is_err());
    assert!(s.apply(&a(&["-n", "bad/name"]), true).is_err());
    let x = s.to_args().unwrap();
    assert_eq!((x.input_crs, x.seq, x.name.as_str()), (None, None, "P"));
}

#[test]
fn describe_lists_values_and_defaults() {
    let mut s = Settings::new();
    let d = s.describe();
    assert!(d.contains("（未设置）") && d.contains("WGS84（默认）") && d.contains("自动选择 WGS 84 / UTM（默认）") && d.contains("n（默认）"));
    s.apply(&a(&["-i", "a.csv", "-ics", "CGCS2000"]), true).unwrap();
    let d = s.describe();
    assert!(d.contains("a.csv") && d.contains("CGCS2000") && !d.contains("WGS84（默认）"));
}

#[test]
fn split_line_handles_quotes_and_backslashes() {
    assert_eq!(split_line("  -i a.csv   -n P ").unwrap(), ["-i", "a.csv", "-n", "P"]);
    assert_eq!(split_line(r#"-d "C:\my data\out" -n P"#).unwrap(), [r"-d", r"C:\my data\out", "-n", "P"]);
    assert_eq!(split_line(r"-i C:\data\a.csv").unwrap(), ["-i", r"C:\data\a.csv"]);
    assert_eq!(split_line(r#"-seq """#).unwrap(), ["-seq", ""]);
    assert_eq!(split_line(r#"-n "a ""b"" c""#).unwrap(), ["-n", r#"a "b" c"#]);
    assert!(split_line(r#"-i "a.csv"#).is_err());
    assert!(split_line("   ").unwrap().is_empty());
}
