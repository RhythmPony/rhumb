// 命令行解析测试
use rhumb::cli::{parse_args, print_option_help, Args, Command};

fn a(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// 解析成功并取出 Args
fn run(v: &[&str]) -> Args {
    match parse_args(a(v)).unwrap() {
        Command::Run(x) => x,
        Command::Help(_) => panic!("不应是帮助"),
    }
}

// 解析成显示帮助，取出要查看的参数名
fn help(v: &[&str]) -> Vec<String> {
    match parse_args(a(v)).unwrap() {
        Command::Help(t) => t,
        Command::Run(_) => panic!("应当是帮助"),
    }
}

fn err(v: &[&str]) -> String {
    parse_args(a(v)).unwrap_err().to_string()
}

#[test]
fn no_args_and_first_argument_help() {
    assert!(help(&[]).is_empty());
    for h in ["?", "-h", "--help"] {
        assert!(help(&[h]).is_empty(), "{h}");
    }
}

#[test]
fn bare_help_word_is_no_longer_help() {
    // 单独的 help 不再是帮助参数：作为第一个参数它是未知参数
    assert!(err(&["help"]).contains("未知参数：help"));
    assert!(err(&["HELP"]).contains("未知参数"));
}

#[test]
fn help_followed_by_option_names_shows_those_options() {
    assert_eq!(help(&["-h", "-i", "--name"]), ["-i", "--name"]);
    assert_eq!(help(&["--help", "seq"]), ["seq"]);
    assert_eq!(help(&["?", "-o"]), ["-o"]);
}

#[test]
fn help_is_only_valid_as_the_first_argument() {
    for h in ["-h", "--help", "?"] {
        let e = err(&["-i", "a.csv", h]);
        assert!(e.contains("只能作为第一个参数"), "{h}: {e}");
    }
}

#[test]
fn help_word_as_a_value_is_just_a_value() {
    let args = run(&["-i", "a.csv", "-d", "Help", "-n", "help"]);
    assert_eq!(args.output_dir, "Help");
    assert_eq!(args.name, "help");
}

#[test]
fn option_help_lookup() {
    // 已知参数名（带不带横线、短名长名都行）可以显示；未知的报错
    assert!(print_option_help(&a(&["-i", "--sequence", "override", "-cs", "lng"])).is_ok());
    let e = print_option_help(&a(&["-i", "--nope"])).unwrap_err().to_string();
    assert!(e.contains("没有名为 --nope 的参数"), "{e}");
}

#[test]
fn short_and_long_options_are_equivalent() {
    let s = run(&["-i", "a.csv", "-d", "out", "-n", "P", "-cs", "EPSG:32630", "-seq", "ID", "-lng", "X", "-lat", "Y", "-o", "y"]);
    let l = run(&[
        "--input", "a.csv", "--directory", "out", "--name", "P", "--coordinate-system", "EPSG:32630", "--sequence", "ID", "--longitude", "X",
        "--latitude", "Y", "--override", "y",
    ]);
    assert_eq!(format!("{s:?}"), format!("{l:?}"));
    assert_eq!((s.input.as_str(), s.output_dir.as_str(), s.name.as_str()), ("a.csv", "out", "P"));
    assert_eq!(s.coordinate_system.as_deref(), Some("EPSG:32630"));
    assert_eq!(s.seq.as_deref(), Some("ID"));
    assert_eq!((s.lng.as_deref(), s.lat.as_deref()), (Some("X"), Some("Y")));
    assert!(s.overwrite);
}

#[test]
fn mixing_short_and_long_is_fine() {
    let x = run(&["--input", "a.csv", "-d", "out", "--name", "P"]);
    assert_eq!((x.input.as_str(), x.output_dir.as_str(), x.name.as_str()), ("a.csv", "out", "P"));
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
    assert!(err(&["-i", "a.csv", "-d", "out"]).contains("缺少必需参数 -n（--name）"));
    assert!(err(&["-d", "out", "-n", "P"]).contains("缺少必需参数 -i（--input）"));
    assert!(err(&["-i", "a.csv", "-n", "P"]).contains("缺少必需参数 -d（--directory）"));
}

#[test]
fn missing_value_unknown_and_duplicate() {
    assert!(err(&["-i"]).contains("缺少取值"));
    assert!(err(&["-x", "1"]).contains("未知参数"));
    assert!(err(&["--bogus", "1"]).contains("未知参数"));
    assert!(err(&["-i", "a", "-i", "b"]).contains("重复"));
    // 短名与长名混用同一个选项也算重复
    assert!(err(&["-i", "a", "--input", "b"]).contains("重复"));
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
