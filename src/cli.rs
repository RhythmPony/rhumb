use crate::error::{RhumbError, Result}; // 引入错误类型与 Result 别名

// 命令行解析结果：保存用户传入的各个参数
// !!!增加一个参数-o若存在同名文件是否覆盖写入[y/n]，默认n，已存在同名文件在文件名后增加递增序号
// !!!增加长参数支持分别对应--input、--directory、--name、--sequence、--longitude、--latitude、--override、--help
// !!!显示帮助信息的参数可以用-h/--help/?，单纯的help就不要了吧
#[derive(Debug, Clone)] // 允许 {:?} 调试打印与克隆
pub struct Args {
    pub input: String,                     // -i：输入文件路径（CSV / XLS / XLSX）
    pub output_dir: String,                // -d：输出目录，或以 .gdb 结尾的文件地理数据库路径
    pub name: String,                      // -n：输出文件名 / 图层名
    pub coordinate_system: Option<String>, // -cs：输出坐标系（EPSG 代码 / WKT / .prj 路径）；None = 自动选 UTM
    pub seq: Option<String>,               // -seq：排序字段；None = 保持输入顺序
    pub lng: Option<String>,               // -lng：经度字段名；None = 自动识别
    pub lat: Option<String>,               // -lat：纬度字段名；None = 自动识别
}

// 打印帮助文本
pub fn print_help() {
    // r#"..."# 是原始字符串：内部可直接写引号、反斜杠并可跨行，里面的内容会原样打印（含换行）
    println!(
        r#"rhumb - Geographic Coordinates to GIS Vector Converter

用法：
  rhumb -i input_path -d output_dir -n output_name [options]

必需参数：
  -i   input_path    输入 CSV / XLS / XLSX 文件（相对或绝对路径）
  -d   output_dir    输出普通文件夹或 .gdb 文件地理数据库路径
  -n   output_name   输出矢量文件/图层名称

可选参数：
  -cs  coordinate_system  输出坐标系：EPSG代码、WKT文本或 .prj 文件路径
                          输入经纬度按 WGS 84 解释；默认根据范围自动选择 WGS 84 / UTM
  -seq sequence_field     排序字段；不指定时保持输入表从上至下的顺序
  -lng longitude_field    经度字段；默认 LNG > 经度 > X
  -lat latitude_field     纬度字段；默认 LAT > 纬度 > Y
  help, -h, --help, ?     显示帮助

示例：
  rhumb -i points.csv -d ./output -n Points
  rhumb -i points.xlsx -d ./output -n Survey -cs EPSG:32630
  rhumb -i points.csv -d ./data.gdb -n ControlPoints -lng Longitude -lat Latitude

说明：普通文件夹输出 Shapefile；以 .gdb 结尾的输出路径创建/写入 File Geodatabase。
"#
    );
}

// 解析命令行参数：返回 Ok(None) 表示应显示帮助；Ok(Some(args)) 表示解析成功；Err 表示参数有误
// 【可优化】整个函数约 35 行手写解析，可改用 clap（derive）自动得到帮助、缺参提示、重复参数检测等
// !!!如果clap能够实现我要的效果就帮我优化，如果不行的话还是手写吧
pub fn parse_args(v: Vec<String>) -> Result<Option<Args>> {
    // 没有任何参数（如双击运行），或【任意位置】出现 ? / help / -h / --help，都显示帮助
    // 【BUG 隐患】“任意位置”也包括参数的值：例如 -n help 或 -d Help 会被误当成求助而打印帮助页，
    //   应只检查第一个参数，或只在“选项位置”检查
    // !!!帮助参数只应该在第一个参数
    // !!!如果帮助参数后面跟着其他若干参数，则显示对应参数的帮助
    if v.is_empty()
        || v.iter()
            .any(|x| x == "?" || x.eq_ignore_ascii_case("help") || x == "-h" || x == "--help")
    {
        return Ok(None);
    }
    // 各参数先用 None 占位，类型由后面的赋值推断为 Option<String>
    let mut input = None;
    let mut output_dir = None;
    let mut name = None;
    let mut coordinate_system = None;
    let mut seq = None;
    let mut lng = None;
    let mut lat = None;
    let mut i = 0; // 当前读到的参数下标
    while i < v.len() {
        let key = &v[i]; // 选项名，如 "-i"
                         // 选项后面必须跟一个值；已经是最后一个参数说明缺值
        if i + 1 >= v.len() {
            return Err(RhumbError::Arguments(format!("参数 {key} 缺少取值")));
        }
        let value = v[i + 1].clone(); // 选项的值（克隆一份，便于移动进 Some）
                                      // 根据选项名保存取值；重复出现的选项后者覆盖前者（不报错）
        match key.as_str() {
            "-i" => input = Some(value),
            "-d" => output_dir = Some(value),
            "-n" => name = Some(value),
            "-cs" => coordinate_system = Some(value),
            "-seq" => seq = Some(value),
            "-lng" => lng = Some(value),
            "-lat" => lat = Some(value),
            _ => return Err(RhumbError::Arguments(format!("未知参数：{key}"))), // 不认识的选项
        }
        i += 2; // 选项名和值各占一格，一次前进 2
    }
    // 校验输出名称：不能为空（-n 缺失时也会走到这里，所以下面 name 的“缺少 -n”提示其实不会出现），
    // 也不能含 / 或 \，防止把输出写到别的目录 !!!是的
    // 【可优化】还应拒绝 Windows 非法文件名字符（: * ? " < > |）以及 .. !!!是的，帮我优化
    let output_name = name.as_deref().unwrap_or("");
    if output_name.trim().is_empty() || output_name.contains('/') || output_name.contains('\\') {
        return Err(RhumbError::Arguments(
            "-n 输出名称不能为空，也不能包含路径分隔符".into(),
        ));
    }
    // 组装结果：必需参数缺失时返回对应的“缺少必需参数”错误
    Ok(Some(Args {
        input: input.ok_or_else(|| RhumbError::Arguments("缺少必需参数 -i".into()))?,
        output_dir: output_dir.ok_or_else(|| RhumbError::Arguments("缺少必需参数 -d".into()))?,
        name: name.ok_or_else(|| RhumbError::Arguments("缺少必需参数 -n".into()))?,
        coordinate_system, // 可选参数：同名简写
        seq,
        lng,
        lat,
    }))
}
