// 端到端测试：运行真实的 rhumb 程序，再用 GDAL 把生成的数据读回来核对
use gdal::{
    vector::{FieldValue, LayerAccess, OGRFieldType},
    Dataset,
};
use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

// 每个测试一个独立的临时目录
fn workdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rhumb_e2e_{}_{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rhumb"))
        .args(args)
        .output()
        .unwrap()
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

// 写一个输入 CSV 并返回路径
fn write_csv(dir: &Path, file: &str, content: &str) -> PathBuf {
    let p = dir.join(file);
    std::fs::write(&p, content).unwrap();
    p
}

// 读取图层：返回 (字段名与类型列表, 每个要素各字段的文本[None 表示 NULL])
type Fields = Vec<(String, u32)>;
type Rows = Vec<Vec<Option<String>>>;
fn read_layer(ds: &Dataset, layer_name: Option<&str>) -> (Fields, Rows) {
    let mut layer = match layer_name {
        Some(n) => ds.layer_by_name(n).unwrap(),
        None => ds.layer(0).unwrap(),
    };
    let fields: Fields = layer
        .defn()
        .fields()
        .map(|f| (f.name(), f.field_type()))
        .collect();
    let n = fields.len();
    let rows = layer
        .features()
        .map(|f| (0..n).map(|i| f.field_as_string(i).unwrap()).collect())
        .collect();
    (fields, rows)
}

fn names(f: &Fields) -> Vec<&str> {
    f.iter().map(|x| x.0.as_str()).collect()
}

const CSV: &str = "ID,LNG,LAT,名称,备注\n\
1,-4.0,5.3,测试点一,\n\
2,\"W4°30'00\"\"\",N5.4,控制点二,有备注\n\
\n\
3,abc,5.5,坏点,\n\
4,５.５,5.6,全角数字,x\n";

#[test]
fn chinese_csv_to_shapefile_keeps_chinese_names_values_and_long_text() {
    let d = workdir("shp");
    let long = "长".repeat(60); // 180 字节，超过 DBF 默认宽度 80（上限 254）
    let input = write_csv(&d, "in.csv", &format!("{CSV}5,-4.2,5.7,{long},\n"));
    let out = d.join("out");

    let o = run(&["-i", s(&input), "-d", s(&out), "-n", "P"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(out.join("P.cpg").exists(), "应生成 .cpg 声明 UTF-8 编码");

    let ds = Dataset::open(out.join("P.shp")).unwrap();
    let (fields, rows) = read_layer(&ds, None);
    // 中文字段名被保留（不再变成 "__"、"___1"）
    assert_eq!(
        names(&fields),
        ["ID", "LNG", "LAT", "名称", "备注", "SRC_ROW", "LNG_DD", "LAT_DD"]
    );
    // 成功 3 行（1、2、5）；"abc"、全角数字 ５.５ 两行失败
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0][3].as_deref(), Some("测试点一"));
    assert_eq!(rows[1][3].as_deref(), Some("控制点二"));
    assert_eq!(
        rows[2][3].as_deref(),
        Some(long.as_str()),
        "长文本不应被截断"
    );
    // 空单元格是 NULL，而不是空字符串
    assert_eq!(rows[0][4], None);
    assert_eq!(rows[1][4].as_deref(), Some("有备注"));
    // SRC_ROW 保存真实行号：第 2、3 行；空行在第 4 行；abc 第 5 行；全角数字第 6 行；长文本第 7 行
    assert_eq!(rows[0][5].as_deref(), Some("2"));
    assert_eq!(rows[1][5].as_deref(), Some("3"));
    assert_eq!(rows[2][5].as_deref(), Some("7"));
}

#[test]
fn error_csv_has_bom_real_row_numbers_and_report_has_version_and_time() {
    let d = workdir("err");
    let input = write_csv(&d, "in.csv", CSV);
    let out = d.join("out");
    let o = run(&["-i", s(&input), "-d", s(&out), "-n", "P"]);
    assert!(o.status.success());
    assert!(stdout(&o).contains("失败记录：2"), "{}", stdout(&o));

    // 错误 CSV：以 UTF-8 BOM 开头，表头列名固定，"abc" 在源文件第 5 行，全角数字在第 6 行
    let bytes = std::fs::read(out.join("P_errors.csv")).unwrap();
    assert_eq!(
        &bytes[..3],
        b"\xEF\xBB\xBF",
        "必须有 BOM，Excel 才不会把中文显示成乱码"
    );
    let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
    let mut lines = text.lines();
    assert_eq!(
        lines.next().unwrap(),
        "source_row,longitude_raw,latitude_raw,error"
    );
    let l1 = lines.next().unwrap();
    assert!(
        l1.starts_with("5,abc,5.5,") && l1.contains("无法识别坐标格式"),
        "{l1}"
    );
    let l2 = lines.next().unwrap();
    assert!(l2.starts_with("6,５.５,5.6,"), "{l2}");

    // JSON 报告
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("P_report.json")).unwrap()).unwrap();
    assert_eq!(json["input_records"], 4);
    assert_eq!(json["success_records"], 2);
    assert_eq!(json["failed_records"], 2);
    assert_eq!(json["output_name"], "P");
    assert_eq!(json["tool_version"], env!("CARGO_PKG_VERSION"));
    assert!(json["generated_at_unix"].as_u64().unwrap() > 1_600_000_000);
}

