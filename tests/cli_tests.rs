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

// 交互模式校验坐标系要用到 proj.db（在测试进程内部调用 GDAL）：
// 用户/任务已经设置了 PROJ_DATA 或 PROJ_LIB 就不动；否则使用 vcpkg 安装目录里的 share/proj
fn ensure_proj() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("PROJ_DATA").is_some() || std::env::var_os("PROJ_LIB").is_some() {
            return;
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vcpkg_installed").join("x64-windows-static").join("share").join("proj");
        if dir.join("proj.db").is_file() {
            std::env::set_var("PROJ_DATA", dir);
        }
    });
}

// 交互模式的即时校验要检查文件是否存在：在系统临时目录里建一个真实的小 CSV，返回路径
fn temp_csv(tag: &str) -> String {
    ensure_proj(); // 用到 temp_csv 的测试都会在交互模式里校验坐标系
    let p = std::env::temp_dir().join(format!("rhumb_cli_{}_{tag}.csv", std::process::id()));
    std::fs::write(&p, "LNG,LAT\n1,2\n").unwrap();
    p.to_string_lossy().to_string()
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
    let csv = temp_csv("accumulate");
    let mut s = Settings::new();
    assert_eq!(s.missing_required(), ["-i", "-d", "-n"]);
    s.apply(&a(&["-i", &csv]), true).unwrap();
    s.apply(&a(&["-d", "out", "-n", "P"]), true).unwrap();
    assert!(s.missing_required().is_empty());
    // 重复输入覆盖；同一行里重复也是后者覆盖
    s.apply(&a(&["-n", "Q", "-ocs", "4326", "-ocs", "32630", "-o", "y"]), true).unwrap();
    let x = s.to_args().unwrap();
    assert_eq!((x.name.as_str(), x.output_crs.as_deref(), x.overwrite), ("Q", Some("EPSG:32630"), true));
    // 可选参数写成空串 → 恢复默认；必需参数写空串报错且不改变原值
    s.apply(&a(&["-ocs", ""]), true).unwrap();
    assert_eq!(s.to_args().unwrap().output_crs, None);
    assert!(s.apply(&a(&["-i", ""]), true).unwrap_err().to_string().contains("不能为空"));
    assert_eq!(s.to_args().unwrap().input, csv);
}

