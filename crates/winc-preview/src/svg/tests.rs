//! SVG 解析与绘制的测试：属性值、形状、裁剪与蒙版、滤镜、图案、文字排版、资源上限。

use super::*;

/// 按 `w` × `h` 绘制，取坐标 (x, y) 处的像素。
fn pixel(svg: &str, w: u32, h: u32, x: u32, y: u32) -> [u8; 4] {
    let drawing = Drawing::parse(svg, None, Some(Arc::new(BoxGlyphs))).unwrap();
    let pixels = drawing.render(w, h);
    let i = ((y * w + x) * 4) as usize;
    pixels.rgba[i..i + 4].try_into().unwrap()
}

#[test]
fn extreme_filters_finish_quickly() {
    // 标准差比图还大时按图的尺寸封顶，否则 1e9 的标准差要遍历数十亿格。
    // 系数会算成 NaN，而 `clamp` 的上界是 NaN 时会 panic。
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
            <defs><filter id="f"><feGaussianBlur stdDeviation="1e9"/></filter></defs>
            <rect width="8" height="8" fill="red" filter="url(#f)"/>
        </svg>"##;
    let start = std::time::Instant::now();
    let center = pixel(svg, 8, 8, 4, 4);
    assert!(center[0] > 200 && center[3] > 0, "{center:?}");
    assert!(start.elapsed().as_secs() < 5, "模糊画得太慢");

    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
            <defs><filter id="f"><feComposite in="SourceGraphic" in2="SourceGraphic" operator="arithmetic" k1="NaN"/></filter></defs>
            <rect width="8" height="8" fill="red" filter="url(#f)"/>
        </svg>"##;
    let _ = pixel(svg, 8, 8, 4, 4);
}

