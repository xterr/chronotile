use super::*;

#[test]
fn wildcard_bind_address_is_rewritten_to_loopback() {
    let url = base_url("http://0.0.0.0:27425").expect("valid url");
    assert_eq!(url.as_str(), "http://127.0.0.1:27425/");
}

#[test]
fn remote_base_keeps_its_path_prefix() {
    let url = base_url("https://example.test/opencode").expect("valid url");
    assert_eq!(url.as_str(), "https://example.test/opencode/");
}

#[test]
fn non_http_urls_are_rejected() {
    assert!(base_url("file:///etc/passwd").is_err());
}
