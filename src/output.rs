use crate::{
    error::{Result, RhumbError},
    report,
};
use gdal::{
    spatial_ref::SpatialRef, // 空间参考
    vector::{
        Feature, FieldDefn, Geometry, LayerAccess, LayerOptions, OGRFieldType, OGRwkbGeometryType,
    }, // 要素、字段定义、几何、图层接口/选项、字段类型、几何类型
    Dataset,
    DatasetOptions,
    DriverManager,
    GdalOpenFlags, // 驱动管理器、数据集、打开选项与标志
};
use std::{
    fs,
    path::{Path, PathBuf},
}; // fs：创建目录、删除文件；Path/PathBuf：路径处理 // 错误类型与 Result 别名；报告模块（同名检测要用到报告文件的路径）

// 一个有效点的全部信息，贯穿“解析 → 转换 → 输出”流程
#[derive(Clone)]
pub struct PointRecord {
    pub source_row: usize,       // 源表行号（与源文件/Excel 中看到的行号一致）
    pub attributes: Vec<String>, // 该行所有原始单元格文本，写成属性字段
    pub longitude: f64,          // 解析后的十进制经度
    pub latitude: f64,           // 解析后的十进制纬度
    pub x: f64,                  // 转换到目标坐标系后的 X
    pub y: f64,                  // 转换到目标坐标系后的 Y
}

// Shapefile 的伴随文件扩展名：.shp/.shx/.dbf 是必需的，其余是可选的；判断“同名是否存在”和覆盖删除时都按这张表处理
const SHAPEFILE_EXTS: [&str; 10] = [
    "shp", "shx", "dbf", "prj", "cpg", "sbn", "sbx", "qix", "fix", "shp.xml",
];

// 不同输出格式对字段的限制
struct Limits {
    name_max: usize,     // 字段名最大长度
    name_by_bytes: bool, // true：按 UTF-8 字节数计（DBF 字段名上限是 10 字节）；false：按字符数计
    dbf: bool, // true：是 Shapefile/DBF，需要显式设置字符串、整数字段的宽度（默认宽度太小会截断）
}
// Shapefile：字段名 ≤10 字节；字符串字段宽度按内容设置（DBF 上限 254 字节）
const SHAPEFILE_LIMITS: Limits = Limits {
    name_max: 10,
    name_by_bytes: true,
    dbf: true,
};
// File GDB：字段名 ≤63 个字符；字符串不限宽
const GDB_LIMITS: Limits = Limits {
    name_max: 63,
    name_by_bytes: false,
    dbf: false,
};

// 输出路径是否以 .gdb 结尾（不区分大小写）
fn is_gdb(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .map(|x| x.eq_ignore_ascii_case("gdb"))
        .unwrap_or(false)
}

// 确定最终使用的输出名称
//   overwrite = true ：原样返回，稍后直接覆盖同名输出
//   overwrite = false：若 name 已被占用（输出文件/图层、处理报告、错误记录任何一个已存在），
//                      依次尝试 name_1、name_2 …… 返回第一个没被占用的名称
pub fn resolve_name(dir: &str, name: &str, overwrite: bool) -> Result<String> {
    if overwrite {
        return Ok(name.to_string());
    }
    let path = Path::new(dir);
    // GDB 输出时，只打开一次数据集（只读）用来查询图层是否存在；打不开（还不存在或不是有效 GDB）就当作没有任何图层
    let gdb = if is_gdb(path) {
        Dataset::open(path).ok()
    } else {
        None
    };
    // 某个候选名称是否已被占用
    let in_use = |cand: &str| -> bool {
        // 处理报告 / 错误记录：不论输出什么格式都要检查
        let (errors_csv, report_json) = report::report_paths(dir, cand);
        if errors_csv.exists() || report_json.exists() {
            return true;
        }
        if is_gdb(path) {
            // GDB：看是否已有同名图层
            gdb.as_ref()
                .map(|ds| ds.layer_by_name(cand).is_ok())
                .unwrap_or(false)
        } else {
            // Shapefile：任何一个伴随文件存在都算被占用
            SHAPEFILE_EXTS
                .iter()
                .any(|ext| path.join(format!("{cand}.{ext}")).exists())
        }
    };
    for n in 0..10000 {
        let cand = if n == 0 {
            name.to_string()
        } else {
            format!("{name}_{n}")
        }; // 第 0 次用原名，之后加序号
        if !in_use(&cand) {
            return Ok(cand);
        }
    }
    Err(RhumbError::Output(format!(
        "无法找到可用的输出名称：{name} 到 {name}_9999 都已存在，请换一个名称。"
    )))
}

