// 命令行参数：选项表、帮助文本、参数解析，以及交互模式使用的“当前参数”集合 Settings
use crate::{
    error::{Result, RhumbError},
    pipeline::Args,
};

// 一个命令行选项的完整描述：解析器、完整帮助、单项帮助、当前参数表都从这张表生成，避免几处写法不一致
struct OptSpec {
    short: &'static str,        // 参数名，如 "-i"（只有短参数，没有长参数）
    value_name: &'static str,   // 取值的占位名，如 "input_path"
    required: bool,             // 是否必需
    label: &'static str,        // 当前参数表里显示的中文名称
    default_text: &'static str, // 未设置时的默认行为（必需参数为空）
    summary: &'static str,      // 完整帮助里的一行说明
    detail: &'static str,       // 单项帮助里的详细说明（可多行，每行已带缩进）
}

// 选项表；下标常量见下方 IDX_*，顺序即完整帮助、用法行、当前参数表里的显示顺序
const OPTIONS: [OptSpec; 9] = [
    OptSpec {
        short: "-i",
        value_name: "input_path",
        required: true,
        label: "输入文件",
        default_text: "",
        summary: "输入经纬度数据表路径",
        detail: "  输入文件，支持 CSV、XLS、XLSX；XLS/XLSX 只读取第一个工作表，第一行必须是字段标题。\n  CSV 的编码按 UTF-8、GB18030（含 GBK）、Windows-1252 的顺序自动识别，分隔符（逗号 / 分号 / 制表符）自动识别。",
    },
    OptSpec {
        short: "-d",
        value_name: "output_directory",
        required: true,
        label: "输出目录",
        default_text: "",
        summary: "输出文件夹或 .gdb 文件地理数据库路径",
        detail: "  输出位置。如果是普通文件夹，则输出 Shapefile；如果以 .gdb 结尾，则创建或写入 File Geodatabase。\n  文件夹不存在时自动创建。处理报告与错误记录放在该文件夹，对于文件地理数据库则放在 .gdb 的上一级目录。",
    },
    OptSpec {
        short: "-n",
        value_name: "output_name",
        required: true,
        label: "输出名称",
        default_text: "",
        summary: "输出矢量文件名称",
        detail: "  输出的文件名。\n  不能为空；不能包含 \\ / : * ? \" < > | 等文件名非法字符；不能含 ..，也不能以点或空格结尾。",
    },
    OptSpec {
        short: "-ics",
        value_name: "input_coordinate_system",
        required: false,
        label: "输入坐标系",
        default_text: "WGS84",
        summary: "输入坐标系：WGS84、CGCS2000、EPSG代码、WKT文本或 .prj 文件路径；默认 WGS84",
        detail: "  输入表中经纬度所在的坐标系，可写 WGS84、CGCS2000、EPSG:4490、4490、WKT 文本，或 .prj 文件路径。\n  默认为 WGS 84（EPSG:4326）。输入与输出坐标系不同时自动转换。\n  输入为投影坐标系时，经度/纬度字段里填东坐标/北坐标（X=东、Y=北）。",
    },
    OptSpec {
        short: "-ocs",
        value_name: "output_coordinate_system",
        required: false,
        label: "输出坐标系",
        default_text: "自动选择 WGS 84 / UTM",
        summary: "输出坐标系：EPSG代码、WKT文本或 .prj 文件路径；默认自动选择 WGS 84 / UTM",
        detail: "  输出坐标系，可写 EPSG:4526、WKT 文本，或 .prj 文件路径。\n  省略时按数据的经度范围与平均纬度自动选择 WGS 84 / UTM 带。",
    },
    OptSpec {
        short: "-seq",
        value_name: "sequence_field",
        required: false,
        label: "排序字段",
        default_text: "保持输入顺序",
        summary: "排序字段；不指定时保持输入表从上至下的顺序",
        detail: "  排序字段标题，稳定排序。\n  排序规则：数字按数值大小，文字忽略大小写按字典序，空值最后。\n  省略时保持输入表从上至下的顺序。",
    },
    OptSpec {
        short: "-lng",
        value_name: "longitude_field",
        required: false,
        label: "经度字段",
        default_text: "自动识别 LNG > 经度 > X",
        summary: "经度（X）字段；默认 LNG > 经度 > X",
        detail: "  经度字段标题。省略时依次查找 LNG、经度、X。",
    },
    OptSpec {
        short: "-lat",
        value_name: "latitude_field",
        required: false,
        label: "纬度字段",
        default_text: "自动识别 LAT > 纬度 > Y",
        summary: "纬度（Y）字段；默认 LAT > 纬度 > Y",
        detail: "  纬度字段标题。省略时依次查找 LAT、纬度、Y。",
    },
    OptSpec {
        short: "-o",
        value_name: "y|n",
        required: false,
        label: "覆盖同名输出",
        default_text: "n",
        summary: "同名输出已存在时是否覆盖：y 覆盖，n 不覆盖（默认），改为在名称后加递增序号",
        detail: "  y：覆盖已存在的同名输出。\n 默认不覆盖；在输出名称后依次追加 _1、_2 …… 直到不与已有文件/图层重名，例如 Points_1.shp。",
    },
];

