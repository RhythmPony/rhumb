use gdal::spatial_ref::{AxisMappingStrategy, CoordTransform, SpatialRef}; // GDAL：坐标轴顺序策略、坐标转换器、空间参考
use crate::{error::{RhumbError, Result}, output::PointRecord}; // 本项目的错误类型，以及点记录结构体

// 转换结果：成功的点（已写入 x、y，保持原有顺序）与失败的点（附失败原因）
pub struct TransformOutcome {
    pub ok: Vec<PointRecord>,
    pub failed: Vec<(PointRecord, String)>,
}

// 把所有点从 WGS 84 经纬度转换为目标坐标系（输入坐标系固定为 EPSG:4326，是 transform_from 的简写）
pub fn transform_all(points: Vec<PointRecord>, target: &SpatialRef) -> Result<TransformOutcome> {
    // GDAL 3 起 EPSG:4326 默认轴顺序是“纬度, 经度”；这里强制改为传统 GIS 顺序“经度, 纬度”(x=经度, y=纬度)
    let mut source = SpatialRef::from_epsg(4326)?;
    source.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
    transform_from(points, &source, target)
}

// 把所有点从输入坐标系 source 转换为目标坐标系 target（source 的轴顺序须为传统 GIS 顺序，crs::resolve_srs 已保证）
// 个别点转换失败（如落在目标投影的有效范围之外）不再中止整个任务，而是放进 failed，由调用方记入错误报告
pub fn transform_from(points: Vec<PointRecord>, source: &SpatialRef, target: &SpatialRef) -> Result<TransformOutcome> {
    // 创建 输入→目标 的坐标转换器；失败（例如缺少 proj.db）时转成 Transform 错误
    let ct = CoordTransform::new(source, target).map_err(|e| RhumbError::Transform(e.to_string()))?;
    let mut outcome = TransformOutcome { ok: Vec::with_capacity(points.len()), failed: Vec::new() };
    if points.is_empty() {
        return Ok(outcome);
    }

    // 第一步：整批转换（一次 GDAL 调用处理所有点，比逐点调用快得多）
    let mut xs: Vec<f64> = points.iter().map(|p| p.longitude).collect(); // 输入 x（经度），转换后被原地覆盖
    let mut ys: Vec<f64> = points.iter().map(|p| p.latitude).collect(); // 输入 y（纬度），转换后被原地覆盖
    let mut zs = vec![0.0; points.len()]; // 高程固定为 0（转换必须传 z 数组）
    let batch_ok = ct.transform_coords(&mut xs, &mut ys, &mut zs).is_ok()
        && xs.iter().zip(&ys).all(|(x, y)| x.is_finite() && y.is_finite());
    if batch_ok {
        // 全部成功：把结果写回各点（into_iter 取得所有权，随后移入 ok）
        for ((mut p, x), y) in points.into_iter().zip(xs).zip(ys) {
            p.x = x;
            p.y = y;
            outcome.ok.push(p);
        }
        return Ok(outcome);
    }

    // 第二步：整批失败（至少有一个点转换不了）→ 逐点重试，精确找出是哪几行失败
    // 注意：批量调用可能已经改写了 xs/ys，所以这里一律用点自身保存的原始经纬度重新转换
    for mut p in points {
        let mut x = [p.longitude];
        let mut y = [p.latitude];
        let mut z = [0.0];
        match ct.transform_coords(&mut x, &mut y, &mut z) {
            Ok(()) if x[0].is_finite() && y[0].is_finite() => {
                p.x = x[0];
                p.y = y[0];
                outcome.ok.push(p);
            }
            // 转换函数本身报错
            Err(e) => outcome.failed.push((p, format!("坐标转换失败：{e}"))),
            // 没报错但结果是 NaN / 无穷大
            Ok(()) => outcome.failed.push((p, "坐标转换结果无效（可能超出目标坐标系的适用范围）".to_string())),
        }
    }
    Ok(outcome)
}
