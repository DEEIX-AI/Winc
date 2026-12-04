//! 端口转发的测试：本机端口的选择。

use super::*;

/// 端口被占用时另选一个 IPv4、IPv6 都空闲的端口。
#[test]
fn a_busy_port_is_replaced_by_a_free_one() {
    let busy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let taken = busy.local_addr().unwrap().port();
    assert_ne!(free_port(taken).unwrap(), taken);
}
