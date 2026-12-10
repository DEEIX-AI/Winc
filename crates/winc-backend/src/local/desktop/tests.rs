//! 桌面目录判断的测试：路径的比较方式。

use super::*;

#[test]
fn same_dir_ignores_case_and_trailing_separators() {
    assert!(same_dir(
        Path::new("/Users/Ann/Desktop"),
        Path::new("/users/ann/desktop/")
    ));
    assert!(same_dir(
        Path::new("/Users/Ann/./Desktop"),
        Path::new("/Users/Ann/Desktop")
    ));
}
