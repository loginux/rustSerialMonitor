//! 小型 Win32 字符串与日志工具。

use windows::core::PCWSTR;

/// UTF-8 → UTF-16（含结尾 NUL），用于 Win32 W API。
pub fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 把 `src` 复制进固定长度的 UTF-16 缓冲区：
/// - 保留最后一个 u16 放 NUL；
/// - 不截断代理对（emoji 等）；
/// - 超长时静默截断。
pub fn copy_utf16(dst: &mut [u16], src: &str) {
    dst.fill(0);
    let Some(max) = dst.len().checked_sub(1) else {
        return;
    };

    let mut used = 0;
    for ch in src.chars() {
        let mut tmp = [0u16; 2];
        let encoded = ch.encode_utf16(&mut tmp);
        if used + encoded.len() > max {
            break;
        }
        dst[used..used + encoded.len()].copy_from_slice(encoded);
        used += encoded.len();
    }
}

/// 只在调试器里输出，不写文件、不弹窗。
pub fn debug_log(msg: &str) {
    let wide = to_wide_nul(msg);
    unsafe {
        windows::Win32::System::Diagnostics::Debug::OutputDebugStringW(PCWSTR(wide.as_ptr()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_roundtrip() {
        let text = "串口 COM3 😀";
        let wide = to_wide_nul(text);
        assert_eq!(wide.last(), Some(&0));
        assert_eq!(String::from_utf16(&wide[..wide.len() - 1]).unwrap(), text);
    }

    #[test]
    fn copy_truncates_ascii() {
        let mut buf = [0u16; 8];
        copy_utf16(&mut buf, "abcdefghij");
        assert_eq!(String::from_utf16(&buf[..7]).unwrap(), "abcdefg");
        assert_eq!(buf[7], 0);
    }

    #[test]
    fn copy_does_not_split_surrogate_pair() {
        let mut buf = [0u16; 4]; // 最多 3 个 code units
        copy_utf16(&mut buf, "ab😀");
        assert_eq!(&buf, &['a' as u16, 'b' as u16, 0, 0]);
    }

    #[test]
    fn copy_fits_exactly() {
        let mut buf = [0u16; 3];
        copy_utf16(&mut buf, "ab");
        assert_eq!(&buf, &['a' as u16, 'b' as u16, 0]);
    }

    #[test]
    fn copy_empty_buffer_is_noop() {
        let mut buf: [u16; 0] = [];
        copy_utf16(&mut buf, "abc");
    }
}
