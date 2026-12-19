use crate::error::{RhumbError, Result}; // 引入错误类型与 Result 别名

// 命令行解析结果：保存用户传入的各个参数
#[derive(Debug, Clone)] // 允许 {:?} 调试打印与克隆
pub struct Args {
    pub input: String,                     // -i / --input：输入文件路径（CSV / XLS / XLSX）
    pub output_dir: String,                // -d / --directory：输出目录，或以 .gdb 结尾的文件地理数据库路径
    pub name: String,                      // -n / --name：输出文件名 / 图层名
    pub coordinate_system: Option<String>, // -cs / --coordinate-system：输出坐标系；None = 自动选 UTM
    pub seq: Option<String>,               // -seq / --sequence：排序字段；None = 保持输入顺序
    pub lng: Option<String>,               // -lng / --longitude：经度字段名；None = 自动识别
    pub lat: Option<String>,               // -lat / --latitude：纬度字段名；None = 自动识别
    pub overwrite: bool,                   // -o / --override：同名输出已存在时是否覆盖；false = 不覆盖，在名称后加递增序号
}

// parse_args 的结果：要么执行转换，要么显示帮助
#[derive(Debug, Clone)]
pub enum Command {
    Run(Args),        // 正常执行
    Help(Vec<String>), // 显示帮助；Vec 为空 = 完整帮助，否则只显示列出的这些参数的详细说明
}

// 一个命令行选项的完整描述：解析器、完整帮助、单项帮助都从这张表生成，避免三处写法不一致
struct OptSpec {
    short: &'static str,      // 短参数，如 "-i"
    long: &'static str,       // 长参数，如 "--input"
    value_name: &'static str, // 取值的占位名，如 "input_path"
    required: bool,           // 是否必需
    summary: &'static str,    // 完整帮助里的一行说明
    detail: &'static str,     // 单项帮助里的详细说明（可多行，每行已带缩进）
}

// 选项表；下标常量见下方 IDX_*，顺序即完整帮助里的显示顺序
const OPTIONS: [OptSpec; 8] = [
    OptSpec {
        short: "-i",
        long: "--input",
        value_name: "input_path",
        required: true,
        summary: "输入 CSV / XLS / XLSX 文件（相对或绝对路径）",
        detail: "  输入文件，支持 CSV、XLS、XLSX；XLS/XLSX 只读取第一个工作表，第一行必须是字段标题。\n  CSV 的编码按 UTF-8、GB18030（含 GBK）、Windows-1252 的顺序自动识别，分隔符（逗号 / 分号 / 制表符）自动识别。",
    },
    OptSpec {
        short: "-d",
        long: "--directory",
        value_name: "output_dir",
        required: true,
        summary: "输出普通文件夹或 .gdb 文件地理数据库路径",
        detail: "  输出位置。普通文件夹 → 输出 Shapefile；以 .gdb 结尾 → 创建或写入 File Geodatabase。\n  文件夹不存在时自动创建。处理报告与错误记录放在该文件夹（GDB 时放在 .gdb 的上一级目录）。",
    },
    OptSpec {
        short: "-n",
        long: "--name",
        value_name: "output_name",
        required: true,
        summary: "输出矢量文件/图层名称",
        detail: "  输出的文件名（Shapefile）或图层名（GDB）。\n  不能为空；不能包含 \\ / : * ? \" < > | 等文件名非法字符；不能含 ..，也不能以点或空格结尾。",
    },
    OptSpec {
        short: "-cs",
        long: "--coordinate-system",
        value_name: "coordinate_system",
        required: false,
        summary: "输出坐标系：EPSG代码、WKT文本或 .prj 文件路径；输入经纬度按 WGS 84 解释，默认自动选择 WGS 84 / UTM",
        detail: "  输出坐标系，可写 EPSG:32630、32630、WKT 文本，或 .prj 文件路径。输入经纬度始终按 WGS 84 解释。\n  省略时按数据的经度范围与平均纬度自动选择 WGS 84 / UTM 带（能正确处理跨 180° 经线的数据）。\n  WKT 文本含空格时，命令行中需用双引号括起。",
    },
    OptSpec {
        short: "-seq",
        long: "--sequence",
        value_name: "sequence_field",
        required: false,
        summary: "排序字段；不指定时保持输入表从上至下的顺序",
        detail: "  排序字段标题（匹配时忽略大小写、空格、下划线、连字符）。稳定排序。\n  排序规则：数字按数值大小，文字忽略大小写按字典序，空值最后；三者的先后顺序为 数字 → 文字 → 空值。\n  省略时保持输入表从上至下的顺序。",
    },
    OptSpec {
        short: "-lng",
        long: "--longitude",
        value_name: "longitude_field",
        required: false,
        summary: "经度字段；默认 LNG > 经度 > X",
        detail: "  经度字段标题。省略时依次查找 LNG、经度、X（忽略大小写、空格、下划线、连字符）。",
    },
    OptSpec {
        short: "-lat",
        long: "--latitude",
        value_name: "latitude_field",
        required: false,
        summary: "纬度字段；默认 LAT > 纬度 > Y",
        detail: "  纬度字段标题。省略时依次查找 LAT、纬度、Y（忽略大小写、空格、下划线、连字符）。",
    },
    OptSpec {
        short: "-o",
        long: "--override",
        value_name: "y|n",
        required: false,
        summary: "同名输出已存在时是否覆盖：y 覆盖，n 不覆盖（默认），改为在名称后加递增序号",
        detail: "  y：覆盖已存在的同名输出（含处理报告、错误记录）。\n  n（默认）：不覆盖；在输出名称后依次追加 _1、_2 …… 直到不与已有文件/图层重名，例如 Points_1.shp。\n  GDB 中则以图层名判断（同名图层加序号，或在 y 时先删除旧图层再写入）。",
    },
];