// 各选项在 OPTIONS 中的下标
const IDX_INPUT: usize = 0;
const IDX_DIRECTORY: usize = 1;
const IDX_NAME: usize = 2;
const IDX_ICS: usize = 3;
const IDX_OCS: usize = 4;
const IDX_SEQ: usize = 5;
const IDX_LNG: usize = 6;
const IDX_LAT: usize = 7;
const IDX_OVERRIDE: usize = 8;

// 一行用法，由选项表生成：必需参数直接写，可选参数放在 [] 里并带 <>
// 例：用法：rhumb -i input_path -d output_directory -n output_name [-ics <input_coordinate_system>] ... [-o <y|n>]
pub fn usage_line() -> String {
    let mut s = String::from("用法：rhumb");
    for o in OPTIONS.iter() {
        if o.required {
            s.push_str(&format!(" {} {}", o.short, o.value_name));
        } else {
            s.push_str(&format!(" [{} <{}>]", o.short, o.value_name));
        }
    }
    s
}

// 完整帮助文本：用法 + 参数表（由选项表生成）+ 支持的坐标写法 + 示例
pub fn help_text() -> String {
    // 一行参数说明的左半部分形如 "  -i <input_path>"，统一补空格对齐
    let left = |o: &OptSpec| format!("  {} <{}>", o.short, o.value_name);
    let width = OPTIONS.iter().map(|o| left(o).len()).max().unwrap_or(0) + 2; // 对齐宽度（选项部分全是 ASCII，按字节数即可）
    let line = |o: &OptSpec| format!("{:<width$}{}\n", left(o), o.summary, width = width);
    let mut s = String::new();
    s.push_str("Rhumb - Geographic Coordinates to GIS Vector Converter\n\n");
    s.push_str(&format!("{}\n\n", usage_line()));
    s.push_str("必需参数：\n");
    for o in OPTIONS.iter().filter(|o| o.required) {
        s.push_str(&line(o));
    }
    s.push_str("\n可选参数：\n");
    for o in OPTIONS.iter().filter(|o| !o.required) {
        s.push_str(&line(o));
    }
    s.push_str(&format!(
        "{:<width$}显示帮助；必须是第一个参数。后面可跟若干参数名，只显示这些参数的详细说明\n",
        "  ?",
        width = width
    ));
    s.push_str(
        "\n支持的经纬度格式：\n\
         \x20 十进制度                          -5.25    5.25W    N5.5    5,25（小数逗号）\n\
         \x20 度分秒 DDD MM' SS.sss\" [W|E]       5 15' 30.5\" W    5°15'30\"W\n\
         \x20 度分秒 [W|E]DDD MM' SS.sss\"        W5 15' 30.5\"\n\
         \x20 度分秒 +/-DDD MM' SS.sss\"          -5 15' 30.5\"\n\
         \x20 度分   DDD MM.mmm' [W|E] / [W|E]DDD MM.mmm' / +/-DDD MM.mmm'      5 15.5' W\n\
         \x20 填充的 DMS +/-DDD.MMSSssssss\"      -5.153050\"    （即 -5°15'30.50\"）\n\
         \x20 数值末尾可带单位 m\n\n",
    );
    s.push_str(
        "示例：\n\
         \x20 rhumb -i points.csv -d ./output -n Points\n\
         \x20 rhumb -i points.xlsx -d ./output -n Survey -ocs EPSG:32630\n\
         \x20 rhumb -i points.csv -d ./output -n Points -ics CGCS2000 -ocs 4547\n\
         \x20 rhumb -i points.csv -d ./data.gdb -n ControlPoints -lng Longitude -lat Latitude\n\
         \x20 rhumb -i points.csv -d ./output -n Points -o y        （同名则覆盖）\n\
         \x20 rhumb ? -seq -o                                       （只看 -seq 与 -o 的详细说明）\n\n",
    );
    s.push_str(
        "说明：普通文件夹输出 Shapefile；以 .gdb 结尾的输出路径创建/写入 File Geodatabase。\n",
    );
    s.push_str(
        "交互模式：不带任何参数运行时，可以逐个输入参数，后输入的同名参数覆盖已有的；\n\
         \x20 必需参数齐全时按回车开始转换；q 退出。\n\
         \x20 可选参数的值写成 \"\"（两个双引号）表示恢复默认，如  -seq \"\"；路径含空格时用双引号括起。\n",
    );
    s
}