// 把点写成矢量数据：dir 以 .gdb 结尾 → File Geodatabase 图层；否则 → 目录下的 Shapefile。返回输出路径
// name 应是 resolve_name 返回的最终名称；overwrite 为 true 时先删除同名旧输出再写入
pub fn write_output(
    dir: &str,
    name: &str,
    headers: &[String],
    points: &[PointRecord],
    srs: &SpatialRef,
    overwrite: bool,
) -> Result<PathBuf> {
    let path = Path::new(dir);
    if is_gdb(path) {
        let dataset_path = path.to_string_lossy().to_string(); // GDAL 需要字符串路径
                                                               // 已存在 → 以“更新 + 矢量”方式打开；不存在 → 新建 GDB
        let mut ds = if path.exists() {
            Dataset::open_ex(
                &dataset_path,
                DatasetOptions {
                    open_flags: GdalOpenFlags::GDAL_OF_UPDATE | GdalOpenFlags::GDAL_OF_VECTOR, // 可写 + 只当矢量打开
                    ..DatasetOptions::default() // 其余选项用默认值
                },
            )
            .map_err(|e| {
                RhumbError::Output(format!(
                    "无法打开已有 GDB（请确认它是有效且可写的 .gdb）：{e}"
                ))
            })?
        } else {
            // 新建 GDB 前先确保上级目录存在（与 Shapefile 分支一样，目录不存在时自动创建）
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent)?;
            }
            // 优先用 OpenFileGDB 驱动（GDAL 3.6+ 可写；本项目使用 GDAL 3.10），没有再尝试 Esri 的 FileGDB 驱动
            let driver = DriverManager::get_driver_by_name("OpenFileGDB").map_err(|e| {
                RhumbError::Output(format!("当前 GDAL 未提供可用的 FileGDB 驱动：{e}"))
            })?;
            // 创建一个只含矢量的数据集（即新的 .gdb）
            driver.create_vector_only(&dataset_path).map_err(|e| {
                RhumbError::Output(format!(
                    "创建 GDB 失败（OpenFileGDB 需 GDAL 3.6 或更新版本）：{e}"
                ))
            })?
        };
        // 同名图层的位置（下标）；没有则为 None
        let existing = ds.layers().position(|l| l.name() == name);
        if let Some(idx) = existing {
            if overwrite {
                ds.delete_layer(idx)?; // -o y：先删除旧图层，再按相同名称创建
            } else {
                // -o n 时 resolve_name 已保证名称不重复；万一仍重名（例如并发写入）就停止，绝不覆盖
                return Err(RhumbError::Output(format!(
                    "GDB 中已存在同名图层 '{name}'，为防止覆盖已停止。"
                )));
            }
        }
        // 创建点图层，指定名称、空间参考、几何类型
        let layer = ds.create_layer(LayerOptions {
            name,
            srs: Some(srs),
            ty: OGRwkbGeometryType::wkbPoint,
            options: None,
        })?;
        // 写字段和要素
        populate_layer(layer, headers, points, &GDB_LIMITS)?;
        // 显式关闭数据集：真正的刷盘发生在关闭时，若放任它在函数结束时被丢弃，刷盘失败会被静默忽略
        ds.close()?;
        Ok(path.join(name)) // 返回“GDB 路径/图层名”作为输出描述
    } else {
        fs::create_dir_all(path)?; // 确保输出目录存在
        let shp = path.join(format!("{name}.shp")); // 目标 .shp 路径
                                                    // 逐个检查/清理所有伴随文件
        for ext in SHAPEFILE_EXTS {
            let f = path.join(format!("{name}.{ext}"));
            if f.exists() {
                if overwrite {
                    fs::remove_file(&f)?; // -o y：删除旧文件
                } else {
                    // -o n 时 resolve_name 已保证不重名；万一仍存在就停止，绝不覆盖
                    return Err(RhumbError::Output(format!(
                        "输出文件已存在，不覆盖：{}",
                        f.display()
                    )));
                }
            }
        }
        let driver = DriverManager::get_driver_by_name("ESRI Shapefile")?; // Shapefile 驱动
        let mut ds = driver.create_vector_only(&shp)?; // 创建数据集
                                                       // 创建点图层；ENCODING=UTF-8 让 DBF 以 UTF-8 保存属性（同时生成 .cpg 文件），否则默认的 ISO-8859-1 会把中文变成问号
        let layer = ds.create_layer(LayerOptions {
            name,
            srs: Some(srs),
            ty: OGRwkbGeometryType::wkbPoint,
            options: Some(&["ENCODING=UTF-8"]),
        })?;
        populate_layer(layer, headers, points, &SHAPEFILE_LIMITS)?;
        ds.close()?; // 显式关闭并检查刷盘结果
        Ok(shp)
    }
}