#[test]
fn odd_filter_numbers_do_not_panic_or_hang() {
    let svg = |primitive: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
                <defs><filter id="f">{primitive}</filter></defs>
                <rect width="8" height="8" fill="red" filter="url(#f)"/></svg>"##
        )
    };
    // 偏移极大：`floor() as isize` 再相减会溢出；偏移出画布后什么都不剩。
    assert_eq!(alpha(&svg(r#"<feOffset dx="-1e30"/>"#), 8, 8, 4, 4), 0);
    // `NaN` 不是有效数值，按未写（0）处理。
    assert_eq!(
        pixel(&svg(r#"<feOffset dx="NaN"/>"#), 8, 8, 4, 4),
        [255, 0, 0, 255]
    );
    // 矩阵里的 1e39 在 `f32` 中是无穷大，乘以 0 得 NaN：透明度为 NaN 时按全透明处理。
    let matrix = r#"<feColorMatrix values="1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 1e39 0 0 0"/>"#;
    assert_eq!(alpha(&svg(matrix), 8, 8, 4, 4), 0);
    // 半径极大的膨胀：每个像素扫描一遍窗口要执行数十亿次。
    let start = std::time::Instant::now();
    let dilate = r#"<feMorphology operator="dilate" radius="1e9"/>"#;
    assert_eq!(pixel(&svg(dilate), 8, 8, 4, 4), [255, 0, 0, 255]);
    let erode = r#"<feMorphology radius="1e9"/>"#;
    assert_eq!(alpha(&svg(erode), 8, 8, 4, 4), 0);
    assert!(start.elapsed().as_secs() < 5, "腐蚀膨胀画得太慢");
}

#[test]
fn huge_shapes_are_only_rasterized_where_they_are_seen() {
    // 外框 20000×20000 对应 400 MB 的覆盖度缓冲（每像素 1 字节）；宽高乘积超过 `u32` 时
    // zeno 自己还会 panic。画布只有 8×8，只光栅化看得见的那一块，结果相同。
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
            <rect width="20000" height="20000" fill="red"/>
        </svg>"##;
    let start = std::time::Instant::now();
    assert_eq!(pixel(svg, 8, 8, 0, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(svg, 8, 8, 7, 7), [255, 0, 0, 255]);
    assert!(start.elapsed().as_secs() < 5, "画得太慢");

    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
            <rect width="65536" height="65537" fill="red" stroke="blue" stroke-width="2"/>
            <path d="M0 0 L70000 70000" stroke="blue" stroke-width="3"/>
        </svg>"##;
    assert_eq!(pixel(svg, 8, 8, 3, 0)[3], 255, "粗线照样画得出来");
}

#[test]
fn deep_nesting_is_rejected_before_parsing() {
    // 几千层 `<g>` 会让 XML 解析把后台线程（2 MB 栈）的栈用完，整个程序退出。
    let deep = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg">{}{}</svg>"#,
        "<g>".repeat(5000),
        "</g>".repeat(5000)
    );
    let parsed = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || Drawing::parse(&deep, None, None).map(|_| ()))
        .unwrap()
        .join()
        .unwrap();
    assert!(parsed.unwrap_err().contains("嵌套"));
}

#[test]
fn doctype_entities_expand_as_plain_text_only() {
    // 命名空间、样式写在 DOCTYPE 实体中的 SVG；值中的引号不会提前结束属性。
    let svg = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- Generator: Adobe Illustrator -->
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd" [
	<!ENTITY ns_svg "http://www.w3.org/2000/svg">
	<!ENTITY st0 'fill:#ff0000;font-family:"A B"'>
]>
<svg xmlns="&ns_svg;" width="4" height="4"><rect width="4" height="4" style="&st0;"/></svg>"#;
    assert_eq!(pixel(svg, 4, 4, 1, 1), [255, 0, 0, 255]);

    // 行号与原文一致；注释、CDATA 中的引用不展开。预定义实体、参数实体、值为标签的实体
    // 和引用其他实体的实体都不支持。
    let text = "<!DOCTYPE svg [\n<!ENTITY a \"x\">\n<!ENTITY lt \"y\">\n<!ENTITY % p \"z\">\n\
                <!ENTITY g \"<g>\">\n<!ENTITY r \"&a;\">\n]>\n\
                <svg>&a;&lt;<!-- &a; --><![CDATA[&a;]]>&g;&r;&p;&a</svg>";
    let expanded = dtd::expand(text).unwrap();
    assert_eq!(expanded.matches('\n').count(), text.matches('\n').count());
    assert!(
        expanded.ends_with("\n<svg>x&lt;<!-- &a; --><![CDATA[&a;]]>&g;&r;&p;&a</svg>"),
        "{expanded}"
    );
    assert!(matches!(dtd::expand("<svg/>"), Ok(Cow::Borrowed(_))));
    // 格式错误的 DOCTYPE 原样交给 XML 解析，由 XML 解析报错。
    let broken = "<!DOCTYPE svg [<!ENTITY a \"x\"><svg>&a;</svg>";
    assert!(matches!(dtd::expand(broken), Ok(Cow::Borrowed(_))));
    assert!(Drawing::parse(broken, None, None).is_err());
}

#[test]
fn doctype_entities_cannot_nest_deeply_or_blow_up() {
    let parse = |svg: String| {
        std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || Drawing::parse(&svg, None, None).map(|_| ()))
            .unwrap()
            .join()
            .unwrap()
    };
    // 回归：实体中带标签，嵌套层数在展开后相乘，使后台线程栈溢出。
    let mut entities = String::from("<!ENTITY e0 \"\">");
    for i in 1..=8 {
        let g = 1500;
        entities += &format!(
            "<!ENTITY e{i} \"{}&e{};{}\">",
            "<g>".repeat(g),
            i - 1,
            "</g>".repeat(g)
        );
    }
    let svg = |entities: &str, body: &str| {
        format!(
            r#"<!DOCTYPE svg [{entities}]><svg xmlns="http://www.w3.org/2000/svg">{body}</svg>"#
        )
    };
    assert!(parse(svg(&entities, "&e8;")).is_err());
    // 实体引用其他实体：每层放大 100 倍。
    let laughs = format!(
        "<!ENTITY a \"{}\"><!ENTITY b \"{}\"><!ENTITY c \"{}\">",
        "x".repeat(100),
        "&a;".repeat(100),
        "&b;".repeat(100)
    );
    assert!(parse(svg(&laughs, "<text>&c;</text>")).is_err());
    // 纯文本实体被引用多次：展开的总量受上限约束。
    let many = format!("<!ENTITY a \"{}\">", "x".repeat(10_000));
    assert_eq!(
        parse(svg(&many, &format!("<text>{}</text>", "&a;".repeat(1_000)))).unwrap_err(),
        winc_i18n::t!("preview-svg-entities-too-large")
    );
    assert!(parse(svg(&many, &format!("<text>{}</text>", "&a;".repeat(50)))).is_ok());
}

#[test]
fn repeated_effects_stay_bounded() {
    let start = std::time::Instant::now();
    // 图案层层嵌套，每层用上一层填十个矩形：图块数按层数指数增长。
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><defs><pattern id="p0" width="10" height="10" patternUnits="userSpaceOnUse"><rect width="5" height="5" fill="red"/></pattern>"#,
    );
    for k in 1..=6 {
        svg.push_str(&format!(
            r#"<pattern id="p{k}" width="200" height="200" patternUnits="userSpaceOnUse">"#
        ));
        for _ in 0..10 {
            svg.push_str(&format!(
                r##"<rect width="200" height="200" fill="url(#p{})"/>"##,
                k - 1
            ));
        }
        svg.push_str("</pattern>");
    }
    svg.push_str(r##"</defs><rect width="200" height="200" fill="url(#p6)"/></svg>"##);
    let _ = pixel(&svg, 200, 200, 1, 1);

    // 一个有一千个形状的蒙版、一个有一千个形状的裁剪，各被一千个元素引用。
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><defs><mask id="m">"#,
    );
    svg.push_str(&r#"<rect width="100" height="100" fill="white"/>"#.repeat(1000));
    svg.push_str(r#"</mask><clipPath id="c">"#);
    svg.push_str(&r#"<rect width="100" height="100"/>"#.repeat(1000));
    svg.push_str("</clipPath></defs>");
    svg.push_str(&r##"<rect width="100" height="100" fill="red" mask="url(#m)"/>"##.repeat(1000));
    svg.push_str(
        &r##"<rect width="100" height="100" fill="red" clip-path="url(#c)"/>"##.repeat(1000),
    );
    svg.push_str("</svg>");
    let drawing = Drawing::parse(&svg, None, None).unwrap();
    assert!(drawing.missing.iter().any(|m| m.contains("过多")));
    drawing.render(40, 40);

    // 有五十个模糊的滤镜被一千个元素引用。
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="50" height="50"><defs><filter id="f">"#,
    );
    svg.push_str(&r#"<feGaussianBlur stdDeviation="30"/>"#.repeat(50));
    svg.push_str("</filter></defs>");
    svg.push_str(&r##"<rect width="50" height="50" fill="red" filter="url(#f)"/>"##.repeat(1000));
    svg.push_str("</svg>");
    let _ = pixel(&svg, 50, 50, 1, 1);

    assert!(
        start.elapsed().as_secs() < 20,
        "画得太慢：{:?}",
        start.elapsed()
    );
}

#[test]
fn use_bombs_and_self_references_stay_bounded() {
    // 每一层引用上一层十次，最内层是空的：展开后有 10 亿个元素，形状数却达不到上限。
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="red"/><defs><g id="l0"/>"#,
    );
    for i in 1..=9 {
        svg.push_str(&format!(r#"<g id="l{i}">"#));
        for _ in 0..10 {
            svg.push_str(&format!(r##"<use href="#l{}"/>"##, i - 1));
        }
        svg.push_str("</g>");
    }
    svg.push_str(r##"</defs><use href="#l9"/></svg>"##);
    let start = std::time::Instant::now();
    assert_eq!(pixel(&svg, 4, 4, 1, 1), [255, 0, 0, 255]);
    assert!(start.elapsed().as_secs() < 30, "展开得太久");

    // 引用自己所在的组：不绘制，也不会多出一个向右偏移的副本。
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
            <g id="a"><rect width="2" height="4"/><use href="#a" x="2"/></g></svg>"##;
    assert_eq!((alpha(svg, 4, 4, 1, 1), alpha(svg, 4, 4, 3, 1)), (255, 0));

    // 同一张图被多次引用：只解码一次，各处共用同一份像素。
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><image id="i" width="2" height="2" href="data:image/png;base64,{png}"/><use href="#i" x="2"/></svg>"##
    );
    let drawing = Drawing::parse(&svg, None, None).unwrap();
    let images: Vec<&Arc<Pixels>> = drawing
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Image(image) => Some(&image.pixels),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 2);
    assert!(Arc::ptr_eq(images[0], images[1]));
}

#[test]
fn malformed_numbers_and_colors_do_not_panic() {
    // 含非 ASCII 字符时按字节扫描可能停在字符中间：切分字符串、按字节切十六进制数字都不能
    // 落在非字符边界上。
    assert_eq!(numbers("0 0 24 24\u{a0}"), vec![0.0, 0.0, 24.0, 24.0]);
    assert_eq!(numbers("中 1"), vec![1.0]);
    assert_eq!(numbers("1，2"), vec![1.0, 2.0]);
    assert_eq!(color("#éa"), None);
    assert_eq!(color("#中文"), None);
    // `preserveAspectRatio` 的对齐方式按前 4 个字节分成横、竖两半，第 4 个字节可能落在字符
    // 中间（`é` 占第 3、4 个字节）：认不出时居中。
    for value in ["xMié", "中文字"] {
        assert_eq!(aspect(Some(value)).align, (0.5, 0.5), "{value}");
    }
    assert_eq!(aspect(Some("xMinYMié")).align, (0.0, 0.5));
    assert_eq!(aspect(Some("xMaxYMin slice")).align, (1.0, 0.0));
    // `e` 后面没有数字时不是指数：`1em` 读出 1，与 `length` 的规则相同。
    assert_eq!(numbers("1em 2"), vec![1.0, 2.0]);
    assert_eq!(numbers("3e,4"), vec![3.0, 4.0]);
}

#[test]
fn opacity_gradients_and_what_is_missing() {
    // 整组半透明：两个重叠的方块先画在同一层上再整体半透明，重叠处不会更深。
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <g opacity="0.5"><rect width="6" height="10"/><rect x="4" width="6" height="10"/></g>
        </svg>"#;
    assert_eq!(pixel(svg, 10, 10, 5, 5)[3], pixel(svg, 10, 10, 1, 5)[3]);
    assert!((120..=135).contains(&pixel(svg, 10, 10, 5, 5)[3]));

    // 只有一个纯色形状的半透明不再单独分层，透明度直接乘进颜色；与分层绘制的结果至多差 1。
    let single = |attrs: &str| {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
                <linearGradient id="g"><stop stop-color="red"/><stop offset="1"/></linearGradient>
                <rect width="10" height="10" fill="#08f"/>
                <path d="M1 1h8v8h-8z" opacity="0.3" {attrs}/></svg>"##
        );
        let drawing = Drawing::parse(&svg, None, None).unwrap();
        let groups = drawing.items.iter().filter(|i| matches!(i, Item::Group(_)));
        (groups.count(), pixel(&svg, 10, 10, 5, 5))
    };
    let layered = pixel(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <rect width="10" height="10" fill="#08f"/>
            <g opacity="0.3"><path d="M1 1h8v8h-8z" fill="#f80c"/><rect x="20" width="1" height="1"/></g>
            </svg>"##,
        10,
        10,
        5,
        5,
    );
    let (groups, folded) = single(r##"fill="#f80c""##);
    assert_eq!(groups, 0);
    assert!(
        folded.iter().zip(layered).all(|(a, b)| a.abs_diff(b) <= 1),
        "{folded:?} {layered:?}"
    );
    let (groups, stroked) = single(r##"fill="none" stroke="#f80c" stroke-width="20""##);
    assert_eq!(groups, 0);
    assert_eq!(stroked, folded);
    // 填充和描边都有时二者相交处会叠两次色，渐变的颜色表由多个形状共用：仍要分层。
    assert_eq!(single(r#"fill="red" stroke="blue""#).0, 1);
    assert_eq!(single(r#"fill="url(#g)""#).0, 1);

    // 线性渐变从左红到右蓝，单位取外框比例。
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="10">
            <linearGradient id="g"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient>
            <rect width="100" height="10" fill="url(#g)"/>
        </svg>"#;
    let left = pixel(svg, 100, 10, 0, 5);
    let right = pixel(svg, 100, 10, 99, 5);
    let middle = pixel(svg, 100, 10, 50, 5);
    assert!(left[0] > 240 && left[2] < 15, "{left:?}");
    assert!(right[2] > 240 && right[0] < 15, "{right:?}");
    assert!((110..=145).contains(&middle[0]), "{middle:?}");

    // 径向渐变：中心白，边上黑。
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20">
            <radialGradient id="g"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#000"/></radialGradient>
            <rect width="20" height="20" fill="url(#g)"/>
        </svg>"##;
    assert!(pixel(svg, 20, 20, 10, 10)[0] > 230);
    assert!(pixel(svg, 20, 20, 0, 10)[0] < 30);

    // 没有字形时的文字、少见的滤镜无法绘制，需记录到 `missing`。
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <filter id="f"><feTurbulence/></filter>
            <text>hi</text><rect width="1" height="1" filter="url(#f)"/>
        </svg>"#;
    assert_eq!(
        Drawing::parse(svg, None, None).unwrap().missing,
        vec!["文字", "部分滤镜效果"]
    );

    // 根元素不是 `<svg>`、XML 有语法错误：返回原因。
    assert!(
        Drawing::parse("<html/>", None, None)
            .unwrap_err()
            .contains("不是 SVG 文件")
    );
    assert!(
        Drawing::parse("<svg", None, None)
            .unwrap_err()
            .contains("XML")
    );
    // 没写大小时用 viewBox 的；都没有时取默认的 300 × 150。
    let picture = load(r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#, None, None).unwrap();
    assert_eq!(
        (picture.width, picture.height, picture.format),
        (300, 150, "SVG")
    );
}

/// 测试用的字形提供者：每个字符是一个宽 0.5 em（粗体 0.6 em）、从基线向上高 0.7 em 的方块。
///
/// 使排版测试不依赖系统字体。
struct BoxGlyphs;

impl Glyphs for BoxGlyphs {
    fn glyph(&self, _: &[String], weight: u16, _: bool, c: char) -> Option<Glyph> {
        let p = |x: f32, y: f32| zeno::Point::new(x, y);
        let w = if weight >= 600 { 0.6 } else { 0.5 };
        let outline = if c == ' ' {
            Vec::new()
        } else {
            vec![
                Command::MoveTo(p(0.0, -0.7)),
                Command::LineTo(p(w, -0.7)),
                Command::LineTo(p(w, 0.0)),
                Command::LineTo(p(0.0, 0.0)),
                Command::Close,
            ]
        };
        Some(Glyph {
            outline: outline.into(),
            advance: w,
        })
    }

    fn metrics(&self, _: &[String], _: u16, _: bool) -> FontMetrics {
        FontMetrics {
            ascent: 0.8,
            descent: 0.2,
            x_height: 0.5,
        }
    }
}

fn alpha(svg: &str, w: u32, h: u32, x: u32, y: u32) -> u8 {
    pixel(svg, w, h, x, y)[3]
}

#[test]
fn images_inline_and_beside_the_file() {
    // 1×1 的红色 PNG，以 base64 内嵌。
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10">
            <image width="10" height="10" xlink:href="data:image/png;base64,{png}" style="image-rendering:pixelated"/></svg>"#
    );
    assert_eq!(pixel(&svg, 10, 10, 5, 5), [255, 0, 0, 255]);
    // 同目录的文件：相对路径从 SVG 所在的目录查找；找不到的记入 `missing`。
    let dir = std::env::temp_dir().join(format!("winc-preview-svg-image-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("dot.png"),
        crate::svg::syntax::base64(png).unwrap(),
    )
    .unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><image href="dot.png" width="10" height="10"/><image href="nope.png"/></svg>"#;
    let drawing = Drawing::parse(svg, Some(&dir), None).unwrap();
    assert_eq!(drawing.render(10, 10).rgba[..4], [255, 0, 0, 255]);
    assert_eq!(drawing.missing, ["无法找到的图片"]);
    let absolute = format!(
        r#"<svg width="10" height="10"><image href="{}" width="10" height="10"/></svg>"#,
        dir.join("dot.png").display()
    );
    assert_eq!(pixel(&absolute, 10, 10, 5, 5), [255, 0, 0, 255]);
    let icon = Drawing::parse_icon(&absolute).unwrap().render(10, 10);
    assert!(icon.rgba.iter().all(|pixel| *pixel == 0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 测量 2560×1600 的画布上 5000 个纯色路径的绘制耗时（毫秒），各自写了 `opacity` 与
/// 不透明时各测一遍。
///
/// 运行 `cargo test --release -p winc-preview --lib svg_translucent -- --ignored --nocapture`
/// 打印耗时。
#[test]
#[ignore = "测量耗时，手动运行"]
fn svg_translucent_paths_timing() {
    for opacity in ["0.8", "1"] {
        let mut svg =
            String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="2560" height="1600">"#);
        for i in 0..5000 {
            let (x, y) = ((i * 37) % 2500, (i * 53) % 1550);
            svg.push_str(&format!(
                r#"<path d="M{x} {y}h30v30h-30z" fill="red" opacity="{opacity}"/>"#
            ));
        }
        svg.push_str("</svg>");
        let drawing = Drawing::parse(&svg, None, None).unwrap();
        let start = std::time::Instant::now();
        let pixels = drawing.render(2560, 1600);
        eprintln!("opacity {opacity}: {:?}", start.elapsed());
        assert_eq!(pixels.rgba.len(), 2560 * 1600 * 4);
    }
}

#[test]
fn embedded_images_share_one_memory_budget() {
    // 画布 2560 × 2560 的 GIF：解码后约 26 MB。各张的帧位置不同，内容不同、不共用缓存；前 15 张
    // 合计不超过上限，之后的不再解码。
    let gif = |left: u16| {
        let mut bytes = Vec::new();
        let palette = [0, 0, 0, 255, 255, 255];
        let mut encoder = gif::Encoder::new(&mut bytes, 2560, 2560, &palette).unwrap();
        let mut frame = gif::Frame::default();
        (frame.left, frame.width, frame.height) = (left, 1, 1);
        frame.buffer = std::borrow::Cow::Owned(vec![1]);
        encoder.write_frame(&frame).unwrap();
        drop(encoder);
        bytes
    };
    let images: String = (0..20)
        .map(|i| {
            let data: String = gif(i).iter().map(|b| format!("%{b:02X}")).collect();
            format!(r#"<image href="data:image/gif,{data}" width="10" height="10"/>"#)
        })
        .collect();
    let svg =
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{images}</svg>"#);
    let drawing = Drawing::parse(&svg, None, None).unwrap();
    assert!(
        drawing.missing.iter().any(|m| m.contains("内嵌图片")),
        "{:?}",
        drawing.missing
    );
}

#[test]
fn css_filter_functions_count_toward_the_filter_budget() {
    // 一个元素上写数千个滤镜函数：与 `<filter>` 的原语一样计入上限，超出时整个滤镜不生效。
    let functions = "blur(1px) ".repeat(1000);
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
        <rect width="10" height="10" style="filter: {functions}"/></svg>"#
    );
    let drawing = Drawing::parse(&svg, None, None).unwrap();
    assert!(
        drawing.missing.iter().any(|m| m.contains("过多")),
        "{:?}",
        drawing.missing
    );
}

#[test]
fn too_many_dashes_stroke_solid() {
    // 300 条重合的子路径，每条长 8000 像素，按 1 像素一段画虚线约 120 万段，超过上限，按实线
    // 描边：本该是空隙的第 1 列也画上了。逐段生成轮廓时这一张图要画数十秒。
    let lines = "M0 5 H8000 ".repeat(300);
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="10">
        <path d="{lines}" stroke="black" fill="none" stroke-width="2"
            stroke-dasharray="1"/></svg>"#
    );
    assert_eq!(pixel(&svg, 100, 10, 1, 5)[3], 255);
    // 段数没有超过上限：正常绘制虚线，空隙处透明。
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="10">
        <path d="M0 5 H100" stroke="black" stroke-width="4" stroke-dasharray="10"/></svg>"#;
    assert_eq!(pixel(svg, 100, 10, 15, 5)[3], 0);
}

/// 按区域绘制的结果与绘制整张图后裁剪出的同一部分相同（形状、渐变、裁剪和图案；滤镜除外，
/// 见 [`Drawing::render_region`]）。
#[test]
fn a_rendered_region_equals_the_same_part_of_the_whole() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 30">
<defs>
<linearGradient id="g"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient>
<pattern id="p" width="4" height="4" patternUnits="userSpaceOnUse"><rect width="2" height="2" fill="#0a0"/></pattern>
<clipPath id="c"><circle cx="20" cy="15" r="12"/></clipPath>
</defs>
<rect width="40" height="30" fill="url(#g)"/>
<g clip-path="url(#c)" opacity="0.8"><rect width="40" height="30" fill="url(#p)"/></g>
<path d="M2 28L38 2" stroke="#fc0" stroke-width="1.5"/>
<path d="M30 29L34 20L38 29" fill="none" stroke="#08f" stroke-width="2" stroke-miterlimit="10"/>
<g opacity="0.5"><path d="M4 6H12" stroke="#000" stroke-width="2" stroke-linecap="square"/></g>
</svg>"##;
    let drawing = Drawing::parse(svg, None, None).unwrap();
    let size = (160, 120);
    let whole = drawing.render(size.0, size.1);
    // 后两个区域只含尖角和方形线帽伸出路径外框的部分。
    let regions = [
        [0, 0, 160, 120],
        [37, 21, 64, 48],
        [150, 110, 10, 10],
        [120, 70, 30, 6],
        [50, 18, 3, 12],
    ];
    for region in regions {
        let [x, y, w, h] = region;
        let part = drawing.render_region(size, region);
        assert_eq!((part.width, part.height), (w, h));
        for row in 0..h {
            let at = (((y + row) * size.0 + x) * 4) as usize;
            let line = (row * w * 4) as usize;
            let len = (w * 4) as usize;
            assert_eq!(
                part.rgba[line..line + len],
                whole.rgba[at..at + len],
                "区域 {region:?} 的第 {row} 行"
            );
        }
    }
}

#[test]
fn unparsable_paints_keep_the_attribute_and_light_dark_takes_the_light_color() {
    let pixel = |shape: &str| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{shape}</svg>"#
        );
        let drawing = Drawing::parse(&svg, None, None).unwrap();
        let rgba = drawing.render(10, 10).rgba;
        let at = (5 * 10 + 5) * 4;
        [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
    };
    let rect = |more: &str| format!(r#"<rect width="10" height="10" {more}/>"#);
    // `style` 中的值无法解析：属性给出的颜色仍然有效。
    assert_eq!(
        pixel(&rect(r##"fill="#ff0000" style="fill: nonsense(1, 2)""##)),
        [255, 0, 0, 255]
    );
    // `light-dark()` 取第一项，其中可以再有函数和 `var()` 的回退值。
    let style = "fill: light-dark(rgb(0, 255, 0), rgb(0, 0, 255))";
    assert_eq!(
        pixel(&rect(&format!(r##"fill="#ff0000" style="{style}""##))),
        [0, 255, 0, 255]
    );
    let style = "fill: light-dark(var(--paper, #0000ff), #000)";
    assert_eq!(
        pixel(&rect(&format!(r#"style="{style}""#))),
        [0, 0, 255, 255]
    );
    // 描边同样：无法解析时保留属性的值，不变成没有描边。
    let line =
        r##"<path d="M0 5H10" stroke="#ff0000" stroke-width="4" style="stroke: nonsense()"/>"##;
    assert_eq!(pixel(line), [255, 0, 0, 255]);
}