// 打印完整帮助文本
pub fn print_help() {
    print!("{}", help_text());
}

// 去掉参数名前面所有的 '-'，便于 "-seq"、"seq" 都能匹配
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
            .position(|o| !bare(t).is_empty() && bare(t) == bare(o.short))
            .ok_or_else(|| {
                RhumbError::Arguments(format!("没有名为 {t} 的参数，无法显示它的帮助"))
            })?;
        if !picked.contains(&idx) {
            picked.push(idx);
        }
    }
    for idx in picked {
        let o = &OPTIONS[idx];
        println!(
            "{} <{}>{}",
            o.short,
            o.value_name,
            if o.required { "   [必需]" } else { "" }
        );
        println!("{}\n", o.detail);
    }
    Ok(())
}

// 校验输出名称：不能为空；不能含路径分隔符和 Windows 不允许的文件名字符；不能含 ..；不能以点或空格结尾
fn validate_output_name(name: &str) -> Result<()> {
    let bad_char = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    if name.trim().is_empty()
        || name.contains(bad_char)
        || name.contains("..")
        || name.ends_with('.')
        || name.ends_with(' ')
    {
        return Err(RhumbError::Arguments(
            "-n 输出名称不能为空，不能包含路径分隔符或 \\ / : * ? \" < > | 等文件名非法字符，不能含 ..，也不能以点或空格结尾".into(),
        ));
    }
    Ok(())
}

// 输出名称只保留基础名：去掉看起来像扩展名的结尾（1~5 位字母数字、至少含一个字母），如 Points.shp → Points，Park.gdb → Park
// 版本号之类的纯数字后缀（Survey_2024.06、v1.2）不会被当成扩展名
fn strip_extension(name: &str) -> String {
    if let Some((stem, ext)) = name.rsplit_once('.') {
        let looks_like_ext = (1..=5).contains(&ext.len())
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
            && ext.chars().any(|c| c.is_ascii_alphabetic());
        if looks_like_ext && !stem.trim().is_empty() {
            return stem.to_string();
        }
    }
    name.to_string()
}

// 坐标系写法规范化：纯数字代码补成 EPSG:代码；epsg: 前缀统一成大写 EPSG:；其余（WGS84、CGCS2000、WKT、.prj 路径）原样保留
fn normalize_crs(v: &str) -> String {
    let t = v.trim();
    if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) {
        return format!("EPSG:{t}");
    }
    match t.get(..5) {
        Some(p) if p.eq_ignore_ascii_case("EPSG:") => format!("EPSG:{}", t[5..].trim()),
        _ => t.to_string(),
    }
}

