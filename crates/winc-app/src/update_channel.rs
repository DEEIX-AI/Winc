//! 官方安装包的更新通道。切换通道时同时切换地址和验签公钥，不修改当前版本的远端服务下载源。

use ed25519_dalek::{Signature, VerifyingKey};

/// 官方发行包的更新公钥（Stable 0.4.0、Nightly 0.4.1-nightly.4）。
/// 只为匹配的正式构建提供切换。自定义源、多镜像、测试版和公钥轮换后的构建继续沿用自身配置。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Channel {
    source: &'static str,
    key: &'static str,
}

const STABLE: Channel = Channel {
    source: "stable=https://winc.si/releases",
    key: "pDwr7YaErUmEOeCdhnTiUuSiYrbtcE2Ty0on+1b1VVA=",
};
const NIGHTLY: Channel = Channel {
    source: "nightly=https://winc.si/releases/nightly",
    key: "C+9eRFvSVtBx1CQOu+XzK678WCBsLhron9uq/wfgPwE=",
};

fn identify(source: &str, key: &str) -> Option<bool> {
    [STABLE, NIGHTLY]
        .into_iter()
        .find(|channel| channel.source == source && channel.key == key)
        .map(|channel| channel == NIGHTLY)
}

pub(crate) fn installed() -> Option<bool> {
    identify(
        option_env!("WINC_UPDATE_CHANNELS")?,
        option_env!("WINC_UPDATE_PUBLIC_KEY")?,
    )
}

pub(crate) fn alternate(nightly: bool) -> Option<Channel> {
    (installed()? != nightly).then_some(if nightly { NIGHTLY } else { STABLE })
}

impl Channel {
    pub(crate) fn feed(self, file: &str) -> String {
        let (_, base) = self.source.split_once('=').expect("通道名和地址");
        format!("{base}/{file}")
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn mac_release(self) -> Result<Option<String>, crate::web::Failure> {
        use crate::web::{Failure, fetch_https};
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x86_64"
        };
        let url = self.feed(&format!("appcast-macos-{arch}.xml"));
        let bytes = fetch_https(&url, 15, Some(1024 * 1024))?;
        let signed = signed_part(&bytes, &self.verifying_key()).ok_or(Failure::Invalid)?;
        let xml = std::str::from_utf8(signed).map_err(|_| Failure::Invalid)?;
        let doc = roxmltree::Document::parse(xml).map_err(|_| Failure::Invalid)?;
        let version = doc
            .descendants()
            .filter(|node| {
                node.has_tag_name((
                    "http://www.andymatuschak.org/xml-namespaces/sparkle",
                    "shortVersionString",
                ))
            })
            .filter_map(|node| node.text())
            .max_by(|a, b| winc_config::compare_versions(a, b))
            .ok_or(Failure::Invalid)?;
        Ok(
            winc_config::compare_versions(version, winc_version::VERSION)
                .is_gt()
                .then(|| version.to_owned()),
        )
    }

    pub(crate) fn verifying_key(self) -> VerifyingKey {
        public_key(self.key).expect("内置更新公钥")
    }
}

/// 由 base64 编码的 32 字节公钥得出 [`VerifyingKey`]。
pub(crate) fn public_key(base64: &str) -> Option<VerifyingKey> {
    let bytes: [u8; 32] = decode_base64(base64)?.try_into().ok()?;
    VerifyingKey::from_bytes(&bytes).ok()
}

/// 解码标准 base64，允许 `=` 补齐并忽略空白。
///
/// 出现其他字符时返回 `None`。
pub(crate) fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        acc = acc << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// appcast 末尾 Sparkle 格式的签名注释所签的内容。
///
/// 注释以 `<!-- sparkle-signatures:` 开头，下一行起是 `edSignature: …`、`length: …`。签名用
/// `key` 核对通过时返回开头的 `length` 个字节；没有签名或核对失败时返回 `None`。
pub(crate) fn signed_part<'a>(feed: &'a [u8], key: &VerifyingKey) -> Option<&'a [u8]> {
    const MARK: &[u8] = b"<!-- sparkle-signatures:";
    let at = feed.windows(MARK.len()).rposition(|w| w == MARK)?;
    let comment = std::str::from_utf8(&feed[at + MARK.len()..]).ok()?;
    let comment = &comment[..comment.find("-->")?];
    let field = |name: &str| {
        comment
            .lines()
            .filter_map(|line| line.trim().split_once(':'))
            .find(|(k, _)| k.trim() == name)
            .map(|(_, v)| v.trim())
    };
    let signature: [u8; 64] = decode_base64(field("edSignature")?)?.try_into().ok()?;
    let length: usize = field("length")?.parse().ok()?;
    let signed = feed.get(..length).filter(|_| length <= at)?;
    key.verify_strict(signed, &Signature::from_bytes(&signature))
        .ok()
        .map(|()| signed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_channel_preserves_disabled_automatic_checks() {
        let (mut config, problems) =
            winc_config::Config::parse(r#"{"update":{"autoCheck":false,"nightly":true}}"#);
        assert!(problems.is_empty());
        assert_eq!(config.update_nightly, Some(true));
        config.update_nightly = Some(false);
        let (saved, problems) = winc_config::Config::parse(&config.to_json());
        assert!(problems.is_empty());
        assert_eq!(saved.update_nightly, Some(false));
        assert_eq!(saved.update_auto_check, Some(false));
    }

    #[test]
    fn channel_selection_requires_a_matching_build_and_signing_key() {
        assert_eq!(identify(STABLE.source, STABLE.key), Some(false));
        assert_eq!(identify(NIGHTLY.source, NIGHTLY.key), Some(true));
        assert_eq!(identify(STABLE.source, NIGHTLY.key), None);
        assert_eq!(identify("global=https://example.org", STABLE.key), None);
        assert_ne!(STABLE.verifying_key(), NIGHTLY.verifying_key());
        assert_eq!(
            NIGHTLY.feed("updates.xml"),
            "https://winc.si/releases/nightly/updates.xml"
        );
    }
}