// 各选项在 OPTIONS 中的下标
const IDX_INPUT: usize = 0;
const IDX_DIRECTORY: usize = 1;
const IDX_NAME: usize = 2;
const IDX_CS: usize = 3;
const IDX_SEQ: usize = 4;
const IDX_LNG: usize = 5;
const IDX_LAT: usize = 6;
const IDX_OVERRIDE: usize = 7;

// 完整帮助文本：用法 + 参数表（由选项表生成）+ 支持的坐标写法 + 示例
fn help_text() -> String {
    // 一行参数说明的左半部分形如 "  -i, --input <input_path>"，统一补空格对齐
    let left = |o: &OptSpec| format!("  {}, {} <{}>", o.short, o.long, o.value_name);
    let width = OPTIONS.iter().map(|o| left(o).len()).max().unwrap_or(0) + 2; // 对齐宽度（选项部分全是 ASCII，按字节数即可）
    let line = |o: &OptSpec| format!("{:<width$}{}\n", left(o), o.summary, width = width);
    let mut s = String::new();
    s.push_str("Rhumb - Geographic Coordinates to GIS Vector Converter\n\n");
    s.push_str("用法：\n  Rhumb -i input_path -d output_dir -n output_name [options]\n\n");
    s.push_str("必需参数：\n");
    for o in OPTIONS.iter().filter(|o| o.required) {
        s.push_str(&line(o));
    }
    s.push_str("\n可选参数：\n");
    for o in OPTIONS.iter().filter(|o| !o.required) {
        s.push_str(&line(o));
    }
    s.push_str(&format!("{:<width$}显示帮助；必须是第一个参数。后面可跟若干参数名，只显示这些参数的详细说明\n", "  -h, --help, ?", width = width));
    s.push_str(
        "\n坐标字段支持的写法（经度、纬度均适用；+、N、E 为正，-、W、S 为负，且最多只能出现其中一个）：\n\
         \x20 十进制度                          -5.25    5.25W    N5.5    5,25（小数逗号）\n\
         \x20 度分秒 DDD MM' SS.sss\" [W|E]       5 15' 30.5\" W    5°15'30\"W\n\
         \x20 度分秒 [W|E]DDD MM' SS.sss\"        W5 15' 30.5\"\n\
         \x20 度分秒 +/-DDD MM' SS.sss\"          -5 15' 30.5\"\n\
         \x20 度分   DDD MM.mmm' [W|E] / [W|E]DDD MM.mmm' / +/-DDD MM.mmm'      5 15.5' W\n\
         \x20 填充的 DMS +/-DDD.MMSSssssss\"      -5.153050\"    （即 -5°15'30.50\"）\n\
         \x20 数值末尾可带单位 m（可选，会被忽略）\n\n",
    );
    s.push_str(
        "示例：\n\
         \x20 Rhumb -i points.csv -d ./output -n Points\n\
         \x20 Rhumb -i points.xlsx -d ./output -n Survey -cs EPSG:32630\n\
         \x20 Rhumb --input points.csv --directory ./data.gdb --name ControlPoints --longitude Longitude --latitude Latitude\n\
         \x20 Rhumb -i points.csv -d ./output -n Points -o y        （同名则覆盖）\n\
         \x20 Rhumb -h -seq -o                                       （只看 -seq 与 -o 的详细说明）\n\n",
    );
    s.push_str("说明：普通文件夹输出 Shapefile；以 .gdb 结尾的输出路径创建/写入 File Geodatabase。\n");
    s
}

// 打印完整帮助文本
pub fn print_help() {
    print!("{}", help_text());
}

// 去掉参数名前面所有的 '-'，便于 "-seq"、"--sequence"、"seq" 都能匹配
fn bare(s: &str) -> &str {
    s.trim_start_matches('-')
}

