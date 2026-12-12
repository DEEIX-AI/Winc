//! PDF 预览的渲染次序：渲染线程从排队的请求中取出哪一个。

use super::*;

fn request(page: usize, width: u32, thumb: bool) -> Request {
    Request {
        page,
        width,
        height: width,
        thumb,
        dark: None,
    }
}

fn pages(pending: &VecDeque<Request>) -> Vec<usize> {
    pending.iter().map(|r| r.page).collect()
}

/// 每次取出次序最小的请求，与到达的先后无关；已不需要的请求和重复的请求一并移除。
#[test]
fn the_nearest_page_renders_first() {
    let mut pending: VecDeque<Request> = [
        request(0, 800, false),
        request(5, 800, false),
        request(3, 800, false),
        request(9, 800, false),
        request(5, 800, false),
    ]
    .into();
    let wanted = HashMap::from([((5, 800), 0), ((3, 800), 1), ((0, 800), 2)]);
    let next = take_next(&mut pending, &wanted).unwrap();
    assert_eq!((next.page, next.width), (5, 800));
    assert_eq!(pages(&pending), [0, 3]);
    assert_eq!(take_next(&mut pending, &wanted).unwrap().page, 3);
    assert_eq!(take_next(&mut pending, &wanted).unwrap().page, 0);
    assert!(take_next(&mut pending, &wanted).is_none());
}
