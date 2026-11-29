//! Git 的 HTTP(S) 凭据和远程连接的 SSH 登录密码的保存位置：操作系统的凭据存储，不写入文件。
//!
//! macOS 为钥匙串，Windows 为凭据管理器，其他 Unix 平台为 Secret Service（D-Bus）。两类条目分属
//! 两个服务名（[`GIT`]、[`SSH`]），内容都是用户名、换行符和密码。Git 条目的名称是 `协议://主机`
//! 或 `协议://用户名@主机`，SSH 条目的名称是连接目标。测试中使用进程内的表，不访问系统的凭据存储。

#[cfg(all(target_os = "macos", not(test)))]
#[path = "credentials/macos.rs"]
mod imp;
#[cfg(all(windows, not(test)))]
#[path = "credentials/windows.rs"]
mod imp;
#[cfg(all(unix, not(target_os = "macos"), not(test)))]
#[path = "credentials/secret_service.rs"]
mod imp;
#[cfg(any(test, not(any(unix, windows))))]
mod imp {
    use std::collections::BTreeMap;
    use std::sync::{Mutex, PoisonError};

    /// 各条目，键是（服务名，条目名）。
    static ENTRIES: Mutex<BTreeMap<(String, String), String>> = Mutex::new(BTreeMap::new());

    fn entries() -> std::sync::MutexGuard<'static, BTreeMap<(String, String), String>> {
        ENTRIES.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn key(service: &str, name: &str) -> (String, String) {
        (service.to_owned(), name.to_owned())
    }

    pub(super) fn available() -> bool {
        cfg!(test)
    }

    pub(super) fn get(service: &str, name: &str) -> Option<String> {
        entries().get(&key(service, name)).cloned()
    }

    pub(super) fn set(service: &str, name: &str, secret: &str) -> bool {
        entries().insert(key(service, name), secret.to_owned());
        true
    }

    pub(super) fn delete(service: &str, name: &str) {
        entries().remove(&key(service, name));
    }

    pub(super) fn names(service: &str) -> Vec<String> {
        let entries = entries();
        let found = entries.keys().filter(|(owner, _)| owner == service);
        found.map(|(_, name)| name.clone()).collect()
    }
}

/// Git 的 HTTP(S) 凭据在系统凭据存储中所属的服务名，用户在系统的钥匙串工具中按此名称查找。
const GIT: &str = "Winc Git";
/// 远程连接的 SSH 登录密码所属的服务名，与 [`GIT`] 分开：关闭其中一类时只清除这一类。
const SSH: &str = "Winc SSH";

/// 一份已保存的凭据。
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Credential {
    /// 用户名。
    pub username: String,
    /// 密码或访问令牌。
    pub password: String,
}

/// 是否有可用的系统凭据存储。
pub(crate) fn available() -> bool {
    imp::available()
}

/// 返回 `scheme://host` 的条目名；`username` 不为空时是该用户名专用的条目。
fn entry(origin: &str, username: Option<&str>) -> Option<String> {
    let (scheme, host) = origin.split_once("://")?;
    Some(match username {
        Some(user) => format!("{scheme}://{user}@{host}"),
        None => origin.to_owned(),
    })
}

/// 读取服务 `service` 的条目 `name`。
fn read(service: &str, name: &str) -> Option<Credential> {
    let secret = imp::get(service, name)?;
    let (username, password) = secret.split_once('\n')?;
    Some(Credential {
        username: username.to_owned(),
        password: password.to_owned(),
    })
}

/// 返回为 `origin`（`scheme://host`）保存的凭据；`username` 不为空时只返回该用户名的凭据。
pub(crate) fn find(origin: &str, username: Option<&str>) -> Option<Credential> {
    let found = read(GIT, &entry(origin, username)?)?;
    username
        .is_none_or(|user| user == found.username)
        .then_some(found)
}

/// 保存 `origin` 的凭据，返回是否成功。
///
/// 写入两个条目：该用户名专用的条目，以及地址不含用户名时使用的条目。
pub(crate) fn save(origin: &str, credential: &Credential) -> bool {
    // 用户名含换行符时无法按「用户名、换行符、密码」存取。
    if credential.username.contains('\n') {
        return false;
    }
    let (Some(own), Some(shared)) = (
        entry(origin, Some(&credential.username)),
        entry(origin, None),
    ) else {
        return false;
    };
    let secret = format!("{}\n{}", credential.username, credential.password);
    let own = imp::set(GIT, &own, &secret);
    imp::set(GIT, &shared, &secret) && own
}

/// 删除 `origin` 的凭据；`username` 不为空时只删除该用户名的凭据。
pub(crate) fn forget(origin: &str, username: Option<&str>) {
    let Some(shared) = entry(origin, None) else {
        return;
    };
    if let Some(user) = username {
        if let Some(name) = entry(origin, Some(user)) {
            imp::delete(GIT, &name);
        }
        if read(GIT, &shared).is_some_and(|found| found.username != user) {
            return;
        }
    }
    imp::delete(GIT, &shared);
}

/// 删除全部已保存的 Git 凭据，返回涉及的地址数（个）。
pub(crate) fn forget_all() -> usize {
    let names = imp::names(GIT);
    for name in &names {
        imp::delete(GIT, name);
    }
    hosts(&names)
}

/// 返回为连接目标 `target` 保存的 SSH 登录密码；`username` 是保存时 `ssh` 提示中的
/// `用户@主机`，由调用方核对它与这次的提示相同。
///
/// 访问系统的凭据存储，可能等待用户解锁钥匙串：应在后台线程调用。
pub(crate) fn find_ssh(target: &str) -> Option<Credential> {
    read(SSH, target)
}

/// 保存连接目标 `target` 的 SSH 登录密码，返回是否成功；`login` 是 `ssh` 提示中的
/// `用户@主机`，含换行符时不保存。应在后台线程调用（见 [`find_ssh`]）。
pub(crate) fn save_ssh(target: &str, login: &str, password: &str) -> bool {
    !login.contains('\n') && imp::set(SSH, target, &format!("{login}\n{password}"))
}

/// 删除连接目标 `target` 的 SSH 登录密码。应在后台线程调用（见 [`find_ssh`]）。
pub(crate) fn forget_ssh(target: &str) {
    imp::delete(SSH, target);
}

/// 删除全部已保存的 SSH 登录密码，返回删除的条数。应在后台线程调用（见 [`find_ssh`]）。
pub(crate) fn forget_all_ssh() -> usize {
    let names = imp::names(SSH);
    for name in &names {
        imp::delete(SSH, name);
    }
    names.len()
}

/// 返回条目 `names` 涉及的地址数：同一地址的两个条目只计一次。
fn hosts(names: &[String]) -> usize {
    let mut hosts: Vec<&str> = names
        .iter()
        .map(|name| {
            name.rsplit_once('@')
                .map_or(name.as_str(), |(_, host)| host)
        })
        .map(|name| name.rsplit_once("://").map_or(name, |(_, host)| host))
        .collect();
    hosts.sort_unstable();
    hosts.dedup();
    hosts.len()
}

#[cfg(test)]
mod tests;
