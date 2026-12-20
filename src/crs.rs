use std::{fs, path::Path}; // fs：读取 .prj 文件；Path：判断路径是否为文件
use gdal::spatial_ref::{AxisMappingStrategy, CoordTransform, SpatialRef}; // GDAL 的坐标轴顺序策略与空间参考对象
use crate::{error::{RhumbError, Result}, output::PointRecord}; // 错误类型，以及点记录（自动选带时需要读取经纬度）

// 按 EPSG 代码创建空间参考；code 是要解析的数字文本，original 是用户原始输入（只用于报错）
fn from_epsg_text(code: &str, original: &str) -> Result<SpatialRef> {
    let n = code.parse::<u32>().map_err(|_| RhumbError::Crs(format!("无效 EPSG 代码：{original}")))?;
    // 代码格式正确但 proj.db 里没有这个 EPSG 代码时，GDAL 只返回难懂的错误号，这里换成明确的说明
    SpatialRef::from_epsg(n).map_err(|_| RhumbError::Crs(format!("EPSG 代码不存在或无法识别：EPSG:{n}")))
}

// 经度 → UTM 带号（每 6° 一带，带号 = floor((经度+180)/6)+1，限制在 1..=60）
fn utm_zone(lon: f64) -> u32 {
    (((lon + 180.0) / 6.0).floor() as i32 + 1).clamp(1, 60) as u32
}

// 把 0..360 范围的经度折回 -180..180
fn wrap_lon(lon: f64) -> f64 {
    if lon > 180.0 { lon - 360.0 } else { lon }
}

// 自动模式：按有效点的经度范围与平均纬度选择 WGS 84 / UTM 带
fn auto_utm(points: &[PointRecord]) -> Result<SpatialRef> {
    // 只遍历一次，同时统计：
    //   min/max            —— 原始经度的最小/最大值
    //   smin/smax          —— 把负经度 +360 后的最小/最大值（用来识别跨 180° 经线的数据）
    //   lat_sum            —— 纬度之和，用于求平均纬度
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut smin, mut smax) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut lat_sum = 0.0;
    for p in points {
        let lon = p.longitude;
        min = min.min(lon);
        max = max.max(lon);
        let shifted = if lon < 0.0 { lon + 360.0 } else { lon };
        smin = smin.min(shifted);
        smax = smax.max(shifted);
        lat_sum += p.latitude;
    }
    let mean_lat = lat_sum / points.len() as f64;
    // UTM 只定义在约 80°S 到 84°N 之间，平均纬度超出则要求用户手动指定
    if !(-80.0..=84.0).contains(&mean_lat) {
        return Err(RhumbError::Crs(format!(
            "平均纬度 {mean_lat:.6}° 超出常规 UTM 自动选带范围（约 80°S 至 84°N），请使用 -ocs 指定适当投影。"
        )));
    }
    // 跨 180° 经线：数据在原始经度上跨度很大（>180°），但“+360 偏移”后跨度明显更小，此时改用偏移后的范围
    let crosses_antimeridian = max - min > 180.0 && smax - smin < max - min;
    let (lo, hi) = if crosses_antimeridian { (smin, smax) } else { (min, max) };
    let center = wrap_lon((lo + hi) / 2.0); // 经度范围的中点（折回 -180..180）
    let zone = utm_zone(center);
    // 北半球 EPSG:326xx，南半球 EPSG:327xx
    let epsg = if mean_lat >= 0.0 { 32600 + zone } else { 32700 + zone };
    // 数据两端所在的带号不同 → 数据跨带，打印警告（不终止）
    let (lo_zone, hi_zone) = (utm_zone(wrap_lon(lo)), utm_zone(wrap_lon(hi)));
    if lo_zone != hi_zone {
        eprintln!(
            "[WARNING] 输入数据跨越 UTM 分带边界（第 {lo_zone} 带至第 {hi_zone} 带），自动选择第 {zone} 带（以经度范围中心为准）；建议根据工程控制网指定 -ocs。"
        );
    }
    Ok(SpatialRef::from_epsg(epsg)?) // 按计算出的 EPSG 代码创建空间参考
}

