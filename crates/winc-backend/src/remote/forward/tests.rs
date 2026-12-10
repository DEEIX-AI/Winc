//! 端口转发的测试：本机端口的选择。

use super::*;

/// 端口空闲时取它；被占用时另选一个 IPv4、IPv6 都空闲的端口。
///
/// 同时运行的其他测试会占用临时端口，释放后的端口可能被抢走：换一个端口重试。
#[test]
fn a_busy_port_is_replaced_by_a_free_one() {
    let kept = (0..8).any(|_| {
        let Ok(busy) = free_port(0).and_then(|p| TcpListener::bind((Ipv4Addr::LOCALHOST, p)))
        else {
            return false;
        };
        let taken = busy.local_addr().unwrap().port();
        assert_ne!(free_port(taken).unwrap(), taken);
        drop(busy);
        free_port(taken).unwrap() == taken
    });
    assert!(kept);
}
