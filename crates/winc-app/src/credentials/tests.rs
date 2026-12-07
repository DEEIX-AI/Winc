//! 凭据存取规则的测试，使用进程内的表。

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// 返回用户名为 `username` 的凭据；密码在运行时生成，每次调用都不同。
fn credential(username: &str) -> Credential {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    Credential {
        username: username.to_owned(),
        password: format!("{}-{serial}", std::process::id()),
    }
}

/// 保存后按地址或按用户名都能取回；指定的用户名与保存的不同时没有结果。
#[test]
fn a_saved_credential_is_found_by_origin_and_by_username() {
    let origin = "https://find.credentials.test";
    let alice = credential("alice");
    assert!(find(origin, None).is_none());
    assert!(save(origin, &alice));
    assert!(find(origin, None).as_ref() == Some(&alice));
    assert!(find(origin, Some("alice")).as_ref() == Some(&alice));
    assert!(find(origin, Some("bob")).is_none());
}

/// 同一地址的第二个用户名不影响第一个；不指定用户名时取最近保存的。
#[test]
fn two_usernames_on_one_host_are_kept_apart() {
    let origin = "https://two.credentials.test";
    let (alice, bob) = (credential("alice"), credential("bob"));
    save(origin, &alice);
    save(origin, &bob);
    assert!(find(origin, Some("alice")).as_ref() == Some(&alice));
    assert!(find(origin, None).as_ref() == Some(&bob));
    // 删除 alice 的凭据：不指定用户名时仍取到 bob 的。
    forget(origin, Some("alice"));
    assert!(find(origin, Some("alice")).is_none());
    assert!(find(origin, None).as_ref() == Some(&bob));
    forget(origin, Some("bob"));
    assert!(find(origin, None).is_none());
}

/// 用户名含换行符时不保存；不是 `协议://主机` 的地址没有条目。
#[test]
fn malformed_input_is_not_stored() {
    assert!(!save("https://bad.credentials.test", &credential("a\nb")));
    assert!(find("https://bad.credentials.test", None).is_none());
    assert!(!save("bad.credentials.test", &credential("a")));
}

/// 同一地址的两个条目只计一次。
#[test]
fn hosts_are_counted_once() {
    let names = [
        "https://alice@count.test".to_owned(),
        "https://count.test".to_owned(),
        "http://other.test".to_owned(),
    ];
    assert_eq!(hosts(&names), 2);
}

/// SSH 登录密码与 Git 凭据属于不同的服务：同名的条目互不覆盖，删除一类不影响另一类，各自
/// 只列出自己的条目（清除全部时据此只删除这一类）。`用户@主机` 含换行符时不保存。
#[test]
fn ssh_passwords_are_kept_apart_from_git_credentials() {
    let name = "https://apart.credentials.test";
    let git = credential("me");
    assert!(save(name, &git));
    assert!(save_ssh(name, "me@apart", "s3cret"));
    assert!(find(name, None).as_ref() == Some(&git));
    assert_eq!(find_ssh(name).unwrap().password, "s3cret");
    assert!(imp::names(SSH).contains(&name.to_owned()));
    assert!(imp::names(GIT).contains(&name.to_owned()));

    forget_ssh(name);
    assert!(find_ssh(name).is_none());
    assert!(find(name, None).as_ref() == Some(&git));
    assert!(!imp::names(SSH).contains(&name.to_owned()));
    forget(name, None);
    assert!(!save_ssh("bad.credentials.test", "me\n@bad", "s3cret"));
}

/// 插件机密设置按插件分开：列出和删除只涉及该插件的条目，标识互为前缀的插件不受影响。
#[test]
fn plugin_secrets_are_scoped_to_their_plugin() {
    let (plugin, neighbour) = ("scope.credentials", "scope.credentialsx");
    assert!(save_plugin_secret(plugin, "token", "t-1"));
    assert!(save_plugin_secret(plugin, "other", "o-1"));
    assert!(save_plugin_secret(neighbour, "token", "n-1"));
    assert_eq!(plugin_secret_keys(plugin), ["other", "token"]);
    assert_eq!(find_plugin_secret(plugin, "token").as_deref(), Some("t-1"));
    assert_eq!(forget_plugin_secrets(plugin), 2);
    assert!(plugin_secret_keys(plugin).is_empty());
    assert_eq!(
        find_plugin_secret(neighbour, "token").as_deref(),
        Some("n-1")
    );
    forget_plugin_secret(neighbour, "token");
    assert!(find_plugin_secret(neighbour, "token").is_none());
}
