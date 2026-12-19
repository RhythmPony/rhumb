use rhumb::coordinate::{parse_coordinate, Axis};
#[test] fn parses_decimal_and_directions() {
    assert!((parse_coordinate("-5.25",Axis::Longitude).unwrap()+5.25).abs()<1e-12);
    assert!((parse_coordinate("5.25W",Axis::Longitude).unwrap()+5.25).abs()<1e-12);
    assert!((parse_coordinate("N5.5",Axis::Latitude).unwrap()-5.5).abs()<1e-12);
    assert_eq!(parse_coordinate("0",Axis::Longitude).unwrap(),0.0);
}
#[test] fn parses_dms_dm() {
    assert!((parse_coordinate("W5°15'30\"",Axis::Longitude).unwrap()+5.258333333333333).abs()<1e-10);
    assert!((parse_coordinate("5°15.5'W",Axis::Longitude).unwrap()+5.258333333333333).abs()<1e-10);
}
#[test] fn rejects_bad_minutes_and_axis() {
    assert!(parse_coordinate("5°75'00\"",Axis::Longitude).is_err());
    assert!(parse_coordinate("W5.0",Axis::Latitude).is_err());
}
