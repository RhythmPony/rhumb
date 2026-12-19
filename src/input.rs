use std::{fs, path::Path}; // fs：读取文件；Path：路径处理
use calamine::{open_workbook_auto, Reader}; // calamine：读取 Excel；open_workbook_auto 按扩展名自动选 xls/xlsx；Reader 是读取工作表所需的 trait
use encoding_rs::WINDOWS_1252; // 西欧单字节编码，作为 UTF-8 解码失败时的回退编码
use crate::error::{RhumbError, Result}; // 引入错误类型与 Result 别名

// 输入表：表头 + 数据行，所有单元格统一为字符串，后续再解析成坐标
pub struct InputTable {
    pub headers: Vec<String>,   // 表头（第一行）
    pub rows: Vec<Vec<String>>, // 数据行（不含表头）
    pub rows_len: usize,        // 数据行数，创建时记录，供报告统计总记录数（与 rows.len() 初始值相同）
}

impl InputTable {
    // 按扩展名读取输入文件，返回 InputTable
    pub fn read(path: &str) -> Result<Self> {
        let p = Path::new(path); // 把字符串路径转成 Path
        // 文件不存在（或是目录）直接报错
        if !p.is_file() {
            return Err(RhumbError::Input(format!("找不到输入文件：{}", p.display())));
        }
        // 取扩展名并转小写；没有扩展名则为空串
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
        // 按扩展名分发到不同读取函数，得到 (表头, 数据行)
        let (headers, rows) = match ext.as_str() {
            "csv" => read_csv(p)?,
            "xls" | "xlsx" => read_excel(p)?,
            _ => return Err(RhumbError::Input(format!("不支持的文件格式：.{ext}，仅支持 CSV/XLS/XLSX"))),
        };
        let rows_len = rows.len(); // 在 rows 被移动进结构体之前先记下行数
        Ok(Self { headers, rows, rows_len }) // 字段名与变量名同名，使用简写
    }
}

// 读取 CSV：先整体读入内存并解码为文本，再交给 csv 库解析
fn read_csv(path: &Path) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    let bytes = fs::read(path)?; // 一次性读入整个文件的原始字节
    // 先按 UTF-8 解码（encoding_rs 的 decode 会自动识别并去掉 BOM）；返回 (文本, 实际编码, 是否出现无法解码的字节)
    let (text, _, had_errors) = encoding_rs::UTF_8.decode(&bytes);
    // UTF-8 解码有错误时回退为 Windows-1252；否则使用 UTF-8 结果
    // 【BUG 隐患】中文 Windows 上 Excel 另存的 CSV 通常是 GBK(GB18030)，回退到 Windows-1252 会得到乱码，
    //   对中文用户应改为回退 encoding_rs::GBK（README 也承认了这一限制）
    // !!!这个要怎么解决呢
    let decoded = if had_errors { WINDOWS_1252.decode(&bytes).0.into_owned() } else { text.into_owned() };
    // 构造 CSV 读取器：第一行是表头；flexible(true) 允许各行列数不一致，不会因列数不齐而报错
    // 【可优化】分隔符固定为逗号；欧洲区域设置的 Excel 导出的是分号分隔，可自动探测 , ; \t
    // !!!帮我优化，两者都支持
    let mut rdr = csv::ReaderBuilder::new().has_headers(true).flexible(true).from_reader(decoded.as_bytes());
    // 读取表头：逐列去首尾空白并去掉可能残留的 BOM 字符(U+FEFF)，收集成 Vec<String>
    // （decode 已经去除 BOM，所以 trim_start_matches 多数情况下是多余的双保险）
    let headers = rdr.headers()?.iter().map(|s| s.trim().trim_start_matches('\u{feff}').to_string()).collect::<Vec<_>>();
    let mut rows = Vec::new(); // 存放所有数据行
    for rec in rdr.records() {
        let r = rec?; // 单条记录解析失败则整体报错
        rows.push(r.iter().map(|s| s.to_string()).collect()); // 每个单元格转成 String，组成一行
    }
    // 【可优化】csv 库会跳过空行，且一条记录可能跨多行（引号内换行），
    //   所以后面用“序号+2”推算的源行号会和文件里真实的行号不一致；可改用 rec.position() 取真实行号
    // !!!帮我优化
    Ok((headers, rows))
}

// 读取 Excel（xls/xlsx）的第一个工作表
fn read_excel(path: &Path) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    // 打开工作簿；失败转成带中文说明的 Input 错误
    let mut workbook = open_workbook_auto(path).map_err(|e| RhumbError::Input(format!("Excel 打开失败：{e}")))?;
    // 取第 0 个工作表的数据区域：没有工作表 → 报错；读取出错 → 报错
    let range = workbook
        .worksheet_range_at(0)
        .ok_or_else(|| RhumbError::Input("Excel 文件没有工作表".into()))?
        .map_err(|e| RhumbError::Input(format!("Excel 工作表读取失败：{e}")))?;
    let mut iter = range.rows(); // 按行迭代的迭代器
    // 第一行作为表头：为空则报错；每个单元格转字符串并去空白
    let headers = iter
        .next()
        .ok_or_else(|| RhumbError::Input("Excel 工作表为空".into()))?
        .iter()
        .map(|v| v.to_string().trim().to_string())
        .collect::<Vec<_>>();
    // 其余行作为数据行；单元格统一用 to_string() 转成文本（空单元格得到空串）
    // 【可优化】range.rows() 从“已用区域”的第一个非空单元格开始；若表格上方有空行，
    //   后面推算的源行号会比 Excel 里实际行号偏小，可用 range.start() 加上偏移量
    // !!!帮我优化
    let rows = iter.map(|r| r.iter().map(|v| v.to_string()).collect()).collect();
    Ok((headers, rows))
}