#[test]
fn a_bad_line_changes_nothing() {
    let csv = temp_csv("badline");
    let mut s = Settings::new();
    s.apply(&a(&["-i", &csv, "-d", "out", "-n", "P"]), true).unwrap();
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
    let csv = temp_csv("describe");
    s.apply(&a(&["-i", &csv, "-ics", "CGCS2000"]), true).unwrap();
    let d = s.describe();
    assert!(d.contains(&csv) && d.contains("CGCS2000") && !d.contains("WGS84（默认）"));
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

// ---- 输出名称：只保留基础名 ----

#[test]
fn output_name_extension_is_stripped() {
    for (given, kept) in [("Points.shp", "Points"), ("Park.gdb", "Park"), ("a.b", "a"), ("x.CSV", "x"), ("控制点.shp", "控制点"), ("Survey_2024.06", "Survey_2024.06"), ("v1.2", "v1.2"), ("P 1", "P 1")] {
        assert_eq!(run(&["-i", "a.csv", "-d", "out", "-n", given]).name, kept, "{given}");
    }
    // 去掉扩展名后仍要合法（".shp" 去掉后为空，不接受）
    assert!(parse_args(a(&["-i", "a.csv", "-d", "out", "-n", ".shp"])).is_err());
}

// ---- 坐标系写法规范化 ----

#[test]
fn epsg_codes_are_normalized_to_epsg_prefix() {
    for (given, kept) in [("4326", "EPSG:4326"), ("epsg:4490", "EPSG:4490"), ("EPSG: 32630", "EPSG:32630"), ("EPSG:32630", "EPSG:32630"), ("WGS84", "WGS84"), ("CGCS2000", "CGCS2000")] {
        let x = run(&["-i", "a.csv", "-d", "out", "-n", "P", "-ics", given, "-ocs", given]);
        assert_eq!((x.input_crs.as_deref(), x.output_crs.as_deref()), (Some(kept), Some(kept)), "{given}");
    }
}

// ---- 交互模式的即时校验 ----

fn apply_err(s: &mut Settings, v: &[&str]) -> String {
    ensure_proj();
    s.apply(&a(v), true).unwrap_err().to_string()
}

#[test]
fn interactive_checks_input_file() {
    let mut s = Settings::new();
    assert!(apply_err(&mut s, &["-i", "/no/such/file.csv"]).contains("输入文件不存在"));
    assert!(apply_err(&mut s, &["-i", &std::env::temp_dir().to_string_lossy()]).contains("不是文件"));
    let txt = std::env::temp_dir().join(format!("rhumb_cli_{}.txt", std::process::id()));
    std::fs::write(&txt, "x").unwrap();
    assert!(apply_err(&mut s, &["-i", &txt.to_string_lossy()]).contains("只支持 CSV、XLS、XLSX"));
    assert_eq!(s.missing_required(), ["-i", "-d", "-n"], "出错的输入不应生效");
    s.apply(&a(&["-i", &temp_csv("input_ok")]), true).unwrap();
}

#[test]
fn interactive_checks_output_directory() {
    let mut s = Settings::new();
    for bad in ["out<dir", "a|b", "what?", "dir ./x*y"] {
        assert!(apply_err(&mut s, &["-d", bad]).contains("非法字符"), "{bad}");
    }
    // 已存在的文件不能当输出文件夹
    let file = temp_csv("dir_is_file");
    assert!(apply_err(&mut s, &["-d", &file]).contains("不是文件夹"));
    // 不存在的文件夹（会自动创建）、已存在的文件夹、.gdb 路径都可以
    for good in ["new_out_dir", "some/nested/out", "data.gdb"] {
        s.apply(&a(&["-d", good]), true).unwrap();
    }
    s.apply(&a(&["-d", &std::env::temp_dir().to_string_lossy()]), true).unwrap();
}

#[test]
fn interactive_checks_coordinate_systems() {
    ensure_proj();
    let mut s = Settings::new();
    // 有效写法被接受，且 EPSG 代码规范成 EPSG: 开头
    s.apply(&a(&["-ics", "4490", "-ocs", "epsg:32630"]), true).unwrap();
    let x = {
        s.apply(&a(&["-i", &temp_csv("crs"), "-d", "o", "-n", "P"]), true).unwrap();
        s.to_args().unwrap()
    };
    assert_eq!((x.input_crs.as_deref(), x.output_crs.as_deref()), (Some("EPSG:4490"), Some("EPSG:32630")));
    // 无效写法：不存在的 EPSG 代码、乱写、不存在的 .prj、不合法的 WKT
    for bad in ["99999999", "EPSG:abc", "EPSG:", "no_such_crs", "missing.prj", "PROJCS[\"broken\""] {
        let e = apply_err(&mut s, &["-ocs", bad]);
        assert!(e.contains("-ocs 坐标系错误"), "{bad}: {e}");
    }
    assert!(apply_err(&mut s, &["-ics", "missing.prj"]).contains("PRJ 文件不存在"));
    // 有效的 .prj 文件与 WKT 文本
    let wkt = "GEOGCS[\"GCS_WGS_1984\",DATUM[\"D_WGS_1984\",SPHEROID[\"WGS_1984\",6378137.0,298.257223563]],PRIMEM[\"Greenwich\",0.0],UNIT[\"Degree\",0.0174532925199433]]";
    let prj = std::env::temp_dir().join(format!("rhumb_cli_{}.prj", std::process::id()));
    std::fs::write(&prj, wkt).unwrap();
    s.apply(&a(&["-ics", &prj.to_string_lossy()]), true).unwrap();
    s.apply(&a(&["-ocs", wkt]), true).unwrap();
    // 出错的输入没有改变已有取值
    assert_eq!(s.to_args().unwrap().output_crs.as_deref(), Some(wkt));
}
