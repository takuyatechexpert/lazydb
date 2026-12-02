/// バイナリデータを 16 進文字列で表示する（先頭 32 byte で打ち切り）
pub(crate) fn format_binary(bytes: &[u8]) -> String {
    const MAX: usize = 32;
    let head: String = bytes
        .iter()
        .take(MAX)
        .map(|b| format!("{:02x}", b))
        .collect();
    if bytes.len() > MAX {
        format!("0x{}…({} bytes)", head, bytes.len())
    } else {
        format!("0x{}", head)
    }
}

#[cfg(test)]
mod tests {
    use super::format_binary;

    #[test]
    fn format_binary_short_returns_hex_with_prefix() {
        assert_eq!(format_binary(&[0x01, 0x02, 0x03]), "0x010203");
        assert_eq!(format_binary(&[0xde, 0xad, 0xbe, 0xef]), "0xdeadbeef");
        assert_eq!(format_binary(&[0xca, 0xfe]), "0xcafe");
    }

    #[test]
    fn format_binary_empty_returns_prefix_only() {
        assert_eq!(format_binary(&[]), "0x");
    }

    #[test]
    fn format_binary_truncates_long_bytes() {
        for (byte, length, hex) in [(0xff, 50, "ff"), (0xab, 100, "ab"), (0x10, 64, "10")] {
            let expected = format!("0x{}…({length} bytes)", hex.repeat(32));
            assert_eq!(format_binary(&vec![byte; length]), expected);
        }
    }
}
