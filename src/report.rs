use std::{fs, path::{Path, PathBuf}}; // fs：创建目录、写文件；Path/PathBuf：路径处理
use serde::Serialize; // serde 序列化 trait，用于把报告结构体转成 JSON
use crate::error::Result; // 统一的 Result 别名

// 处理报告：最终序列化为 JSON 文件
#[derive(Serialize)]
pub struct ProcessingReport {
    pub tool: String,             // 工具名，固定为 "rhumb"
    pub input: String,            // 输入文件路径
    pub output_directory: String, // 输出目录（或 .gdb 路径）
    pub output_name: String,      // 输出名称
    pub output_crs: String,       // 输出坐标系描述（如 EPSG:32630）
    pub input_records: usize,     // 输入数据行数
    pub success_records: usize,   // 成功转换的记录数
    pub failed_records: usize,    // 失败记录数
    pub output_path: String,      // 实际输出的文件/图层路径（写完输出后才填）
    pub error_report: Option<String>, // 错误记录 CSV 的路径；没有错误时为 None（JSON 中是 null）
}

impl ProcessingReport {
    // 创建报告；输出路径和错误报告路径在流程后面才知道，先留空
    // 【可优化】7 个位置参数容易传错顺序（clippy: too_many_arguments），可改用结构体或构建器
    // !!!帮我优化
    pub fn new(input: &str, dir: &str, name: &str, crs: &str, total: usize, success: usize, failed: usize) -> Self {
        Self {
            tool: "rhumb".into(),
            input: input.into(),
            output_directory: dir.into(),
            output_name: name.into(),
            output_crs: crs.into(),
            input_records: total,
            success_records: success,
            failed_records: failed,
            output_path: String::new(), // 稍后由 main 填入
            error_report: None,         // 稍后由 main 填入
        }
        // 【可优化】报告里可再加入时间戳、工具版本，便于追溯
        // !!!帮我优化
    }
}

// 一条错误记录：对应错误 CSV 的一行
// 【可优化】这里派生了 Serialize 但实际没用到（write_error_csv 是手写 write_record），可以统一为 serialize
// !!!帮我优化
#[derive(Serialize)]
pub struct ErrorRecord {
    source_row: usize,  // 源表行号
    longitude: String,  // 原始经度文本
    latitude: String,   // 原始纬度文本
    error: String,      // 错误原因
}

impl ErrorRecord {
    // 由 &str 构造：复制成自有 String
    pub fn new(row: usize, lng: &str, lat: &str, error: &str) -> Self {
        Self { source_row: row, longitude: lng.into(), latitude: lat.into(), error: error.into() }
    }
}

// 计算报告类文件的存放目录与文件名
// 输出到 .gdb 时：报告不能放进 .gdb 里，改放到 .gdb 的上一级目录，文件名形如 “gdb名_图层名_后缀”
// 输出到普通目录时：放在该目录里，文件名形如 “图层名_后缀”
fn report_location(dir: &str, name: &str, suffix: &str) -> (PathBuf, String) {
    let d = Path::new(dir);
    // 判断扩展名是不是 gdb（不区分大小写）
    if d.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("gdb")).unwrap_or(false) {
        // 上级目录；路径只有一段（上级为空）时用当前目录 "."
        let parent = d.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        // 取 .gdb 的主文件名（去掉扩展名）；取不到就用 "geodatabase"
        let gdb = d.file_stem().and_then(|x| x.to_str()).unwrap_or("geodatabase");
        (parent.to_path_buf(), format!("{gdb}_{name}_{suffix}"))
    } else {
        (d.to_path_buf(), format!("{name}_{suffix}"))
    }
}

// 写错误记录 CSV；没有错误时不写文件，返回 Ok(None)
pub fn write_error_csv(dir: &str, name: &str, errors: &[ErrorRecord]) -> Result<Option<PathBuf>> {
    if errors.is_empty() {
        return Ok(None);
    }
    let (report_dir, file_name) = report_location(dir, name, "errors.csv"); // 目录与文件名
    fs::create_dir_all(&report_dir)?; // 目录不存在就创建（含多级）
    let p = report_dir.join(file_name); // 完整文件路径
    // 创建 CSV 写入器并写表头
    // 【可优化】文件没有 UTF-8 BOM，而错误原因是中文；用 Excel 直接双击打开会显示乱码，可先写入 "\u{FEFF}"
    // !!!帮我优化
    let mut w = csv::Writer::from_path(&p)?;
    w.write_record(["source_row", "longitude_raw", "latitude_raw", "error"])?;
    // 逐条写入错误记录（clone 只是为了得到相同类型的 String 数组，可以改为借用 &str 避免复制）
    // !!!帮我优化
    for e in errors {
        w.write_record([e.source_row.to_string(), e.longitude.clone(), e.latitude.clone(), e.error.clone()])?;
    }
    w.flush()?; // 确保缓冲区全部落盘
    Ok(Some(p))
}

// 写处理报告 JSON，返回文件路径
// 【可优化】报告文件每次直接覆盖，而输出矢量文件则“已存在就拒绝覆盖”，两者策略不一致
// !!!帮我优化，新增了override参数，改为一致的
pub fn write_report(dir: &str, name: &str, report: &ProcessingReport) -> Result<PathBuf> {
    let (report_dir, file_name) = report_location(dir, name, "report.json");
    fs::create_dir_all(&report_dir)?;
    let p = report_dir.join(file_name);
    // to_string_pretty 生成带缩进的 JSON；序列化失败（实际上不会）则退化为 "{}"，把错误悄悄吞掉
    fs::write(&p, serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".into()))?;
    Ok(p)
}
