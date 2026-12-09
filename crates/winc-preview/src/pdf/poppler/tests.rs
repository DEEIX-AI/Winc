//! `poppler` 的测试：解析 `pdfinfo` 的输出和 `pdftoppm` 的位图，不运行 poppler-utils。

use super::*;

fn size(width: f64, height: f64) -> PageSize {
    PageSize { width, height }
}

/// 各页的大小按旋转换算；页号不连续、页数与 `Pages:` 不符、大小不是数时整个输出作废。
#[test]
fn page_sizes_follow_the_rotation_and_must_be_consistent() {
    let info = "Pages:          3\n\
                Page    1 size: 612 x 792 pts (letter)\nPage    1 rot: 0\n\
                Page    2 size: 200 x 100 pts\nPage    2 rot: 90\n\
                Page    3 size: 10.5 x 20.5 pts\nPage    3 rot: 180\n";
    let pages = [size(612.0, 792.0), size(100.0, 200.0), size(10.5, 20.5)];
    assert_eq!(parse_info(info).as_deref(), Some(pages.as_slice()));
    for broken in [
        "Pages: 2\nPage 1 size: 1 x 1 pts\nPage 1 rot: 0\n",
        "Pages: 1\nPage 2 size: 1 x 1 pts\nPage 2 rot: 0\n",
        "Pages: 1\nPage 1 size: NaN x 1 pts\n",
        "Page 1 size: 1 x 1 pts\n",
    ] {
        assert_eq!(parse_info(broken), None, "{broken}");
    }
}

/// 位图居中放进白色底；舍入多出的边裁掉；文件头的注释被跳过；头不合格或超出请求的大小时不读。
#[test]
fn a_ppm_is_placed_on_white_and_checked_against_the_request() {
    let ppm = |header: &str, body: &[u8]| [header.as_bytes(), body].concat();
    let rgba = |pixels: &Pixels, x: usize, y: usize| {
        let at = (y * pixels.width as usize + x) * 4;
        pixels.rgba[at..at + 4].to_vec()
    };
    let small = ppm("P6\n# comment\n2 1\n255\n", &[1, 2, 3, 4, 5, 6]);
    let pixels = read_ppm(&mut small.as_slice(), 4, 3).unwrap();
    assert_eq!(rgba(&pixels, 1, 1), [1, 2, 3, 255]);
    assert_eq!(rgba(&pixels, 2, 1), [4, 5, 6, 255]);
    assert_eq!(rgba(&pixels, 0, 0), [255; 4]);

    let wide = ppm("P6\n5 1\n255\n", &[9; 15]);
    let pixels = read_ppm(&mut wide.as_slice(), 4, 1).unwrap();
    assert_eq!(rgba(&pixels, 3, 0), [9, 9, 9, 255]);

    for (name, bad) in [
        ("larger than requested", ppm("P6\n7 1\n255\n", &[0; 21])),
        ("not P6", ppm("P5\n1 1\n255\n", &[0; 3])),
        ("not 8 bits", ppm("P6\n1 1\n65535\n", &[0; 3])),
        ("truncated", ppm("P6\n2 1\n255\n", &[0; 3])),
    ] {
        assert!(read_ppm(&mut bad.as_slice(), 4, 3).is_none(), "{name}");
    }
}

/// 需要密码的文件报告为加密，其余打不开的文件报告为无效。
#[test]
fn a_password_prompt_is_reported_as_encryption() {
    let encrypted = open_error("Command Line Error: Incorrect password\n");
    assert_eq!(encrypted, t!("preview-pdf-encrypted"));
    assert_eq!(
        open_error("Syntax Error: Couldn't read xref"),
        t!("preview-pdf-invalid")
    );
}