// 把用户写的坐标系说明解析成空间参考（输入、输出坐标系共用）：
//   常用别名（不区分大小写）：WGS84 / WGS 84 → EPSG:4326；CGCS2000 → EPSG:4490
//   EPSG:xxxx 或纯数字代码；WKT 文本；.prj 文件路径
pub fn resolve_srs(spec: &str) -> Result<SpatialRef> {
    let t = spec.trim(); // 去首尾空白
    let mut srs = if t.eq_ignore_ascii_case("WGS84") || t.eq_ignore_ascii_case("WGS 84") {
        from_epsg_text("4326", t)?
    } else if t.eq_ignore_ascii_case("CGCS2000") {
        from_epsg_text("4490", t)?
    // 情形一：以 "EPSG:" 开头（不区分大小写），后面是代码，如 EPSG:32630
    } else if t.get(..5).map(|p| p.eq_ignore_ascii_case("EPSG:")).unwrap_or(false) {
        from_epsg_text(&t[5..], t)? // 冒号后的数字部分
    // 情形二：全是数字，当作 EPSG 代码，如 32630（空串也会走到这里，随后解析失败报错）
    } else if t.chars().all(|c| c.is_ascii_digit()) {
        from_epsg_text(t, t)?
    // 情形三：其余视为 WKT 文本，或指向 .prj 文件的路径
    } else {
        // 写成 .prj 路径但文件不存在：直接说文件不存在，比“WKT 无法解析”更容易看懂
        if t.to_ascii_lowercase().ends_with(".prj") && !Path::new(t).is_file() {
            return Err(RhumbError::Crs(format!("PRJ 文件不存在：{t}")));
        }
        // 如果 t 是一个存在的文件，就读取文件内容当作 WKT；否则把 t 本身当作 WKT 文本
        let wkt = if Path::new(t).is_file() {
            fs::read_to_string(t).map_err(|e| RhumbError::Crs(format!("PRJ 文件读取失败：{e}")))?
        } else {
            t.to_string()
        };
        // 解析 WKT；失败则报“无法解析”
        SpatialRef::from_wkt(&wkt).map_err(|e| RhumbError::Crs(format!("WKT/PRJ 无法解析：{e}")))?
    };
    // 统一坐标轴顺序为传统 GIS 顺序（x=东/经度，y=北/纬度），避免 GDAL 3 的“纬度在前”顺序造成 x、y 颠倒
    srs.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
    Ok(srs)
}

// 确定输入坐标系：用户给了 -ics 就按它解析，否则默认 WGS 84（EPSG:4326）
pub fn resolve_input(spec: Option<&str>) -> Result<SpatialRef> {
    resolve_srs(spec.unwrap_or("EPSG:4326"))
}

// 确定输出坐标系（输入按 WGS 84 经纬度解释）：用户给了 -ocs 就按它解析，否则按数据范围自动选 UTM 带
pub fn resolve_target(spec: Option<&str>, points: &[PointRecord]) -> Result<SpatialRef> {
    match spec {
        Some(s) => resolve_srs(s),
        None => auto_utm(points),
    }
}

// 同上，但输入坐标系可以是任意坐标系：
//   输入是地理坐标系（经纬度，含 CGCS2000 等）→ 直接用经纬度选带；
//   输入是投影坐标系（X/Y 为米）→ 先把点转换成经纬度再选带
pub fn resolve_target_from(spec: Option<&str>, points: &[PointRecord], input: &SpatialRef) -> Result<SpatialRef> {
    if let Some(s) = spec {
        return resolve_srs(s);
    }
    if input.is_geographic() {
        return auto_utm(points);
    }
    let mut geo = SpatialRef::from_epsg(4326)?;
    geo.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
    let ct = CoordTransform::new(input, &geo).map_err(|e| RhumbError::Crs(format!("输入坐标系无法转换为经纬度以自动选择 UTM 带：{e}")))?;
    let mut lonlat: Vec<PointRecord> = Vec::with_capacity(points.len());
    for p in points {
        let (mut x, mut y, mut z) = ([p.longitude], [p.latitude], [0.0]);
        if ct.transform_coords(&mut x, &mut y, &mut z).is_ok() && x[0].is_finite() && y[0].is_finite() {
            let mut q = p.clone();
            q.longitude = x[0];
            q.latitude = y[0];
            lonlat.push(q);
        }
    }
    if lonlat.is_empty() {
        return Err(RhumbError::Crs("所有点都无法从输入坐标系转换为经纬度，无法自动选择 UTM 带，请使用 -ocs 指定输出坐标系。".into()));
    }
    auto_utm(&lonlat)
}

// 把空间参考描述成短文本：有权威代码就写 "EPSG:xxxx"，否则写“自定义坐标系”（用于报告）
pub fn describe(srs: &SpatialRef) -> String {
    srs.auth_code().map(|c| format!("EPSG:{c}")).unwrap_or_else(|_| "自定义坐标系".into())
}
