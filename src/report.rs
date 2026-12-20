use std::{fs, io::Write, path::{Path, PathBuf}}; // fs：创建目录、写文件；Write：写入 BOM 字节；Path/PathBuf：路径处理
use serde::Serialize; // serde 序列化 trait，用于把结构体转成 JSON / CSV
use crate::error::{RhumbError, Result}; // 错误类型与 Result 别名

// 处理报告：最终序列化为 JSON 文件
#[derive(Serialize)]
pub struct ProcessingReport {
    pub tool: String,              // 工具名，固定为 "Rhumb"
    pub tool_version: String,      // 工具版本（取自 Cargo.toml），便于追溯是哪个版本生成的
    pub generated_at_unix: u64,    // 生成时间（Unix 时间戳，秒）
    pub input: String,             // 输入文件路径
    pub output_directory: String,  // 输出目录（或 .gdb 路径）
    pub output_name: String,       // 输出名称
    pub input_crs: String,         // 输入坐标系描述（如 EPSG:4326）
    pub output_crs: String,        // 输出坐标系描述（如 EPSG:32630）
    pub input_records: usize,      // 输入数据行数
    pub success_records: usize,    // 成功转换的记录数
    pub failed_records: usize,     // 失败记录数
    pub output_path: String,       // 实际输出的文件/图层路径（写完输出后才填）
    pub error_report: Option<String>, // 错误记录 CSV 的路径；没有错误时为 None（JSON 中是 null）
}

impl ProcessingReport {
    // 创建报告：只需基本信息，其余统计数据由调用方随后逐项填写（避免 7 个位置参数容易传错顺序）
    pub fn new(input: &str, dir: &str, name: &str) -> Self {
        // 当前时间：距 1970-01-01 的秒数；系统时钟异常时记为 0
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Self {
            tool: "Rhumb".into(),
            tool_version: env!("CARGO_PKG_VERSION").into(), // 编译期读取 Cargo.toml 里的 version
            generated_at_unix: now,
            input: input.into(),
            output_directory: dir.into(),
            output_name: name.into(),
            input_crs: String::new(),  // 稍后填
            output_crs: String::new(), // 稍后填
            input_records: 0,
            success_records: 0,
            failed_records: 0,
            output_path: String::new(), // 稍后填
            error_report: None,         // 稍后填
        }
    }
}

// 一条错误记录：对应错误 CSV 的一行（serde 的 rename 决定了 CSV 表头里的列名）
#[derive(Serialize)]
pub struct ErrorRecord {
    source_row: usize, // 源表行号
    #[serde(rename = "longitude_raw")]
    longitude: String, // 原始经度文本
    #[serde(rename = "latitude_raw")]
    latitude: String, // 原始纬度文本
    error: String, // 错误原因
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

// 错误记录 CSV 与处理报告 JSON 的完整路径：返回 (错误 CSV 路径, 处理报告路径)
// 供写入函数和“同名检测”共用，保证两处对文件名的理解一致
pub fn report_paths(dir: &str, name: &str) -> (PathBuf, PathBuf) {
    let (d1, f1) = report_location(dir, name, "errors.csv");
    let (d2, f2) = report_location(dir, name, "report.json");
    (d1.join(f1), d2.join(f2))
}

// 写错误记录 CSV；没有错误时不写文件，返回 Ok(None)
// 是否覆盖已有文件由上游决定：-o n 时 name 已被换成不与任何已有文件重名的名称，-o y 时直接覆盖
pub fn write_error_csv(dir: &str, name: &str, errors: &[ErrorRecord]) -> Result<Option<PathBuf>> {
    if errors.is_empty() {
        return Ok(None);
    }
    let p = report_paths(dir, name).0; // 完整文件路径
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent)?; // 目录不存在就创建（含多级）
    }
    // 先写入 UTF-8 BOM（EF BB BF）：Excel 凭它才能把文件识别为 UTF-8，否则中文错误原因会显示成乱码
    let mut file = fs::File::create(&p)?;
    file.write_all(b"\xEF\xBB\xBF")?;
    // 用 serde 直接序列化每条记录（按引用写出，不再复制字符串）；第一条写入时会自动输出表头
    let mut w = csv::Writer::from_writer(file);
    for e in errors {
        w.serialize(e)?;
    }
    w.flush()?; // 确保缓冲区全部落盘
    Ok(Some(p))
}

// 覆盖模式下，本次运行没有错误时，删除上一次运行遗留的错误记录 CSV，避免用户误把旧错误当成本次的结果
pub fn remove_stale_error_csv(dir: &str, name: &str) -> Result<()> {
    match fs::remove_file(report_paths(dir, name).0) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()), // 本来就没有：正常
        Err(e) => Err(e.into()),
    }
}

// 写处理报告 JSON，返回文件路径（覆盖规则同上）
pub fn write_report(dir: &str, name: &str, report: &ProcessingReport) -> Result<PathBuf> {
    let p = report_paths(dir, name).1;
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent)?;
    }
    // to_string_pretty 生成带缩进的 JSON；序列化失败时如实报错，而不是悄悄写出空的 "{}"
    let json = serde_json::to_string_pretty(report).map_err(|e| RhumbError::Data(format!("处理报告序列化失败：{e}")))?;
    fs::write(&p, json)?;
    Ok(p)
}
