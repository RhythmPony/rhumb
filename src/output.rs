use std::{fs, path::{Path, PathBuf}}; // fs：创建目录；Path/PathBuf：路径处理
use gdal::{
    vector::{Feature, Geometry, LayerAccess, LayerOptions, OGRFieldType, OGRwkbGeometryType}, // 要素、几何、图层接口/选项、字段类型、几何类型
    DriverManager, Dataset, DatasetOptions, GdalOpenFlags, // 驱动管理器、数据集、打开选项与标志
    spatial_ref::SpatialRef, // 空间参考
};
use crate::error::{RhumbError, Result}; // 错误类型与 Result 别名

// 一个有效点的全部信息，贯穿“解析 → 转换 → 输出”流程
#[derive(Clone)]
pub struct PointRecord {
    pub source_row: usize,         // 源表行号（表头为第 1 行）
    pub attributes: Vec<String>,   // 该行所有原始单元格文本，写成属性字段
    pub longitude: f64,            // 解析后的十进制经度
    pub latitude: f64,             // 解析后的十进制纬度
    pub x: f64,                    // 转换到目标坐标系后的 X
    pub y: f64,                    // 转换到目标坐标系后的 Y
}

// 把点写成矢量数据：dir 以 .gdb 结尾 → File Geodatabase 图层；否则 → 目录下的 Shapefile。返回输出路径
pub fn write_output(dir: &str, name: &str, headers: &[String], points: &[PointRecord], srs: &SpatialRef) -> Result<PathBuf> {
    let path = Path::new(dir);
    // 扩展名是否为 gdb（不区分大小写）
    let is_gdb = path.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("gdb")).unwrap_or(false);
    if is_gdb {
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
            .map_err(|e| RhumbError::Output(format!("无法打开已有 GDB（请确认它是有效且可写的 .gdb）：{e}")))?
        } else {
            // 优先用 OpenFileGDB 驱动（GDAL 3.6+ 可写），没有再尝试 Esri 的 FileGDB 驱动
            let driver = DriverManager::get_driver_by_name("OpenFileGDB")
                .or_else(|_| DriverManager::get_driver_by_name("FileGDB"))
                .map_err(|e| RhumbError::Output(format!("当前 GDAL 未提供可用的 FileGDB 驱动：{e}")))?;
            // 创建一个只含矢量的数据集（即新的 .gdb）
            driver
                .create_vector_only(&dataset_path)
                .map_err(|e| RhumbError::Output(format!("创建 GDB 失败（OpenFileGDB 需 GDAL 3.6 或更新版本）：{e}")))?
        };
        // 图层名已存在则中止，避免覆盖用户已有数据
        if ds.layer_by_name(name).is_ok() {
            return Err(RhumbError::Output(format!("GDB 中已存在同名图层 '{name}'，为防止覆盖已停止。")));
        }
        // 创建点图层，指定名称、空间参考、几何类型
        let layer = ds.create_layer(LayerOptions { name, srs: Some(srs), ty: OGRwkbGeometryType::wkbPoint, options: None })?;
        // 写字段和要素；GDB 字段名上限按 63 个字符处理
        populate_layer(layer, headers, points, 63)?;
        // 【可优化】ds 在函数结束时被丢弃才真正刷盘，刷盘失败会被静默忽略；若 gdal 版本提供 Dataset::close()，应显式调用并检查结果
        // !!!帮我优化，gdal版本为3.10.0
        Ok(path.join(name)) // 返回“GDB 路径/图层名”作为输出描述
    } else {
        fs::create_dir_all(path)?; // 确保输出目录存在
        let shp = path.join(format!("{name}.shp")); // 目标 .shp 路径
        // 已存在则拒绝覆盖
        if shp.exists() {
            return Err(RhumbError::Output(format!("输出文件已存在，不覆盖：{}", shp.display())));
        }
        let driver = DriverManager::get_driver_by_name("ESRI Shapefile")?; // Shapefile 驱动
        let mut ds = driver.create_vector_only(&shp)?; // 创建数据集
        // 创建点图层
        // 【BUG 隐患】options 为 None：DBF 默认按 ISO-8859-1(LDID/87) 编码，中文属性值会变成问号；
        //   应传入 Some(&["ENCODING=UTF-8"])（会同时生成 .cpg 文件）
        // !!!编码应该改成utf-8
        let layer = ds.create_layer(LayerOptions { name, srs: Some(srs), ty: OGRwkbGeometryType::wkbPoint, options: None })?;
        populate_layer(layer, headers, points, 10)?; // Shapefile 字段名上限 10
        Ok(shp)
    }
}

