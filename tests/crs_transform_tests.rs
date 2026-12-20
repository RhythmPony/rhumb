// 坐标系选择与坐标转换测试（需要 GDAL / PROJ 数据可用）
use gdal::spatial_ref::SpatialRef;
use rhumb::{crs, output::PointRecord, transform};

fn pt(row: usize, lng: f64, lat: f64) -> PointRecord {
    PointRecord { source_row: row, attributes: vec![], longitude: lng, latitude: lat, x: 0.0, y: 0.0 }
}

fn auto(points: &[PointRecord]) -> String {
    crs::describe(&crs::resolve_target(None, points).unwrap())
}

#[test]
fn auto_utm_zone_northern_and_southern() {
    assert_eq!(auto(&[pt(2, -4.0, 5.3), pt(3, -4.1, 5.4)]), "EPSG:32630"); // 阿比让附近：30N 带
    assert_eq!(auto(&[pt(2, 30.0, -20.0)]), "EPSG:32736"); // 36S 带
}

#[test]
fn auto_utm_handles_data_crossing_the_antimeridian() {
    // 数据跨 180° 经线：经度 177° 与 -179°。旧算法取中点得到 -1° → 30 带（完全错误）；
    // 现在应当按“跨线后的范围”取 179° 所在的 60 带
    assert_eq!(auto(&[pt(2, 177.0, 10.0), pt(3, -179.0, 10.0)]), "EPSG:32660");
}

#[test]
fn auto_utm_rejects_polar_data() {
    let e = crs::resolve_target(None, &[pt(2, 10.0, 88.0)]).err().unwrap().to_string();
    assert!(e.contains("超出常规 UTM 自动选带范围"), "{e}");
}

#[test]
fn explicit_epsg_forms() {
    for (spec, expect) in [("EPSG:32630", "EPSG:32630"), ("epsg:4326", "EPSG:4326"), ("32631", "EPSG:32631"), ("  EPSG:3857 ", "EPSG:3857")] {
        let s = crs::resolve_target(Some(spec), &[]).unwrap();
        assert_eq!(crs::describe(&s), expect, "{spec}");
    }
}

#[test]
fn bad_crs_specs_have_clear_errors() {
    let e = crs::resolve_target(Some("EPSG:abc"), &[]).err().unwrap().to_string();
    assert!(e.contains("无效 EPSG 代码"), "{e}"); // 已统一为简体
    let e = crs::resolve_target(Some(""), &[]).err().unwrap().to_string();
    assert!(e.contains("无效 EPSG 代码"), "{e}");
    // 写成 .prj 路径但文件不存在：明确报文件不存在
    let e = crs::resolve_target(Some("nowhere/missing.prj"), &[]).err().unwrap().to_string();
    assert!(e.contains("PRJ 文件不存在"), "{e}");
    // 不是文件也不是 .prj 路径，就按 WKT 文本解析，解析不了报 WKT/PRJ 无法解析
    let e = crs::resolve_target(Some("this is not wkt"), &[]).err().unwrap().to_string();
    assert!(e.contains("WKT/PRJ 无法解析"), "{e}");
}

#[test]
fn wkt_and_prj_file_are_accepted() {
    let wkt = SpatialRef::from_epsg(32630).unwrap().to_wkt().unwrap();
    assert!(crs::resolve_target(Some(&wkt), &[]).is_ok());
    let p = std::env::temp_dir().join(format!("rhumb_test_{}.prj", std::process::id()));
    std::fs::write(&p, &wkt).unwrap();
    assert!(crs::resolve_target(Some(p.to_str().unwrap()), &[]).is_ok());
}

#[test]
fn batch_transform_matches_known_values() {
    let target = crs::resolve_target(Some("EPSG:32630"), &[]).unwrap();
    let out = transform::transform_all(vec![pt(2, -5.25, 5.33), pt(3, -3.0, 0.0)], &target).unwrap();
    assert_eq!(out.ok.len(), 2);
    assert!(out.failed.is_empty());
    // 与旧版（逐点转换）在示例数据上的结果一致：-5.25, 5.33 → (250643.26, 589597.17)
    assert!((out.ok[0].x - 250643.2616).abs() < 0.01, "{}", out.ok[0].x);
    assert!((out.ok[0].y - 589597.1677).abs() < 0.01, "{}", out.ok[0].y);
    // 中央经线 -3° 上的点：x = 500000
    assert!((out.ok[1].x - 500000.0).abs() < 1e-6);
}

#[test]
fn failing_points_are_reported_individually_and_the_rest_continue() {
    // 正射投影只能显示半球：背面的点（经度 180°）无法转换。以前整个任务中止，现在只记录该点
    let ortho = r#"PROJCS["ortho",GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433]],PROJECTION["Orthographic"],PARAMETER["latitude_of_center",0],PARAMETER["longitude_of_center",0],PARAMETER["false_easting",0],PARAMETER["false_northing",0],UNIT["metre",1]]"#;
    let target = crs::resolve_target(Some(ortho), &[]).unwrap();
    let out = transform::transform_all(vec![pt(2, 0.0, 0.0), pt(3, 180.0, 0.0), pt(4, 10.0, 10.0)], &target).unwrap();
    assert_eq!(out.ok.iter().map(|p| p.source_row).collect::<Vec<_>>(), [2, 4], "成功的点保持原有顺序");
    assert_eq!(out.failed.len(), 1);
    assert_eq!(out.failed[0].0.source_row, 3);
    println!("失败原因：{}", out.failed[0].1);
}

#[test]
fn empty_input_is_fine() {
    let target = crs::resolve_target(Some("EPSG:32630"), &[]).unwrap();
    let out = transform::transform_all(vec![], &target).unwrap();
    assert!(out.ok.is_empty() && out.failed.is_empty());
}

#[test]
fn input_crs_defaults_to_wgs84_and_accepts_aliases() {
    assert_eq!(crs::describe(&crs::resolve_input(None).unwrap()), "EPSG:4326");
    for (spec, expect) in [("WGS84", "EPSG:4326"), ("wgs 84", "EPSG:4326"), ("CGCS2000", "EPSG:4490"), ("EPSG:32630", "EPSG:32630")] {
        assert_eq!(crs::describe(&crs::resolve_input(Some(spec)).unwrap()), expect, "{spec}");
    }
    assert!(crs::resolve_input(Some("EPSG:abc")).is_err());
}

#[test]
fn transform_from_projected_input_and_auto_utm_from_projected_points() {
    let src = crs::resolve_input(Some("EPSG:32630")).unwrap();
    let pts = vec![pt(2, 250643.2616, 589597.1677)];
    // 自动选带：先换算成经纬度（约 -5.25°, 5.33°）→ 30N 带
    assert_eq!(crs::describe(&crs::resolve_target_from(None, &pts, &src).unwrap()), "EPSG:32630");
    let wgs = crs::resolve_target_from(Some("EPSG:4326"), &pts, &src).unwrap();
    let out = transform::transform_from(pts, &src, &wgs).unwrap();
    assert!((out.ok[0].x + 5.25).abs() < 1e-6 && (out.ok[0].y - 5.33).abs() < 1e-6);
}