// 交互模式下输入参数时的即时校验（命令行模式留给转换时报错，避免解析阶段依赖文件系统和 GDAL）
fn check_interactive(idx: usize, val: &str) -> Result<()> {
    let bad = |m: String| Err(RhumbError::Arguments(m));
    match idx {
        // 输入文件：必须存在、是文件、扩展名为 csv / xls / xlsx
        IDX_INPUT => {
            let p = std::path::Path::new(val);
            if !p.exists() {
                return bad(format!("-i 输入文件不存在：{val}"));
            }
            if !p.is_file() {
                return bad(format!("-i 不是文件：{val}"));
            }
            let ext = p
                .extension()
                .and_then(|x| x.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !["csv", "xls", "xlsx"].contains(&ext.as_str()) {
                return bad(format!(
                    "-i 只支持 CSV、XLS、XLSX 文件，收到扩展名：{}",
                    if ext.is_empty() { "（无）" } else { &ext }
                ));
            }
        }
        // 输出目录：路径各级名称合法；已存在的必须是文件夹（.gdb 本身也是文件夹）；不存在的会在转换时自动创建
        IDX_DIRECTORY => {
            let p = std::path::Path::new(val);
            for c in p.components() {
                if let std::path::Component::Normal(name) = c {
                    let n = name.to_string_lossy();
                    if n.contains(|ch: char| ch.is_control() || "<>:\"|?*".contains(ch))
                        || n.ends_with('.') && n != ".."
                        || n.ends_with(' ')
                    {
                        return bad(format!(
                            "-d 输出目录含有非法字符，或名称以点、空格结尾：{n}"
                        ));
                    }
                }
            }
            if p.exists() && !p.is_dir() {
                return bad(format!("-d 已存在同名文件，不是文件夹：{val}"));
            }
        }
        // 坐标系：必须真的能被解析（EPSG 代码存在、.prj 文件存在且内容有效、WKT 合法）
        IDX_ICS | IDX_OCS => {
            crate::pipeline::configure_proj()?; // 解析坐标系需要 proj.db
            if let Err(e) = crate::crs::resolve_srs(val) {
                return bad(format!("{} {e}", OPTIONS[idx].short));
            }
        }
        _ => {}
    }
    Ok(())
}

// 解析 -o 的取值：y/yes → true，n/no → false（不区分大小写）；其他值报错
fn parse_yes_no(v: &str) -> Result<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => Ok(true),
        "n" | "no" => Ok(false),
        _ => Err(RhumbError::Arguments(format!(
            "-o 只接受 y 或 n，收到：{v}"
        ))),
    }
}

// 当前已设置的参数（None = 未设置，使用默认）；命令行模式与交互模式共用
#[derive(Debug, Clone)]
pub struct Settings {
    values: Vec<Option<String>>, // 与 OPTIONS 一一对应
}

impl Settings {
    pub fn new() -> Self {
        Self {
            values: vec![None; OPTIONS.len()],
        }
    }

    // 把一串 “参数名 取值” 合并进当前设置；任何一项出错则整体不生效（当前设置保持原样）
    //   interactive = false（命令行）：同一选项出现两次报错；取值为空串时按普通取值处理（随后由校验报错）
    //   interactive = true （交互）  ：后出现的覆盖先前的；可选参数取值为空串 → 恢复默认，必需参数取值为空串 → 报错
    pub fn apply(&mut self, tokens: &[String], interactive: bool) -> Result<()> {
        let mut next = self.values.clone();
        let mut seen = vec![false; OPTIONS.len()];
        let mut i = 0;
        while i < tokens.len() {
            let key = &tokens[i];
            if key == "?" {
                return Err(RhumbError::Arguments(
                    "帮助参数 ? 只能作为第一个参数".into(),
                ));
            }
            let idx = OPTIONS
                .iter()
                .position(|o| o.short == key)
                .ok_or_else(|| RhumbError::Arguments(format!("未知参数：{key}")))?;
            if i + 1 >= tokens.len() {
                return Err(RhumbError::Arguments(format!("参数 {key} 缺少取值")));
            }
            if !interactive && seen[idx] {
                return Err(RhumbError::Arguments(format!("参数 {key} 重复出现")));
            }
            seen[idx] = true;
            let val = &tokens[i + 1];
            if interactive && val.trim().is_empty() {
                if OPTIONS[idx].required {
                    return Err(RhumbError::Arguments(format!("参数 {key} 不能为空")));
                }
                next[idx] = None; // 恢复默认
            } else {
                // 先规范化取值，再校验，最后保存规范化后的值（参数表里显示的就是它）
                let value = match idx {
                    IDX_NAME => {
                        validate_output_name(val)?;
                        let base = strip_extension(val);
                        validate_output_name(&base)?;
                        if base.starts_with('.') {
                            return Err(RhumbError::Arguments(
                                "-n 输出名称不能只有扩展名（如 .shp），也不能以点开头".into(),
                            ));
                        }
                        base
                    }
                    IDX_ICS | IDX_OCS => normalize_crs(val),
                    IDX_OVERRIDE => {
                        parse_yes_no(val)?;
                        val.clone()
                    }
                    _ => val.clone(),
                };
                if interactive {
                    check_interactive(idx, &value)?;
                }
                next[idx] = Some(value);
            }
            i += 2; // 参数名和取值各占一格，一次前进 2
        }
        self.values = next;
        Ok(())
    }