// 创建字段并逐点写入要素；field_limit 为字段名最大长度
fn populate_layer<L: LayerAccess>(layer: L, headers: &[String], points: &[PointRecord], field_limit: usize) -> Result<()> {
    let mut names = Vec::new(); // 清洗后的字段名，与 headers 一一对应
    let mut used = std::collections::HashSet::new(); // 已占用的字段名（小写），用于去重（字段名不区分大小写）
    // 程序自己要追加的三个字段先占位，防止用户的列与之重名
    for reserved in ["SRC_ROW", "LNG_DD", "LAT_DD"] {
        used.insert(reserved.to_lowercase());
    }
    for (i, h) in headers.iter().enumerate() {
        // 清洗：只保留 ASCII 字母数字和下划线，其余字符（含汉字）一律替换为 '_'
        // 【可优化】中文表头会全变成 "__"、"___1" 这样不可读的名字；GDB 支持中文字段名，可对 GDB 放宽为 c.is_alphanumeric()，
        //   Shapefile 配合 ENCODING=UTF-8 时也能有限度地保留汉字（10 个字节上限）
        // !!!帮我优化，以utf-8编码，尽可能保留汉字，实在没办法的改成_下划线
        let mut base = h.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect::<String>();
        // 表头为空 → 用 FIELD_序号 代替
        if base.is_empty() {
            base = format!("FIELD_{}", i + 1);
        }
        // 以数字开头 → 加前缀 F_（字段名不能以数字开头）
        if base.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            base = format!("F_{base}");
        }
        let limit = field_limit;
        base = base.chars().take(limit).collect(); // 截断到长度上限
        let mut candidate = base.clone(); // 候选名
        let mut n = 1; // 重名时的编号
        // 与已有字段重名（不分大小写）→ 反复尝试 “名称_1”“名称_2”…，并保证总长度不超限
        while used.contains(&candidate.to_lowercase()) {
            let suffix = format!("_{n}");
            candidate = format!("{}{}", base.chars().take(limit.saturating_sub(suffix.len())).collect::<String>(), suffix);
            n += 1;
        }
        used.insert(candidate.to_lowercase()); // 登记已占用
        names.push(candidate); // 保存最终字段名
    }
    // 创建属性字段：用户的每一列都建成字符串类型
    // 【可优化】所有列都是文本，数值列（如 ID、高程）无法直接用于数值筛选与统计；Shapefile 字符串默认宽度 80，更长的文本会被截断
    // !!!尝试按字段值设置字段类型，太复杂或者性能太差就一律按照文本处理算了吧
    for n in &names {
        layer.create_defn_fields(&[(n.as_str(), OGRFieldType::OFTString)])?;
    }
    // 追加三个程序字段：源行号(整数)、经度(浮点)、纬度(浮点)
    layer.create_defn_fields(&[("SRC_ROW", OGRFieldType::OFTInteger), ("LNG_DD", OGRFieldType::OFTReal), ("LAT_DD", OGRFieldType::OFTReal)])?;
    let defn = layer.defn(); // 取得图层的字段定义，创建要素时需要
    // 【可优化】逐条 create 没有使用事务，数据量大时较慢（可在写入前后调用 start_transaction / commit）
    // !!!帮我优化，尽可能提高性能
    for p in points {
        let mut feat = Feature::new(&defn)?; // 新建空要素
        // 把原始单元格依次写入前 names.len() 个字段（多出的列被忽略）
        // 【可优化】空单元格写成了空字符串而不是 NULL
        // !!!帮我优化，空字符串写成NULL
        for (i, v) in p.attributes.iter().enumerate().take(names.len()) {
            feat.set_field_string(i, v)?;
        }
        let start = names.len(); // 三个程序字段的起始下标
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