// 打印指定参数的详细说明；tokens 里任何一个不是已知参数名都会报错（且不打印任何内容）
pub fn print_option_help(tokens: &[String]) -> Result<()> {
    // 先把每个 token 解析成选项下标，同一个选项只显示一次、按用户给出的顺序
    let mut picked: Vec<usize> = Vec::new();
    for t in tokens {
        let idx = OPTIONS
            .iter()
            .position(|o| bare(t) == bare(o.short) || bare(t) == bare(o.long))
            .ok_or_else(|| RhumbError::Arguments(format!("没有名为 {t} 的参数，无法显示它的帮助")))?;
        if !picked.contains(&idx) {
            picked.push(idx);
        }
    }
    for idx in picked {
        let o = &OPTIONS[idx];
        println!("{}, {} <{}>{}", o.short, o.long, o.value_name, if o.required { "   [必需]" } else { "" });
        println!("{}\n", o.detail);
    }
    Ok(())
}

// 是否是“求助”参数：只认 ? / -h / --help（单独的 help 不再算）
fn is_help(x: &str) -> bool {
    x == "?" || x == "-h" || x == "--help"
}

// 校验输出名称：不能为空；不能含路径分隔符和 Windows 不允许的文件名字符；不能含 ..；不能以点或空格结尾
fn validate_output_name(name: &str) -> Result<()> {
    let bad_char = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    if name.trim().is_empty() || name.contains(bad_char) || name.contains("..") || name.ends_with('.') || name.ends_with(' ') {
        return Err(RhumbError::Arguments(
            "-n 输出名称不能为空，不能包含路径分隔符或 \\ / : * ? \" < > | 等文件名非法字符，不能含 ..，也不能以点或空格结尾".into(),
        ));
    }
    Ok(())
}

// 解析 -o 的取值：y/yes → true，n/no → false（不区分大小写）；其他值报错
fn parse_yes_no(v: &str) -> Result<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => Ok(true),
        "n" | "no" => Ok(false),
        _ => Err(RhumbError::Arguments(format!("-o 只接受 y 或 n，收到：{v}"))),
    }
}

// 解析命令行参数
// 说明：这里保留手写解析而没有用 clap：clap 不支持 -seq、-lng、-lat、-cs 这种“单横线 + 多个字母”的选项
//   （会被当成 -s -e -q 的合并短参数），也没有“-h 后跟参数名就只显示这些参数的帮助”的行为
pub fn parse_args(v: Vec<String>) -> Result<Command> {
    // 没有任何参数（如双击运行）→ 完整帮助
    if v.is_empty() {
        return Ok(Command::Help(vec![]));
    }
    // 帮助参数只能是第一个参数；它后面的参数（如果有）是想查看帮助的参数名
    if is_help(&v[0]) {
        return Ok(Command::Help(v[1..].to_vec()));
    }
    let mut values: Vec<Option<String>> = vec![None; OPTIONS.len()]; // 与 OPTIONS 一一对应的取值
    let mut i = 0; // 当前读到的参数下标
    while i < v.len() {
        let key = &v[i]; // 选项名，如 "-i" 或 "--input"
        // 帮助参数出现在非第一个位置：明确告诉用户，而不是当成未知参数
        if is_help(key) {
            return Err(RhumbError::Arguments(format!("帮助参数 {key} 只能作为第一个参数")));
        }
        // 在选项表里按短名或长名查找
        let idx = OPTIONS
            .iter()
            .position(|o| key == o.short || key == o.long)
            .ok_or_else(|| RhumbError::Arguments(format!("未知参数：{key}")))?;
        // 选项后面必须跟一个值；已经是最后一个参数说明缺值
        if i + 1 >= v.len() {
            return Err(RhumbError::Arguments(format!("参数 {key} 缺少取值")));
        }
        // 同一选项（不论用短名还是长名）重复出现时报错，而不是悄悄让后者覆盖前者
        if values[idx].is_some() {
            return Err(RhumbError::Arguments(format!("参数 {}（{}）重复出现", OPTIONS[idx].short, OPTIONS[idx].long)));
        }
        values[idx] = Some(v[i + 1].clone()); // 保存取值
        i += 2; // 选项名和值各占一格，一次前进 2
    }
    // 必需参数是否齐全
    for (idx, o) in OPTIONS.iter().enumerate() {
        if o.required && values[idx].is_none() {
            return Err(RhumbError::Arguments(format!("缺少必需参数 {}（{}）", o.short, o.long)));
        }
    }
    // 必需参数此时一定存在；take() 取出所有权
    let name = values[IDX_NAME].take().unwrap_or_default();
    validate_output_name(&name)?; // 输出名称合法性
    // -o：缺省为 n（不覆盖）
    let overwrite = match values[IDX_OVERRIDE].take() {
        Some(s) => parse_yes_no(&s)?,
        None => false,
    };
    Ok(Command::Run(Args {
        input: values[IDX_INPUT].take().unwrap_or_default(),
        output_dir: values[IDX_DIRECTORY].take().unwrap_or_default(),
        name,
        coordinate_system: values[IDX_CS].take(),
        seq: values[IDX_SEQ].take(),
        lng: values[IDX_LNG].take(),
        lat: values[IDX_LAT].take(),
        overwrite,
    }))
}
