use std::{fs, path::Path}; // fs：读取文件；Path：路径处理
use calamine::{open_workbook_auto, Reader}; // calamine：读取 Excel；open_workbook_auto 按扩展名自动选 xls/xlsx；Reader 是读取工作表所需的 trait
use encoding_rs::{GB18030, UTF_8, WINDOWS_1252}; // UTF-8；GB18030（GBK 的超集，中文 Windows 常见编码）；Windows-1252（西欧单字节编码，最后的回退）
use crate::error::{RhumbError, Result}; // 引入错误类型与 Result 别名

// 读取函数的返回值：(表头, 数据行, 每个数据行的真实行号)
type RawTable = (Vec<String>, Vec<Vec<String>>, Vec<usize>);

// 输入表：表头 + 数据行，所有单元格统一为字符串，后续再解析成坐标
#[derive(Debug)] // 允许 {:?} 打印（测试里的 unwrap_err 也需要它）
pub struct InputTable {
    pub headers: Vec<String>,     // 表头（第一行）
    pub rows: Vec<Vec<String>>,   // 数据行（不含表头）
    pub row_numbers: Vec<usize>,  // 每个数据行在源文件中的真实行号（1 开始），与 rows 一一对应，用于错误报告定位
    pub rows_len: usize,          // 数据行数，创建时记录，供报告统计总记录数（与 rows.len() 初始值相同）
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
        // 按扩展名分发到不同读取函数，得到 (表头, 数据行, 数据行的真实行号)
        let (headers, rows, row_numbers) = match ext.as_str() {
            "csv" => read_csv(p)?,
            "xls" | "xlsx" => read_excel(p)?,
            _ => return Err(RhumbError::Input(format!("不支持的文件格式：.{ext}，仅支持 CSV/XLS/XLSX"))),
        };
        let rows_len = rows.len(); // 在 rows 被移动进结构体之前先记下行数
        Ok(Self { headers, rows, row_numbers, rows_len })
    }
}

// 字节 → 文本。顺序：UTF-8（含 BOM 自动识别）→ GB18030（中文 Windows 的 CSV 常见）→ Windows-1252 兜底
// 说明：个别西欧编码文件恰好也是合法的 GB18030 字节序列，会被误判；遇到这种情况请先另存为 UTF-8
fn decode_text(bytes: &[u8]) -> String {
    // UTF_8.decode 会识别并去掉 BOM（也能识别 UTF-16 的 BOM）；返回 (文本, 实际编码, 是否出现无法解码的字节)
    let (text, _, had_errors) = UTF_8.decode(bytes);
    if !had_errors {
        return text.into_owned();
    }
    let (gb, _, gb_errors) = GB18030.decode(bytes);
    if !gb_errors {
        return gb.into_owned();
    }
    WINDOWS_1252.decode(bytes).0.into_owned()
}

// 根据首个非空行猜测分隔符：在双引号之外统计逗号、分号、制表符各出现几次，取最多者；都没有或并列时用逗号
// （欧洲区域设置的 Excel 导出的 CSV 用分号分隔；“文本(制表符分隔)”导出的用制表符）
fn detect_delimiter(text: &str) -> u8 {
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let (mut comma, mut semi, mut tab) = (0usize, 0usize, 0usize);
    let mut in_quotes = false; // 是否处于双引号包裹的单元格内部
    for c in first.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => comma += 1,
            ';' if !in_quotes => semi += 1,
            '\t' if !in_quotes => tab += 1,
            _ => {}
        }
    }
    if tab > comma && tab >= semi {
        b'\t'
    } else if semi > comma {
        b';'
    } else {
        b','
    }
}