#[test]
fn chinese_csv_to_gdb_keeps_chinese_field_and_layer_names() {
    let d = workdir("gdb");
    let input = write_csv(&d, "in.csv", CSV);
    let gdb = d.join("data.gdb");
    let o = run(&[
        "-i",
        s(&input),
        "-d",
        s(&gdb),
        "-n",
        "控制点",
        "-ocs",
        "EPSG:32630",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));

    let ds = Dataset::open(&gdb).unwrap();
    let (fields, rows) = read_layer(&ds, Some("控制点"));
    assert_eq!(&names(&fields)[3..5], ["名称", "备注"]);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1][3].as_deref(), Some("控制点二"));
    // 报告放在 .gdb 的上一级目录
    assert!(d.join("data_控制点_report.json").exists());
}

#[test]
fn new_gdb_creates_missing_parent_directories() {
    let d = workdir("gdb_parent");
    let input = write_csv(&d, "in.csv", "LNG,LAT\n1,2\n");
    let gdb = d.join("a").join("b").join("data.gdb"); // a/b 都还不存在
    let o = run(&["-i", s(&input), "-d", s(&gdb), "-n", "L"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(
        Dataset::open(&gdb)
            .unwrap()
            .layer_by_name("L")
            .unwrap()
            .feature_count(),
        1
    );
}

// ---------------------------------------------------------------- 覆盖 / 序号（-o）

#[test]
fn default_is_not_overwrite_and_adds_increasing_numbers_for_shapefile() {
    let d = workdir("ov_shp");
    let input = write_csv(&d, "in.csv", "LNG,LAT,N\n1,2,first\n");
    let out = d.join("out");
    assert!(run(&["-i", s(&input), "-d", s(&out), "-n", "P"])
        .status
        .success());
    let first = std::fs::read(out.join("P.dbf")).unwrap();

    // 第二次、第三次：不覆盖，依次变成 P_1、P_2；原文件原封不动
    let input2 = write_csv(&d, "in2.csv", "LNG,LAT,N\n1,2,second\n");
    let o = run(&["-i", s(&input2), "-d", s(&out), "-n", "P"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("本次改用名称：P_1"), "{}", stdout(&o));
    assert!(
        run(&["-i", s(&input2), "-d", s(&out), "-n", "P", "-o", "n"])
            .status
            .success()
    );
    for f in [
        "P_1.shp",
        "P_1.dbf",
        "P_1_report.json",
        "P_2.shp",
        "P_2_report.json",
    ] {
        assert!(out.join(f).exists(), "{f}");
    }
    assert_eq!(
        std::fs::read(out.join("P.dbf")).unwrap(),
        first,
        "原有文件必须保持不变"
    );
    let (_, rows) = read_layer(&Dataset::open(out.join("P_1.shp")).unwrap(), None);
    assert_eq!(rows[0][2].as_deref(), Some("second"));
}

#[test]
fn override_y_replaces_the_existing_output() {
    let d = workdir("ov_y");
    let out = d.join("out");
    let first = write_csv(&d, "a.csv", "LNG,LAT,N\n1,2,a\n3,4,b\n");
    assert!(run(&["-i", s(&first), "-d", s(&out), "-n", "P"])
        .status
        .success());
    let second = write_csv(&d, "b.csv", "LNG,LAT,N\n5,6,only\n");
    let o = run(&["-i", s(&second), "-d", s(&out), "-n", "P", "-o", "y"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!stdout(&o).contains("改用名称"));
    assert!(
        !out.join("P_1.shp").exists(),
        "覆盖模式不应产生带序号的文件"
    );
    let (_, rows) = read_layer(&Dataset::open(out.join("P.shp")).unwrap(), None);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][2].as_deref(), Some("only"));
    // 长参数写法同样有效
    assert!(
        run(&["-i", s(&second), "-d", s(&out), "-n", "P", "-o", "y"])
            .status
            .success()
    );
}

#[test]
fn leftover_sidecar_or_report_file_counts_as_an_existing_output() {
    let d = workdir("ov_leftover");
    let input = write_csv(&d, "in.csv", "LNG,LAT\n1,2\n");
    // 只残留一个 .dbf：默认不覆盖，也不改动它，另起名称 P_1
    let out = d.join("out");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("P.dbf"), b"x").unwrap();
    assert!(run(&["-i", s(&input), "-d", s(&out), "-n", "P"])
        .status
        .success());
    assert_eq!(std::fs::read(out.join("P.dbf")).unwrap(), b"x");
    assert!(out.join("P_1.shp").exists());
    // 只残留一个处理报告：同样视为占用
    let out2 = d.join("out2");
    std::fs::create_dir_all(&out2).unwrap();
    std::fs::write(out2.join("P_report.json"), b"{}").unwrap();
    assert!(run(&["-i", s(&input), "-d", s(&out2), "-n", "P"])
        .status
        .success());
    assert_eq!(std::fs::read(out2.join("P_report.json")).unwrap(), b"{}");
    assert!(out2.join("P_1.shp").exists() && out2.join("P_1_report.json").exists());
    // -o y：把残留的 .dbf 一并清掉并重写
    assert!(run(&["-i", s(&input), "-d", s(&out), "-n", "P", "-o", "y"])
        .status
        .success());
    assert_ne!(std::fs::read(out.join("P.dbf")).unwrap(), b"x");
}

#[test]
fn override_y_removes_a_stale_error_file_when_the_new_run_has_no_errors() {
    let d = workdir("ov_stale");
    let out = d.join("out");
    let bad = write_csv(&d, "bad.csv", "LNG,LAT\n1,2\nabc,3\n");
    assert!(run(&["-i", s(&bad), "-d", s(&out), "-n", "P"])
        .status
        .success());
    assert!(out.join("P_errors.csv").exists());
    let good = write_csv(&d, "good.csv", "LNG,LAT\n1,2\n");
    assert!(run(&["-i", s(&good), "-d", s(&out), "-n", "P", "-o", "y"])
        .status
        .success());
    assert!(
        !out.join("P_errors.csv").exists(),
        "上次遗留的错误记录应被清掉"
    );
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("P_report.json")).unwrap()).unwrap();
    assert!(json["error_report"].is_null());
}

