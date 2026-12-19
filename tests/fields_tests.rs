// 字段匹配测试
use rhumb::fields::{resolve_coordinate_fields, resolve_field};

fn h(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn default_candidates_priority() {
    // LNG 优先于 经度 优先于 X
    assert_eq!(resolve_coordinate_fields(&h(&["ID", "X", "Y", "经度", "纬度"]), None, None).unwrap(), (3, 4));
    assert_eq!(resolve_coordinate_fields(&h(&["x", "y", "lng", "lat"]), None, None).unwrap(), (2, 3));
}

#[test]
fn names_are_normalized() {
    assert_eq!(resolve_field(&h(&["Long itude", "La_t"]), "longitude").unwrap(), 0);
    assert_eq!(resolve_field(&h(&["Long itude", "La_t"]), "LAT").unwrap(), 1);
}

#[test]
fn explicit_names_override_defaults() {
    assert_eq!(resolve_coordinate_fields(&h(&["LNG", "LAT", "E", "N"]), Some("E"), Some("N")).unwrap(), (2, 3));
}

#[test]
fn errors_are_informative() {
    let e = resolve_coordinate_fields(&h(&["a", "b"]), None, None).unwrap_err().to_string();
    assert!(e.contains("无法自动识别经度字段") && e.contains("LNG、经度、X") && e.contains("a, b"), "{e}");
    let e = resolve_coordinate_fields(&h(&["LNG", "a"]), None, None).unwrap_err().to_string();
    assert!(e.contains("无法自动识别纬度字段") && e.contains("LAT、纬度、Y"), "{e}");
    let e = resolve_field(&h(&["a"]), "zzz").unwrap_err().to_string();
    assert!(e.contains("找不到字段 'zzz'") && e.contains("可用字段：a"), "{e}");
}

#[test]
fn same_column_is_rejected() {
    assert!(resolve_coordinate_fields(&h(&["LNG", "LAT"]), Some("LNG"), Some("lng")).is_err());
}
