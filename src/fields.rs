use crate::error::{RhumbError, Result}; // 引入错误类型与 Result 别名

// 字段名规范化：去首尾空白 → 转小写 → 去掉空格、下划线、连字符，使 "Lng"、"L N G"、"lng_"、"LNG" 等都视为同一个名字
fn norm(s: &str) -> String {
    s.trim().to_lowercase().replace(' ', "").replace('_', "").replace('-', "")
}

// 在表头 headers 中查找用户指定的字段名 requested，返回它所在的列下标（从 0 开始）
pub fn resolve_field(headers: &[String], requested: &str) -> Result<usize> {
    let target = norm(requested); // 先把要找的名字规范化
    headers
        .iter() // 遍历每个表头
        .position(|h| norm(h) == target) // 规范化后相等的第一列；重名列时只取第一个
        .ok_or_else(|| {
            // 没找到：报错并列出所有可用字段，方便用户改正
            RhumbError::Field(format!("找不到字段 '{requested}'。可用字段：{}", headers.join(", ")))
        })
}

// 确定经度列和纬度列的下标：用户给了名字就按名字找，否则按候选名自动识别（LNG > 经度 > X，LAT > 纬度 > Y）
pub fn resolve_coordinate_fields(headers: &[String], lng: Option<&str>, lat: Option<&str>) -> Result<(usize, usize)> {
    let x = match lng {
        Some(s) => resolve_field(headers, s)?, // 指定了 -lng：按名字精确匹配
        None => find_first(headers, &["LNG", "经度", "X"]) // 未指定：按优先级依次尝试候选名
            .ok_or_else(|| {
                RhumbError::Field(format!("无法自动识别经度字段。候选字段：LNG、经度、X。现有字段：{}", headers.join(", ")))
            })?,
    };
    let y = match lat {
        Some(s) => resolve_field(headers, s)?, // 指定了 -lat：按名字精确匹配
        None => find_first(headers, &["LAT", "纬度", "Y"]) // 未指定：按优先级依次尝试候选名
            .ok_or_else(|| {
                RhumbError::Field(format!("无法自动识别纬度字段。候选字段：LAT、纬度、Y。现有字段：{}", headers.join(", ")))
            })?,
    };
    // 经度和纬度不能指向同一列
    if x == y {
        return Err(RhumbError::Field("经度字段和纬度字段不能是同一列".into()));
    }
    Ok((x, y)) // 返回 (经度列下标, 纬度列下标)
    // 【可优化】经度/纬度两段几乎一样的代码可抽成一个小函数，减少重复
    // !!!帮我优化
}

// 按候选名的先后顺序在表头里找，返回第一个命中的列下标；都没有则返回 None
fn find_first(headers: &[String], candidates: &[&str]) -> Option<usize> {
    for c in candidates {
        // 优先级由候选名顺序决定：先找到 LNG 就不会再看“经度”
        if let Some(i) = headers.iter().position(|h| norm(h) == norm(c)) {
            return Some(i);
        }
    }
    None // 所有候选名都不存在
}