#[test]
fn gdb_default_adds_a_number_and_override_y_replaces_the_layer() {
    let d = workdir("ov_gdb");
    let gdb = d.join("data.gdb");
    let two = write_csv(&d, "two.csv", "LNG,LAT\n1,2\n3,4\n");
    let one = write_csv(&d, "one.csv", "LNG,LAT\n5,6\n");
    assert!(run(&["-i", s(&two), "-d", s(&gdb), "-n", "L"])
        .status
        .success());
    // 默认：同名图层 → 新建 L_1
    let o = run(&["-i", s(&one), "-d", s(&gdb), "-n", "L"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("本次改用名称：L_1"));
    {
        let ds = Dataset::open(&gdb).unwrap();
        assert_eq!(
            ds.layer_by_name("L").unwrap().feature_count(),
            2,
            "原图层不变"
        );
        assert_eq!(ds.layer_by_name("L_1").unwrap().feature_count(), 1);
    }
    assert!(d.join("data_L_1_report.json").exists());
    // -o y：替换 L，不产生 L_2
    let o = run(&["-i", s(&one), "-d", s(&gdb), "-n", "L", "-o", "y"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let ds = Dataset::open(&gdb).unwrap();
    assert_eq!(
        ds.layer_by_name("L").unwrap().feature_count(),
        1,
        "L 已被新数据替换"
    );
    assert!(ds.layer_by_name("L_2").is_err());
}

// ---------------------------------------------------------------- 字段类型 / 字段名

#[test]
fn field_types_are_inferred_from_the_values() {
    let d = workdir("types");
    let csv = "ID,LNG,LAT,整数,小数,混合数,编码,手机,文字,空列,负数\n\
1,-4.0,5.3,10,1.5,1,001,13800138000,abc,,-3\n\
2,-4.1,5.4,-20,2,2.75,002,13900139000,,,-4.5\n\
3,-4.2,5.5,,3.25,3,010,13700137000,def,,-5\n";
    let input = write_csv(&d, "in.csv", csv);
    let out = d.join("out");
    let o = run(&["-i", s(&input), "-d", s(&out), "-n", "T"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let ds = Dataset::open(out.join("T.shp")).unwrap();
    let (fields, rows) = read_layer(&ds, None);
    let kind = |n: &str| fields.iter().find(|f| f.0 == n).unwrap().1;
    assert_eq!(kind("ID"), OGRFieldType::OFTInteger);
    assert_eq!(kind("LNG"), OGRFieldType::OFTReal);
    assert_eq!(kind("整数"), OGRFieldType::OFTInteger, "空单元格不影响类型");
    assert_eq!(kind("小数"), OGRFieldType::OFTReal, "整数与小数混合 → 小数");
    assert_eq!(kind("混合数"), OGRFieldType::OFTReal);
    assert_eq!(
        kind("编码"),
        OGRFieldType::OFTString,
        "带前导零的当文本，保留 001"
    );
    assert_eq!(
        kind("手机"),
        OGRFieldType::OFTString,
        "超出 32 位整数的当文本"
    );
    assert_eq!(kind("文字"), OGRFieldType::OFTString);
    assert_eq!(kind("空列"), OGRFieldType::OFTString, "整列为空按文本");
    assert_eq!(kind("负数"), OGRFieldType::OFTReal);

    // 取值：整数列、空值为 NULL、文本保持原样
    let mut layer = ds.layer(0).unwrap();
    let idx = |n: &str| fields.iter().position(|f| f.0 == n).unwrap();
    let feats: Vec<_> = layer.features().collect();
    assert!(matches!(
        feats[0].field(idx("整数")).unwrap(),
        Some(FieldValue::IntegerValue(10))
    ));
    assert!(matches!(
        feats[1].field(idx("整数")).unwrap(),
        Some(FieldValue::IntegerValue(-20))
    ));
    assert!(
        feats[2].field(idx("整数")).unwrap().is_none(),
        "空单元格是 NULL"
    );
    assert!(
        matches!(feats[2].field(idx("小数")).unwrap(), Some(FieldValue::RealValue(x)) if (x - 3.25).abs() < 1e-12)
    );
    assert_eq!(rows[0][idx("编码")].as_deref(), Some("001"));
    assert_eq!(rows[2][idx("编码")].as_deref(), Some("010"));
    assert_eq!(rows[1][idx("手机")].as_deref(), Some("13900139000"));
    assert_eq!(rows[1][idx("文字")], None, "空文本是 NULL");
}

#[test]
fn large_32bit_integers_survive_in_shapefile() {
    let d = workdir("bigint");
    let input = write_csv(
        &d,
        "in.csv",
        "LNG,LAT,大整数\n1,2,2147483647\n1,2,-2147483648\n1,2,5\n",
    );
    let out = d.join("out");
    assert!(run(&["-i", s(&input), "-d", s(&out), "-n", "B"])
        .status
        .success());
    let (fields, rows) = read_layer(&Dataset::open(out.join("B.shp")).unwrap(), None);
    let k = fields.iter().find(|f| f.0 == "大整数").unwrap().1;
    // 位数多（10 位以上）时 GDAL 会把 DBF 的数值字段读成 64 位整数，两者都是整数类型
    assert!(
        k == OGRFieldType::OFTInteger || k == OGRFieldType::OFTInteger64,
        "类型 {k}"
    );
    let i = fields.iter().position(|f| f.0 == "大整数").unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r[i].clone().unwrap())
            .collect::<Vec<_>>(),
        ["2147483647", "-2147483648", "5"]
    );
}

#[test]
fn field_types_are_inferred_for_gdb_too() {
    let d = workdir("types_gdb");
    let input = write_csv(
        &d,
        "in.csv",
        "LNG,LAT,数量,比例,备注\n1,2,3,0.5,a\n1,2,4,1,b\n",
    );
    let gdb = d.join("t.gdb");
    assert!(run(&["-i", s(&input), "-d", s(&gdb), "-n", "T"])
        .status
        .success());
    let ds = Dataset::open(&gdb).unwrap();
    let (fields, _) = read_layer(&ds, Some("T"));
    let kind = |n: &str| fields.iter().find(|f| f.0 == n).unwrap().1;
    assert_eq!(kind("数量"), OGRFieldType::OFTInteger);
    assert_eq!(kind("比例"), OGRFieldType::OFTReal);
    assert_eq!(kind("备注"), OGRFieldType::OFTString);
}

#[test]
fn field_names_keep_chinese_and_replace_the_rest_with_underscores() {
    let d = workdir("fieldnames");
    // 依次：空格、点号、数字开头、汉字+连字符+汉字（超过 10 字节）、重名（忽略大小写）、与程序字段重名、空表头
    let csv = "LNG,LAT,a b,x.y,1abc,名称-备注信息,Dup,dup,src_row,\n1,2,1,2,3,4,5,6,7,8\n";
    let input = write_csv(&d, "in.csv", csv);
    let out = d.join("out");
    assert!(run(&["-i", s(&input), "-d", s(&out), "-n", "N"])
        .status
        .success());
    let (fields, _) = read_layer(&Dataset::open(out.join("N.shp")).unwrap(), None);
    assert_eq!(
        names(&fields),
        [
            "LNG",
            "LAT",
            "a_b",
            "x_y",
            "F_1abc",
            "名称_备",
            "Dup",
            "dup_1",
            "src_row_1",
            "FIELD_10",
            "SRC_ROW",
            "LNG_DD",
            "LAT_DD"
        ]
    );
    // GDB 字段名可以更长，且不按字节计
    let gdb = d.join("n.gdb");
    assert!(run(&["-i", s(&input), "-d", s(&gdb), "-n", "N"])
        .status
        .success());
    let (fields, _) = read_layer(&Dataset::open(&gdb).unwrap(), Some("N"));
    assert!(
        names(&fields).contains(&"名称_备注信息"),
        "{:?}",
        names(&fields)
    );
}

// ---------------------------------------------------------------- 其他流程

#[test]
fn all_rows_invalid_writes_reports_and_fails() {
    let d = workdir("allbad");
    let input = write_csv(&d, "in.csv", "LNG,LAT\nabc,1\n200,1\n1,95\n");
    let out = d.join("out");
    let o = run(&["-i", s(&input), "-d", s(&out), "-n", "P"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(!out.join("P.shp").exists());
    let errors = std::fs::read_to_string(out.join("P_errors.csv")).unwrap();
    assert!(
        errors.contains("经度超出范围") && errors.contains("纬度超出范围"),
        "{errors}"
    );
    assert!(out.join("P_report.json").exists());
}

#[test]
fn coordinate_notations_work_end_to_end() {
    let d = workdir("notations");
    let csv = "LNG,LAT\n\
5 15' 30.5\" W,N5 15.5'\n\
\"-5.153050\"\"\",5.25 m\n\
\"5,25\",\"-5°15'30\"\"\"\n";
    let input = write_csv(&d, "in.csv", csv);
    let out = d.join("out");
    let o = run(&[
        "-i",
        s(&input),
        "-d",
        s(&out),
        "-n",
        "N",
        "-ocs",
        "EPSG:4326",
    ]);
    assert!(o.status.success(), "{}{}", stdout(&o), stderr(&o));
    let (fields, rows) = read_layer(&Dataset::open(out.join("N.shp")).unwrap(), None);
    let i = fields.iter().position(|f| f.0 == "LNG_DD").unwrap();
    let v = |r: usize, c: usize| rows[r][c].as_deref().unwrap().parse::<f64>().unwrap();
    assert!((v(0, i) + (5.0 + 15.0 / 60.0 + 30.5 / 3600.0)).abs() < 1e-9);
    assert!((v(0, i + 1) - (5.0 + 15.5 / 60.0)).abs() < 1e-9);
    assert!((v(1, i) + (5.0 + 15.0 / 60.0 + 30.5 / 3600.0)).abs() < 1e-9);
    assert!((v(1, i + 1) - 5.25).abs() < 1e-9);
    assert!((v(2, i) - 5.25).abs() < 1e-9);
    assert!((v(2, i + 1) + (5.0 + 15.0 / 60.0 + 30.0 / 3600.0)).abs() < 1e-9);
}

#[test]
fn output_name_help_is_not_mistaken_for_help() {
    let d = workdir("helpname");
    let input = write_csv(&d, "in.csv", "LNG,LAT\n1,2\n");
    let out = d.join("out");
    let o = run(&["-i", s(&input), "-d", s(&out), "-n", "help"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(out.join("help.shp").exists());
    assert!(!stdout(&o).contains("用法："));
}

// 带 stdin 内容运行（交互模式）
fn run_with_stdin(args: &[&str], input: &str) -> Output {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_rhumb"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap(); // 写完即关闭 stdin（相当于输入结束）
    child.wait_with_output().unwrap()
}

#[test]
fn help_variants() {
    // ? ：完整帮助，不等待回车
    let o = run(&["?"]);
    let out = stdout(&o);
    assert!(o.status.success());
    assert!(
        out.contains("用法：rhumb")
            && out.contains("-ics")
            && out.contains("-ocs")
            && out.contains("填充的 DMS")
    );
    assert!(
        !out.contains("--") && !out.contains("-h,"),
        "帮助里不应再有长参数或 -h"
    );
    assert!(!out.contains("\\n"), "不应出现字面量 \\n");
    assert!(!out.contains("按回车键退出"));
    // ? 后跟参数名：只显示这些参数的详细说明
    let o = run(&["?", "-seq", "-o", "-ics"]);
    assert!(o.status.success());
    let out = stdout(&o);
    assert!(
        out.contains("-seq <sequence_field>")
            && out.contains("-o <y|n>")
            && out.contains("-ics <input_coordinate_system>")
            && out.contains("空值最后")
    );
    assert!(!out.contains("用法："), "只应显示被点名的参数");
    // 未知的参数名
    let o = run(&["?", "-zzz"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("没有名为 -zzz 的参数"));
    // 帮助参数不在第一个位置；-h / --help / help 都已不是帮助
    let o = run(&["-i", "a.csv", "?"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("只能作为第一个参数"));
    for bad in ["-h", "--help", "help"] {
        let o = run(&[bad]);
        assert_eq!(o.status.code(), Some(2), "{bad}");
        assert!(stderr(&o).contains("未知参数"), "{bad}");
    }
}

#[test]
fn no_args_shows_the_banner_and_waits_for_input() {
    // 无参数（双击）：先显示提示信息，然后等待输入；stdin 关闭（输入结束）时正常退出
    let o = run_with_stdin(&[], "");
    assert!(o.status.success());
    let out = stdout(&o);
    assert!(out.starts_with("用法：rhumb -i input_path"), "{out}");
    assert!(out.contains("  -i*"), "{out}");
    assert!(
        out.contains("缺少必需参数：-i -d -n") && out.contains("回车：执行"),
        "{out}"
    );
    assert!(!out.contains("按回车键退出"));
}

#[test]
fn interactive_mode_accumulates_parameters_overrides_and_runs() {
    let d = workdir("interactive");
    let input = write_csv(&d, "in.csv", "ID,LNG,LAT\n1,-4.0,5.3\n2,-4.1,5.4\n");
    let out = d.join("out");
    let script = format!(
        "-i \"{}\"\n-d \"{}\" -n Wrong\n-n Right -ocs EPSG:4326\n-ocs 32630\n-o maybe\n?\n? -ics\n\n\nq\n",
        s(&input),
        s(&out)
    );
    let o = run_with_stdin(&[], &script);
    let so = stdout(&o);
    assert!(o.status.success(), "{so}{}", stderr(&o));
    // 每次输入后显示当前参数和默认值；后输入的覆盖先前的
    assert!(so.contains("缺少必需参数：-d -n"), "{so}");
    assert!(
        so.contains("WGS84") && so.contains("自动选择 WGS 84 / UTM"),
        "{so}"
    );
    // 无效输入只报错，不影响已有参数
    assert!(so.contains("-o 只接受 y 或 n"), "{so}");
    // 帮助：完整帮助与单项帮助
    assert!(
        so.contains("必需参数：") && so.contains("可选参数："),
        "{so}"
    );
    assert!(so.contains("输入表中经纬度所在的坐标系"), "{so}");
    // 空行开始转换：用的是最后一次输入的名称和输出坐标系
    assert!(
        so.contains("Rhumb 处理完成") && so.contains("输出坐标系：EPSG:32630"),
        "{so}"
    );
    assert!(out.join("Right.shp").exists() && !out.join("Wrong.shp").exists());
    // 转换完成后不退出，继续等待：再按一次回车就是下一次转换（不覆盖，自动改名为 Right_1）
    assert!(
        out.join("Right_1.shp").exists(),
        "第二次转换应当生成 Right_1.shp"
    );
    assert!(
        so.contains("上一次执行结果：成功") && so.contains("已存在同名输出，本次改用名称：Right_1"),
        "{so}"
    );
}

#[test]
fn interactive_run_reports_missing_parameters_and_keeps_going() {
    let d = workdir("interactive_missing");
    let input = write_csv(&d, "in.csv", "LNG,LAT\n1,2\n");
    let o = run_with_stdin(
        &[],
        &format!("\n-i /no/such.csv\n-i \"{}\"\n\nq\n", s(&input)),
    );
    assert!(o.status.success());
    let e = stdout(&o); // 错误显示在参数界面的状态行里
    assert!(
        e.contains("缺少必需参数：-i -d -n")
            && e.contains("输入文件不存在")
            && e.contains("缺少必需参数：-d -n"),
        "{e}"
    );
}

#[test]
fn missing_proj_db_is_an_error_but_help_still_works() {
    let d = workdir("noproj");
    let input = write_csv(&d, "in.csv", "LNG,LAT\n1,2\n");
    let out = d.join("out");
    // 把 exe 复制到临时目录再运行：这样 exe 旁边一定没有 proj9\share，
    // 测试结果就不会受 target\debug 里是否放过 proj9 的影响（程序也会在 exe 旁边查找 proj.db）
    let bin_copy = d.join(if cfg!(windows) {
        "rhumb_copy.exe"
    } else {
        "rhumb_copy"
    });
    std::fs::copy(env!("CARGO_BIN_EXE_rhumb"), &bin_copy).unwrap();
    let bin = s(&bin_copy);
    // 既没有程序目录下的 proj9/share，也没有有效的 PROJ_DATA / PROJ_LIB
    let o = Command::new(bin)
        .args(["-i", s(&input), "-d", s(&out), "-n", "P"])
        .env_remove("PROJ_DATA")
        .env_remove("PROJ_LIB")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("proj.db"), "{}", stderr(&o));
    assert!(!out.exists(), "出错时不应写出任何内容");
    // 环境变量指向没有 proj.db 的目录同样报错
    let o = Command::new(bin)
        .args(["-i", s(&input), "-d", s(&out), "-n", "P"])
        .env("PROJ_DATA", s(&d))
        .env_remove("PROJ_LIB")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    // 显示帮助不需要 proj.db
    let o = Command::new(bin)
        .arg("?")
        .env_remove("PROJ_DATA")
        .env_remove("PROJ_LIB")
        .output()
        .unwrap();
    assert!(o.status.success());
}

#[test]
fn sorting_with_mixed_values_does_not_crash_the_program() {
    let d = workdir("sortmix");
    let mut csv = String::from("ID,LNG,LAT,K\n");
    let pool = ["9", "10", "1a", "100", "2b", "a", "B", "7", "nan", "", "33"];
    for i in 0..400 {
        csv += &format!(
            "{i},{},{},{}\n",
            1.0 + (i % 50) as f64 * 0.01,
            2.0,
            pool[(i * 7 + i / 3) % pool.len()]
        );
    }
    let input = write_csv(&d, "in.csv", &csv);
    let out = d.join("out");
    let o = run(&["-i", s(&input), "-d", s(&out), "-n", "P", "-seq", "K"]);
    assert!(o.status.success(), "{}", stderr(&o));
}

#[test]
fn gbk_semicolon_csv_works_end_to_end() {
    let d = workdir("enc");
    let out = d.join("out");
    let (gbk, _, _) = encoding_rs::GBK.encode("经度;纬度;名称\n-4;5;测试点\n");
    let input = d.join("gbk.csv");
    std::fs::write(&input, &*gbk).unwrap();
    let o = run(&["-i", s(&input), "-d", s(&out), "-n", "G"]);
    assert!(o.status.success(), "{}{}", stdout(&o), stderr(&o));
    let (fields, rows) = read_layer(&Dataset::open(out.join("G.shp")).unwrap(), None);
    assert_eq!(&names(&fields)[..3], ["经度", "纬度", "名称"]);
    assert_eq!(rows[0][2].as_deref(), Some("测试点"));
}

// ---- 输入坐标系 -ics ----

// 读取第一个要素的点坐标
fn first_point(shp: &Path) -> (f64, f64) {
    let ds = Dataset::open(shp).unwrap();
    let mut layer = ds.layer(0).unwrap();
    let f = layer.features().next().unwrap();
    let (x, y, _) = f.geometry().unwrap().get_point(0);
    (x, y)
}

#[test]
fn projected_input_is_converted_to_the_requested_output_crs() {
    let d = workdir("ics_proj");
    // EPSG:32630 下的 (250643.2616, 589597.1677) 即 WGS 84 的 (-5.25, 5.33)
    let input = write_csv(&d, "in.csv", "ID,X,Y\n1,250643.2616,589597.1677\n");
    let out = d.join("out");
    let o = run(&[
        "-i",
        s(&input),
        "-d",
        s(&out),
        "-n",
        "P",
        "-ics",
        "EPSG:32630",
        "-ocs",
        "4326",
    ]);
    assert!(o.status.success(), "{}{}", stdout(&o), stderr(&o));
    assert!(
        stdout(&o).contains("输入坐标系：EPSG:32630")
            && stdout(&o).contains("输出坐标系：EPSG:4326"),
        "{}",
        stdout(&o)
    );
    let (x, y) = first_point(&out.join("P.shp"));
    assert!(
        (x + 5.25).abs() < 1e-6 && (y - 5.33).abs() < 1e-6,
        "{x},{y}"
    );
    // 报告里记录输入坐标系；原始 X/Y 保存在 LNG_DD / LAT_DD
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("P_report.json")).unwrap()).unwrap();
    assert_eq!(json["input_crs"], "EPSG:32630");
    let (_, rows) = read_layer(&Dataset::open(out.join("P.shp")).unwrap(), None);
    assert!(
        rows[0][4].as_deref().unwrap().starts_with("250643.26"),
        "{:?}",
        rows[0]
    );
}

#[test]
fn projected_input_without_output_crs_selects_utm_from_its_lonlat() {
    let d = workdir("ics_auto");
    let input = write_csv(&d, "in.csv", "X,Y\n250643.2616,589597.1677\n");
    let out = d.join("out");
    let o = run(&["-i", s(&input), "-d", s(&out), "-n", "P", "-ics", "32630"]);
    assert!(o.status.success(), "{}{}", stdout(&o), stderr(&o));
    assert!(
        stdout(&o).contains("输出坐标系：EPSG:32630"),
        "{}",
        stdout(&o)
    );
    let (x, y) = first_point(&out.join("P.shp"));
    assert!(
        (x - 250643.2616).abs() < 0.01 && (y - 589597.1677).abs() < 0.01,
        "{x},{y}"
    );
}

#[test]
fn geographic_input_crs_other_than_wgs84_is_accepted_and_ranges_are_still_checked() {
    let d = workdir("ics_cgcs");
    let input = write_csv(&d, "in.csv", "LNG,LAT\n-4.0,5.3\n500000,5.3\n");
    let out = d.join("out");
    let o = run(&[
        "-i",
        s(&input),
        "-d",
        s(&out),
        "-n",
        "P",
        "-ics",
        "CGCS2000",
        "-ocs",
        "WGS84",
    ]);
    assert!(o.status.success(), "{}{}", stdout(&o), stderr(&o));
    assert!(
        stdout(&o).contains("输入坐标系：EPSG:4490")
            && stdout(&o).contains("成功记录：1")
            && stdout(&o).contains("失败记录：1"),
        "{}",
        stdout(&o)
    );
    let (x, y) = first_point(&out.join("P.shp"));
    assert!((x + 4.0).abs() < 1e-4 && (y - 5.3).abs() < 1e-4, "{x},{y}");
}

#[test]
fn default_input_crs_is_wgs84_so_projected_numbers_are_rejected() {
    let d = workdir("ics_default");
    let input = write_csv(&d, "in.csv", "X,Y\n250643.2616,589597.1677\n");
    let out = d.join("out");
    let o = run(&["-i", s(&input), "-d", s(&out), "-n", "P"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        stderr(&o).contains("没有可输出的有效坐标记录"),
        "{}",
        stderr(&o)
    );
    let o = run(&["-i", s(&input), "-d", s(&out), "-n", "P", "-ics", "WGS84"]); // 显式写 WGS84 与默认一致
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn bad_input_crs_is_a_clear_error_before_anything_is_written() {
    let d = workdir("ics_bad");
    let input = write_csv(&d, "in.csv", "LNG,LAT\n1,2\n");
    let out = d.join("out");
    let o = run(&[
        "-i",
        s(&input),
        "-d",
        s(&out),
        "-n",
        "P",
        "-ics",
        "EPSG:abc",
    ]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("无效 EPSG 代码"), "{}", stderr(&o));
    assert!(!out.exists());
}
