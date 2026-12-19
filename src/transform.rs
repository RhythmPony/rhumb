use gdal::{spatial_ref::{AxisMappingStrategy, CoordTransform, SpatialRef}}; // GDAL：坐标轴顺序策略、坐标转换器、空间参考
use crate::{error::{RhumbError, Result}, output::PointRecord}; // 本项目的错误类型，以及点记录结构体

// 把所有点从 WGS 84 经纬度转换为目标坐标系，结果写回每个点的 x / y 字段（原地修改）
pub fn transform_all(points: &mut [PointRecord], target: &SpatialRef) -> Result<()> {
    // 源坐标系：EPSG:4326（WGS 84 经纬度）；输入经纬度统一按它解释
    let mut source = SpatialRef::from_epsg(4326)?;
    // GDAL 3 起 EPSG:4326 默认轴顺序是“纬度, 经度”；这里强制改为传统 GIS 顺序“经度, 纬度”(x=经度, y=纬度)
    source.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
    // 创建 源→目标 的坐标转换器；失败（例如缺少 proj.db）时转成 Transform 错误
    let ct = CoordTransform::new(&source, target).map_err(|e| RhumbError::Transform(e.to_string()))?;
    // 逐点转换（iter_mut 可以修改每个点）
    // 【可优化】每个点都建 3 个单元素数组并调用一次 transform_coords，开销大；
    //   可一次性收集全部经度/纬度数组批量转换，仅在批量失败时再逐点定位出错行
    // !!!帮我优化
    for p in points.iter_mut() {
        let mut xs = [p.longitude]; // 输入 x（经度），转换后被原地覆盖为输出 x
        let mut ys = [p.latitude]; // 输入 y（纬度），转换后被原地覆盖为输出 y
        let mut zs = [0.0]; // 高程固定为 0（转换必须传 z 数组）
        // 执行转换；失败时错误信息里带上源表行号，方便用户定位
        ct.transform_coords(&mut xs, &mut ys, &mut zs)
            .map_err(|e| RhumbError::Transform(format!("源表第 {} 行：{e}", p.source_row)))?;
        // 转换结果若是 NaN / 无穷大（例如点落在投影有效范围之外），视为失败
        if !xs[0].is_finite() || !ys[0].is_finite() {
            return Err(RhumbError::Transform(format!("第 {} 行转换结果无效", p.source_row)));
        }
        p.x = xs[0]; // 保存目标坐标系下的 X（东向）
        p.y = ys[0]; // 保存目标坐标系下的 Y（北向）
        // 【可优化】转换失败直接中止整个任务；更友好的做法是把该行记入错误报告，其余行继续输出
        // !!!帮我优化
    }
    Ok(()) // 全部点转换完成
}