// 读取 CSV：先整体读入内存并解码为文本，再交给 csv 库解析
fn read_csv(path: &Path) -> Result<RawTable> {
    let bytes = fs::read(path)?; // 一次性读入整个文件的原始字节
    let decoded = decode_text(&bytes); // 自动选择编码解码
    let delimiter = detect_delimiter(&decoded); // 自动识别分隔符
    // 构造 CSV 读取器：第一行是表头；flexible(true) 允许各行列数不一致，不会因列数不齐而报错
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(decoded.as_bytes());
    // 读取表头：逐列去首尾空白并去掉可能残留的 BOM 字符(U+FEFF)，收集成 Vec<String>
    let headers = rdr.headers()?.iter().map(|s| s.trim().trim_start_matches('\u{feff}').to_string()).collect::<Vec<_>>();
    let mut rows = Vec::new(); // 存放所有数据行
    let mut row_numbers = Vec::new(); // 每条数据记录在文件中的真实行号
    // 记录每个换行符(\n)在文本中的字节位置，用来把“记录起始的字节偏移”换算成行号。
    // 不直接用 csv 的 position().line()：它不统计被跳过的空行，遇到空行后行号就会偏小
    let newlines: Vec<usize> = decoded.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i).collect();
    for rec in rdr.records() {
        let r = rec?; // 单条记录解析失败则整体报错
        // 行号 = 该记录起始位置之前的换行符个数 + 1；一条记录跨多行（引号内换行）时取它起始的那一行
        let line = match r.position() {
            Some(pos) => {
                // 记录的起始偏移指向“解析开始处”，其中包含被 csv 跳过的空行；
                // 空行只由换行符组成，所以向后跳过 \r \n，才是记录真正开始的位置
                let bytes = decoded.as_bytes();
                let mut start = pos.byte() as usize;
                while start < bytes.len() && (bytes[start] == b'\n' || bytes[start] == b'\r') {
                    start += 1;
                }
                newlines.partition_point(|&n| n < start) + 1
            }
            None => rows.len() + 2, // 取不到位置时才退回估算值
        };
        row_numbers.push(line);
        rows.push(r.iter().map(|s| s.to_string()).collect()); // 每个单元格转成 String，组成一行
    }
    Ok((headers, rows, row_numbers))
}

// 读取 Excel（xls/xlsx）的第一个工作表
fn read_excel(path: &Path) -> Result<RawTable> {
    // 打开工作簿；失败转成带中文说明的 Input 错误
    let mut workbook = open_workbook_auto(path).map_err(|e| RhumbError::Input(format!("Excel 打开失败：{e}")))?;
    // 取第 0 个工作表的数据区域：没有工作表 → 报错；读取出错 → 报错
    let range = workbook
        .worksheet_range_at(0)
        .ok_or_else(|| RhumbError::Input("Excel 文件没有工作表".into()))?
        .map_err(|e| RhumbError::Input(format!("Excel 工作表读取失败：{e}")))?;
    // range 从“已用区域”的第一个非空单元格开始；start() 给出它在整张工作表里的（行, 列）位置（0 起算）
    // 表头所在的工作表行（0 起算）；取不到时按第 1 行处理
    let header_row0 = range.start().map(|(r, _)| r as usize).unwrap_or(0);
    let mut iter = range.rows(); // 按行迭代的迭代器
    // 第一行作为表头：为空则报错；每个单元格转字符串并去空白
    let headers = iter
        .next()
        .ok_or_else(|| RhumbError::Input("Excel 工作表为空".into()))?
        .iter()
        .map(|v| v.to_string().trim().to_string())
        .collect::<Vec<_>>();
    // 其余行作为数据行；单元格统一用 to_string() 转成文本（空单元格得到空串）
    let rows: Vec<Vec<String>> = iter.map(|r| r.iter().map(|v| v.to_string()).collect()).collect();
    // 第 k 个数据行的真实行号 = 表头行(1 起算) + 1 + k = header_row0 + 2 + k，与 Excel 里看到的行号一致
    let row_numbers = (0..rows.len()).map(|k| header_row0 + 2 + k).collect();
    Ok((headers, rows, row_numbers))
}