// 按长度上限截取字符串：by_bytes 为 true 时按 UTF-8 字节数计（不会把一个汉字切成两半），否则按字符数计
fn truncate_name(s: &str, max: usize, by_bytes: bool) -> String {
    if !by_bytes {
        return s.chars().take(max).collect();
    }
    let mut out = String::new();
    for c in s.chars() {
        if out.len() + c.len_utf8() > max {
            break;
        }
        out.push(c);
    }
    out
}

// 把表头清洗成合法且互不重名的字段名列表，与 headers 一一对应
fn build_field_names(headers: &[String], limits: &Limits) -> Vec<String> {
    let mut names = Vec::new(); // 清洗后的字段名
    let mut used = std::collections::HashSet::new(); // 已占用的字段名（小写），用于去重（字段名不区分大小写）
                                                     // 程序自己要追加的三个字段先占位，防止用户的列与之重名
    for reserved in ["SRC_ROW", "LNG_DD", "LAT_DD"] {
        used.insert(reserved.to_lowercase());
    }
    for (i, h) in headers.iter().enumerate() {
        // 清洗：以 UTF-8 保留字母、数字（含汉字等 Unicode 字母）和下划线，其余无法保留的字符（空格、标点等）替换为 '_'
        let mut base = h
            .trim()
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>();
        // 表头为空 → 用 FIELD_序号 代替
        if base.is_empty() {
            base = format!("FIELD_{}", i + 1);
        }
        // 以数字开头 → 加前缀 F_（字段名不能以数字开头）
        if base.chars().next().map(|c| c.is_numeric()).unwrap_or(false) {
            base = format!("F_{base}");
        }
        base = truncate_name(&base, limits.name_max, limits.name_by_bytes); // 截断到长度上限
        let mut candidate = base.clone(); // 候选名
        let mut n = 1; // 重名时的编号
                       // 与已有字段重名（不分大小写）→ 反复尝试 “名称_1”“名称_2”…，并保证总长度不超限
        while used.contains(&candidate.to_lowercase()) {
            let suffix = format!("_{n}");
            let room = limits.name_max.saturating_sub(suffix.len()); // 给后缀留出位置
            candidate = format!(
                "{}{}",
                truncate_name(&base, room, limits.name_by_bytes),
                suffix
            );
            n += 1;
        }
        used.insert(candidate.to_lowercase()); // 登记已占用
        names.push(candidate); // 保存最终字段名
    }
    names
}

// 一列的字段类型
#[derive(Clone, Copy, PartialEq, Eq)]
enum ColKind {
    Integer, // 32 位整数
    Real,    // 双精度小数
    Text,    // 文本
}

// 单个非空单元格的数值类别
enum CellKind {
    Int,   // 能放进 i32 的整数
    Real,  // 带小数点的小数
    Other, // 其他（一律当文本）
}

// 判断一个已去首尾空白的非空单元格属于哪一类。刻意从严，宁可当文本也不改变含义：
//   - 带前导零的（007）、带 + 号的、科学计数法、超出 i32 的整数（手机号、身份证号等）都当文本，避免丢失信息
//   - 小数最多 15 位有效数字，保证转成双精度后不丢精度
fn cell_kind(t: &str) -> CellKind {
    let body = t.strip_prefix('-').unwrap_or(t); // 只认前导负号
    let (int_part, frac) = match body.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (body, None),
    };
    // 整数部分：非空，全是数字，且除了 "0" 本身不能以 0 开头
    if int_part.is_empty()
        || !int_part.bytes().all(|b| b.is_ascii_digit())
        || (int_part.len() > 1 && int_part.starts_with('0'))
    {
        return CellKind::Other;
    }
    match frac {
        None => {
            if t.parse::<i32>().is_ok() {
                CellKind::Int
            } else {
                CellKind::Other
            }
        }
        Some(f) => {
            if f.is_empty()
                || !f.bytes().all(|b| b.is_ascii_digit())
                || int_part.len() + f.len() > 15
            {
                CellKind::Other
            } else {
                CellKind::Real
            }
        }
    }
}

// 逐列推断字段类型：一遍扫描完成。全为整数 → Integer；整数与小数混合 → Real；有任何非数字（或整列为空）→ Text
fn infer_kinds(points: &[PointRecord], ncols: usize) -> Vec<ColKind> {
    let mut kinds = vec![ColKind::Integer; ncols]; // 先假设全是整数，遇到更“宽”的类型再升级
    let mut seen = vec![false; ncols]; // 该列是否出现过非空单元格
    for p in points {
        for (i, v) in p.attributes.iter().enumerate().take(ncols) {
            if kinds[i] == ColKind::Text {
                continue; // 已确定是文本，不必再看这一列
            }
            let t = v.trim();
            if t.is_empty() {
                continue; // 空单元格不影响类型（写成 NULL）
            }
            seen[i] = true;
            match cell_kind(t) {
                CellKind::Int => {}
                CellKind::Real => {
                    if kinds[i] == ColKind::Integer {
                        kinds[i] = ColKind::Real;
                    }
                }
                CellKind::Other => kinds[i] = ColKind::Text,
            }
        }
    }
    // 整列都是空：没有任何依据，按文本处理
    for i in 0..ncols {
        if !seen[i] {
            kinds[i] = ColKind::Text;
        }
    }
    kinds
}

