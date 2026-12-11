use super::*;

/// 各种写法的远程地址得出小写的主机，本地路径与 `file://` 地址没有主机。
#[test]
fn remote_urls_give_their_host() {
    for (url, host) in [
        (
            "https://user:pw@GitHub.com:8443/a/b.git",
            Some("github.com"),
        ),
        (
            "ssh://git@gitlab.example.com:2222/g/p.git",
            Some("gitlab.example.com"),
        ),
        ("git@gitlab.com:group/repo.git", Some("gitlab.com")),
        ("git://host.org/repo", Some("host.org")),
        ("ssh://git@[::1]:22/repo", Some("::1")),
        ("file:///srv/repo.git", None),
        ("/srv/repo.git", None),
        ("../repo", None),
        ("./a:b", None),
        ("C:\\repos\\a", None),
    ] {
        assert_eq!(remote_host(url).as_deref(), host, "{url}");
    }
    assert_eq!(
        address_host("Gitlab.Corp.com").as_deref(),
        Some("gitlab.corp.com")
    );
    assert_eq!(
        address_host("https://gitlab.corp.com/").as_deref(),
        Some("gitlab.corp.com")
    );
    assert_eq!(address_host(" "), None);
}
