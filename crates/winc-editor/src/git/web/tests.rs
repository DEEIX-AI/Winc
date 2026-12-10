use super::*;

/// 各种写法的远程地址得出同一个仓库网页；自建平台按设置，其余按域名判断。
#[test]
fn remote_urls_give_the_repository_page() {
    let none = |_: &str| None;
    for url in [
        "https://github.com/a/b.git",
        "https://user@github.com/a/b/",
        "git@github.com:a/b.git",
        "ssh://git@github.com:22/a/b.git",
    ] {
        let repo = WebRepo::of(url, none).unwrap();
        assert_eq!(
            (repo.forge, repo.base.as_str()),
            (Forge::GitHub, "https://github.com/a/b"),
            "{url}"
        );
    }
    let lab = WebRepo::of("git@gitlab.com:g/sub/p.git", none).unwrap();
    assert_eq!(
        (lab.forge, lab.base.as_str()),
        (Forge::GitLab, "https://gitlab.com/g/sub/p")
    );
    let corp = |host: &str| (host == "git.corp.com").then_some(Forge::Gitea);
    let own = WebRepo::of("http://git.corp.com:8080/t/r", corp).unwrap();
    assert_eq!(
        (own.forge, own.base.as_str()),
        (Forge::Gitea, "http://git.corp.com:8080/t/r")
    );
    for url in [
        "/srv/repo.git",
        "file:///srv/repo",
        "../repo",
        "C:\\repo",
        "https://host/single",
    ] {
        assert_eq!(WebRepo::of(url, none), None, "{url}");
    }
}

/// 提交和分支的网页按平台的写法，分支名里的特殊字符编码，`/` 保留。
#[test]
fn links_follow_each_forge() {
    let repo = |forge| WebRepo {
        forge,
        base: "https://h/o/r".into(),
    };
    assert_eq!(
        repo(Forge::GitHub).commit("abc"),
        "https://h/o/r/commit/abc"
    );
    assert_eq!(
        repo(Forge::GitLab).commit("abc"),
        "https://h/o/r/-/commit/abc"
    );
    assert_eq!(
        repo(Forge::Bitbucket).commit("abc"),
        "https://h/o/r/commits/abc"
    );
    assert_eq!(
        repo(Forge::GitHub).branch("feat/a b#1"),
        "https://h/o/r/tree/feat/a%20b%231"
    );
    assert_eq!(
        repo(Forge::GitLab).branch("dev"),
        "https://h/o/r/-/tree/dev"
    );
    assert_eq!(
        repo(Forge::Bitbucket).branch("dev"),
        "https://h/o/r/src/dev"
    );
    assert_eq!(
        repo(Forge::Gitea).branch("dev"),
        "https://h/o/r/src/branch/dev"
    );
}
