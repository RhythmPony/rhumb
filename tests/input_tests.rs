// 输入读取测试：GBK 编码、分号/制表符分隔、真实行号、Excel 表头不在第一行
use rhumb::input::InputTable;
use std::path::{Path, PathBuf};

// 在系统临时目录下写一个测试文件，返回路径（文件名带进程号避免并行冲突）
fn write_tmp(name: &str, bytes: &[u8]) -> PathBuf {
    let p = std::env::temp_dir().join(format!("rhumb_test_{}_{}", std::process::id(), name));
    std::fs::write(&p, bytes).unwrap();
    p
}

fn read(p: &Path) -> InputTable {
    InputTable::read(p.to_str().unwrap()).unwrap()
}

#[test]
fn utf8_with_bom() {
    let p = write_tmp("bom.csv", b"\xEF\xBB\xBFLNG,LAT,\xE5\x90\x8D\xE7\xA7\xB0\n1,2,\xE7\x82\xB9\n");
    let t = read(&p);
    assert_eq!(t.headers, ["LNG", "LAT", "名称"]);
    assert_eq!(t.rows, [["1", "2", "点"]]);
}

#[test]
fn gbk_csv_is_decoded_not_garbled() {
    // 中文 Windows 上 Excel 另存的 CSV 通常是 GBK；"经度,纬度,名称\n1,2,测试点\n" 的 GBK 字节
    let (bytes, _, _) = encoding_rs::GBK.encode("经度,纬度,名称\n1,2,测试点\n");
    let p = write_tmp("gbk.csv", &bytes);
    let t = read(&p);
    assert_eq!(t.headers, ["经度", "纬度", "名称"]);
    assert_eq!(t.rows[0][2], "测试点");
}

#[test]
fn semicolon_and_tab_delimiters() {
    let p = write_tmp("semi.csv", b"LNG;LAT;N\n1;2;a\n3;4;b\n");
    let t = read(&p);
    assert_eq!(t.headers, ["LNG", "LAT", "N"]);
    assert_eq!(t.rows.len(), 2);
    let p = write_tmp("tab.csv", b"LNG\tLAT\tN\n1\t2\ta\n");
    let t = read(&p);
    assert_eq!(t.headers, ["LNG", "LAT", "N"]);
    // 逗号分隔、且单元格里含分号（在引号内）仍按逗号处理
    let p = write_tmp("comma_quoted.csv", b"LNG,LAT,N\n1,2,\"a;b;c\"\n");
    let t = read(&p);
    assert_eq!(t.rows[0], ["1", "2", "a;b;c"]);
}

#[test]
fn csv_row_numbers_are_real_file_lines() {
    // 第 3 行是空行，csv 库会跳过；一条记录的引号内还含换行。真实行号应分别是 2、4、5（该记录占 5-6 行）、7
    let p = write_tmp("lines.csv", b"LNG,LAT,N\n1,2,a\n\n3,4,b\n5,6,\"x\ny\"\n7,8,c\n");
    let t = read(&p);
    assert_eq!(t.rows.len(), 4);
    assert_eq!(t.row_numbers, [2, 4, 5, 7]);
    assert_eq!(t.rows_len, 4);
}

#[test]
fn excel_row_numbers_match_the_sheet_when_header_is_not_on_row_1() {
    // 夹具：表头在第 3 行；数据在第 4、5 行，第 6 行为空行，第 7 行是 "abc" 错误行
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/offset_header.xlsx");
    let t = read(&p);
    assert_eq!(t.headers, ["ID", "经度", "纬度", "名称"]);
    assert_eq!(t.row_numbers, [4, 5, 6, 7], "行号必须与 Excel 里看到的一致");
    assert_eq!(t.rows[3][1], "abc");
    assert_eq!(t.rows[2].iter().filter(|c| !c.is_empty()).count(), 0, "第 6 行是空行");
}

#[test]
fn unsupported_and_missing_files() {
    let p = write_tmp("x.txt", b"a");
    assert!(InputTable::read(p.to_str().unwrap()).unwrap_err().to_string().contains("不支持的文件格式"));
    assert!(InputTable::read("definitely/not/here.csv").unwrap_err().to_string().contains("找不到输入文件"));
}

#[test]
fn csv_row_numbers_with_crlf_and_consecutive_blank_lines() {
    // Windows 换行；表头前有 2 个空行；数据之间有 2 个连续空行。真实行号：表头第 3 行，数据在第 4、7 行
    let p = write_tmp("crlf.csv", b"\r\n\r\nLNG,LAT\r\n1,2\r\n\r\n\r\n3,4\r\n");
    let t = read(&p);
    assert_eq!(t.headers, ["LNG", "LAT"]);
    assert_eq!(t.row_numbers, [4, 7]);
}