    // 还缺哪些必需参数
    pub fn missing_required(&self) -> Vec<&'static str> {
        OPTIONS
            .iter()
            .enumerate()
            .filter(|(i, o)| o.required && self.values[*i].is_none())
            .map(|(_, o)| o.short)
            .collect()
    }

    // 转成转换参数；缺必需参数时报错
    pub fn to_args(&self) -> Result<Args> {
        if let Some(first) = self.missing_required().first() {
            return Err(RhumbError::Arguments(format!("缺少必需参数 {first}")));
        }
        let get = |i: usize| self.values[i].clone();
        let name = get(IDX_NAME).unwrap_or_default();
        validate_output_name(&name)?; // 输出名称合法性
        let overwrite = match &self.values[IDX_OVERRIDE] {
            Some(s) => parse_yes_no(s)?,
            None => false,
        };
        Ok(Args {
            input: get(IDX_INPUT).unwrap_or_default(),
            output_dir: get(IDX_DIRECTORY).unwrap_or_default(),
            name,
            input_crs: get(IDX_ICS),
            output_crs: get(IDX_OCS),
            seq: get(IDX_SEQ),
            lng: get(IDX_LNG),
            lat: get(IDX_LAT),
            overwrite,
        })
    }

    // 当前参数一览：已设置的显示取值，未设置的显示默认值（必需参数显示“未设置”）
    pub fn describe(&self) -> String {
        let mut s = String::from("当前参数（* 为必需，“默认”表示未设置、使用默认值）：\n");
        for (i, o) in OPTIONS.iter().enumerate() {
            let shown = match &self.values[i] {
                Some(v) => v.clone(),
                None if o.required => "（未设置）".to_string(),
                None => format!("{}（默认）", o.default_text),
            };
            // 名称全是中文，每个字占 2 列：按显示宽度补空格，冒号才能上下对齐（format! 的 {:<N} 按字符数补，会错位）
            let pad = " ".repeat(14usize.saturating_sub(o.label.chars().count() * 2));
            s.push_str(&format!(
                "  {:<5}{}{}{}：{}\n",
                o.short,
                if o.required { "*" } else { " " },
                o.label,
                pad,
                shown
            ));
        }
        s
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::new()
    }
}

// 解析后的命令
#[derive(Debug, Clone)]
pub enum Command {
    Run(Args),         // 正常执行
    Help(Vec<String>), // 显示帮助；Vec 为空 = 完整帮助，否则只显示列出的这些参数的详细说明
    Interactive,       // 没有任何参数（如双击 exe）→ 进入交互模式
}

// 解析命令行参数
// 说明：这里保留手写解析而没有用 clap：clap 不支持 -seq、-lng、-lat、-ics、-ocs 这种“单横线 + 多个字母”的选项
//   （会被当成 -s -e -q 的合并短参数），也没有“? 后跟参数名就只显示这些参数的帮助”的行为
pub fn parse_args(v: Vec<String>) -> Result<Command> {
    if v.is_empty() {
        return Ok(Command::Interactive);
    }
    // 帮助参数只能是第一个参数；它后面的参数（如果有）是想查看帮助的参数名
    if v[0] == "?" {
        return Ok(Command::Help(v[1..].to_vec()));
    }
    let mut settings = Settings::new();
    settings.apply(&v, false)?;
    Ok(Command::Run(settings.to_args()?))
}

// 把交互模式输入的一行拆成参数：以空白分隔；用双引号括起的部分可以含空格；引号内连写两个双引号表示一个字面双引号
// 路径里的反斜杠不当作转义，所以 C:\data\a.csv 可以直接输入
pub fn split_line(line: &str) -> Result<Vec<String>> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut has_token = false; // 区分“没有参数”和“空串参数 \"\"”
    let mut in_quote = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if in_quote && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => {
                in_quote = !in_quote;
                has_token = true;
            }
            c if c.is_whitespace() && !in_quote => {
                if has_token {
                    tokens.push(std::mem::take(&mut cur));
                    has_token = false;
                }
            }
            c => {
                cur.push(c);
                has_token = true;
            }
        }
    }
    if in_quote {
        return Err(RhumbError::Arguments("双引号没有成对出现".into()));
    }
    if has_token {
        tokens.push(cur);
    }
    Ok(tokens)
}