// 创建字段并逐点写入要素
// 属性字段类型按内容推断（整数 / 小数 / 文本，见 infer_kinds）；空单元格写成 NULL；
// 多出表头列数的单元格会被忽略
fn populate_layer<L: LayerAccess>(
    layer: L,
    headers: &[String],
    points: &[PointRecord],
    limits: &Limits,
) -> Result<()> {
    let names = build_field_names(headers, limits);
    let ncols = names.len();
    let kinds = infer_kinds(points, ncols);
    // 逐列统计内容的最大字节数，用来设置 Shapefile 文本字段的宽度（DBF 默认宽度 80，更长的文本会被截断）
    let mut widths = vec![1usize; ncols];
    if limits.dbf {
        for p in points {
            for (i, v) in p.attributes.iter().enumerate().take(ncols) {
                widths[i] = widths[i].max(v.len());
            }
        }
    }
    // 创建属性字段
    for ((n, kind), w) in names.iter().zip(&kinds).zip(&widths) {
        let field_type = match kind {
            ColKind::Integer => OGRFieldType::OFTInteger,
            ColKind::Real => OGRFieldType::OFTReal,
            ColKind::Text => OGRFieldType::OFTString,
        };
        let fd = FieldDefn::new(n, field_type)?;
        if limits.dbf {
            match kind {
                ColKind::Text => fd.set_width((*w).min(254) as i32), // DBF 文本字段宽度上限 254 字节（约 84 个汉字），更长的内容会被截断
                // 整数列按内容的最大位数设置宽度（最多 11，足够放下 -2147483648）。
                // 不能统一给大宽度：DBF 里宽度 >= 10 的数值字段，GDAL 读回时会当作 64 位整数
                ColKind::Integer => fd.set_width((*w).clamp(1, 11) as i32),
                ColKind::Real => {} // 用驱动默认的宽度 24、精度 15
            }
        }
        fd.add_to_layer(&layer)?;
    }
    // 追加三个程序字段：源行号(整数)、经度(浮点)、纬度(浮点)
    layer.create_defn_fields(&[
        ("SRC_ROW", OGRFieldType::OFTInteger),
        ("LNG_DD", OGRFieldType::OFTReal),
        ("LAT_DD", OGRFieldType::OFTReal),
    ])?;
    let defn = layer.defn(); // 取得图层的字段定义，创建要素时需要
                             // 说明：Shapefile / OpenFileGDB 驱动不支持事务，所以没有包事务；
                             //   性能上能做的是：类型只推断一次、字段下标直接使用、不做多余的字符串复制，见本函数的写入循环
    for p in points {
        let mut feat = Feature::new(defn)?; // 新建空要素（所有字段初始为 NULL）
        for (i, v) in p.attributes.iter().enumerate().take(ncols) {
            let t = v.trim();
            if t.is_empty() {
                continue; // 空单元格保持 NULL，不写成空字符串
            }
            // 按推断出的类型写入；整数/小数列的内容已在 infer_kinds 中验证过一定能解析
            match kinds[i] {
                ColKind::Integer => {
                    if let Ok(n) = t.parse::<i32>() {
                        feat.set_field_integer(i, n)?;
                    }
                }
                ColKind::Real => {
                    if let Ok(x) = t.parse::<f64>() {
                        feat.set_field_double(i, x)?;
                    }
                }
                ColKind::Text => feat.set_field_string(i, v)?, // 文本保持原样（不去空白）
            }
        }
        let start = ncols; // 三个程序字段的起始下标
        feat.set_field_integer(start, p.source_row as i32)?; // 源行号
        feat.set_field_double(start + 1, p.longitude)?; // 十进制经度
        feat.set_field_double(start + 2, p.latitude)?; // 十进制纬度
        let mut geom = Geometry::empty(OGRwkbGeometryType::wkbPoint)?; // 创建空点几何
        geom.set_point_2d(0, (p.x, p.y)); // 设置为目标坐标系下的 (x, y)
        feat.set_geometry(geom)?; // 附到要素上
        feat.create(&layer)?; // 写入图层
    }
    Ok(())
}
