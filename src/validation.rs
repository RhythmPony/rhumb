use crate::error::{RhumbError, Result}; // 引入错误类型与 Result 别名

// 校验一对经纬度是否是合法的地理坐标；合法返回 Ok(())，否则返回带原因的 Validation 错误
pub fn validate(lng: f64, lat: f64) -> Result<()> {
    // 先排除 NaN / ±Infinity（parse_coordinate 已检查过一次，这里是双保险）
    if !lng.is_finite() || !lat.is_finite() {
        return Err(RhumbError::Validation("经纬度必须是有限数值".into()));
    }
    // 经度必须落在 [-180, 180]；RangeInclusive::contains 判断是否在闭区间内
    if !(-180.0..=180.0).contains(&lng) {
        return Err(RhumbError::Validation(format!("经度超出范围：{lng}")));
    }
    // 纬度必须落在 [-90, 90]
    if !(-90.0..=90.0).contains(&lat) {
        return Err(RhumbError::Validation(format!("纬度超出范围：{lat}")));
    }
    // 【可优化】可以在此识别“经纬度填反”（|lat|>90 而 |lng|<=90）并给出提示，或对 (0,0) 这类常见占位值给出警告
    // !!!没有必要
    Ok(()) // 全部通过
}
