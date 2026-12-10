#[test]
fn repo_nieve_jsonc_loads() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../nieve.jsonc");
    let config = nieve_config::parse_file(&path).expect("parse repo nieve.jsonc");
    assert_eq!(config.root, Some(true));
    assert_eq!(config.format.as_ref().unwrap().line_width, Some(100));
    assert!(config.hosts.contains_key("engine"));
    assert_eq!(
        config
            .lint
            .as_ref()
            .unwrap()
            .rules
            .as_ref()
            .unwrap()
            .recommended,
        Some(true)
    );
}
