use core_models::numbers::parse_decimal_list;

#[test]
fn parses_comma_and_dot_lists() {
    assert_eq!(
        parse_decimal_list("12,50, 12,50").unwrap(),
        vec![12.5, 12.5]
    );
    assert_eq!(
        parse_decimal_list("5.0; 7.0\n9.0").unwrap(),
        vec![5.0, 7.0, 9.0]
    );
    assert_eq!(parse_decimal_list("  ").unwrap(), Vec::<f64>::new());
    assert!(parse_decimal_list("12,5,x").is_err());
}
