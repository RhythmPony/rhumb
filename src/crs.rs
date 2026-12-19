use crate::{
    error::{Result, RhumbError},
    output::PointRecord,
};
use gdal::spatial_ref::{AxisMappingStrategy, SpatialRef}; // GDAL 的坐标轴顺序策略与空间参考对象
use std::{fs, path::Path}; // fs：读取 .prj 文件；Path：判断路径是否为文件 // 错误类型，以及点记录（自动选带时需要读取经纬度）

// 确定输出坐标系：用户给了 -cs 就按它解析，否则按数据范围自动选 WGS 84 / UTM 带
pub fn resolve_target(spec: Option<&str>, points: &[PointRecord]) -> Result<SpatialRef> {
    let mut srs = if let Some(s) = spec {
        let t = s.trim(); // 去首尾空白
                          // 情形一：以 "EPSG:" 开头（不区分大小写），后面是代码，如 EPSG:32630
        if t.get(..5)
            .map(|p| p.eq_ignore_ascii_case("EPSG:"))
            .unwrap_or(false)
        {
            let code = &t[5..]; // 取冒号后的数字部分
                                // 解析为 u32 失败则报“无效 EPSG 代码”；成功则按 EPSG 代码创建
                                // 【可优化】此处错误文字用了繁体（無效 / 代碼），与其他中文提示不一致
                                // !!!统一使用简体
            SpatialRef::from_epsg(
                code.parse::<u32>()
                    .map_err(|_| RhumbError::Crs(format!("無效 EPSG 代碼：{t}")))?,
            )?
        // 情形二：全是数字，当作 EPSG 代码，如 32630（空串也会走到这里，随后解析失败报错）
        } else if t.chars().all(|c| c.is_ascii_digit()) {
            SpatialRef::from_epsg(
                t.parse::<u32>()
                    .map_err(|_| RhumbError::Crs(format!("無效 EPSG 代碼：{t}")))?,
            )?
        // 情形三：其余视为 WKT 文本，或指向 .prj 文件的路径
        } else {
            // 如果 t 是一个存在的文件，就读取文件内容当作 WKT；否则把 t 本身当作 WKT 文本
            let wkt = if Path::new(t).is_file() {
                fs::read_to_string(t)
                    .map_err(|e| RhumbError::Crs(format!("PRJ 文件读取失败：{e}")))?
            } else {
                t.to_string()
            };
            // 解析 WKT；失败则报“无法解析”（路径写错时也会走到这里，提示可能有些误导）
            SpatialRef::from_wkt(&wkt)
                .map_err(|e| RhumbError::Crs(format!("WKT/PRJ 无法解析：{e}")))?
        }
    } else {
        // 自动模式：统计所有有效点的最小/最大经度，以及平均纬度
        // 【可优化】这里对 points 遍历了三次，可合并为一次遍历
        // !!!帮我优化
        let min = points
            .iter()
            .map(|p| p.longitude)
            .fold(f64::INFINITY, f64::min);
        let max = points
            .iter()
            .map(|p| p.longitude)
            .fold(f64::NEG_INFINITY, f64::max);
        let mean_lat = points.iter().map(|p| p.latitude).sum::<f64>() / points.len() as f64;
        // UTM 只定义在约 80°S 到 84°N 之间，平均纬度超出则要求用户手动指定
        if !(-80.0..=84.0).contains(&mean_lat) {
            return Err(RhumbError::Crs(format!(
                "平均纬度 {mean_lat:.6}° 超出常规 UTM 自动选带范围（约 80°S 至 84°N），请使用 -cs 指定适当投影。"
            )));
        }
        let center = (min + max) / 2.0; // 经度范围的中点（跨 180° 经线的数据会选错带） !!!这个能不能优化呢
                                        // UTM 每 6° 一带，带号 = floor((经度+180)/6)+1，限制在 1..=60
        let zone = (((center + 180.0) / 6.0).floor() as i32 + 1).clamp(1, 60) as u32;
        // 北半球 EPSG:326xx，南半球 EPSG:327xx
        let epsg = if mean_lat >= 0.0 {
            32600 + zone
        } else {
            32700 + zone
        };
        // 分别计算最小/最大经度所在的带号，用来判断数据是否跨带
        let min_zone = (((min + 180.0) / 6.0).floor() as i32 + 1).clamp(1, 60);
        let max_zone = (((max + 180.0) / 6.0).floor() as i32 + 1).clamp(1, 60);
        // 跨度超过 6° 或最小/最大经度不在同一带：在标准错误输出打印警告（不终止）
        // 【可优化】max-min>6.0 时两端必然不同带，所以这个条件是多余的；文字说“接近边界”，但代码只检测了“跨带”
        // !!!帮我优化
        if max - min > 6.0 || min_zone != max_zone {
            eprintln!("[WARNING] 输入数据跨越或接近 UTM 分带边界，自动选择以经度范围中心为准；建议根据工程控制网指定 -cs。");
        }
        SpatialRef::from_epsg(epsg)? // 按计算出的 EPSG 代码创建空间参考
    };
    // 统一坐标轴顺序为传统 GIS 顺序（x=东/经度，y=北/纬度），避免 GDAL 3 的“纬度在前”顺序造成 x、y 颠倒
    srs.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
    Ok(srs)
}

// 把空间参考描述成短文本：有权威代码就写 "EPSG:xxxx"，否则写“自定义坐标系”（用于报告）
pub fn describe(srs: &SpatialRef) -> String {
    srs.auth_code()
        .map(|c| format!("EPSG:{c}"))
        .unwrap_or_else(|_| "自定义坐标系".into())
}
