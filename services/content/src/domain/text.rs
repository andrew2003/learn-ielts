//! Small text helpers.

/// `%2F` becomes `/`, `+` becomes a space. A bad escape stays as written.
pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[index], escaped) {
            (b'%', Some(byte)) => {
                out.push(byte);
                index += 2;
            }
            (b'+', _) => out.push(b' '),
            (other, _) => out.push(other),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The last path segment of a file name as the user's device sent it, without control
/// characters, at most 255 characters. Never used in a storage key or an address.
pub fn clean_file_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let cleaned: String = last.chars().filter(|c| !c.is_control()).collect();
    cleaned.trim().chars().take(255).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_escapes_and_plus_are_decoded() {
        assert_eq!(percent_decode("a%2Db_c"), "a-b_c");
        assert_eq!(percent_decode("a+b"), "a b");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
    }

    #[test]
    fn file_names_keep_only_the_last_segment() {
        assert_eq!(clean_file_name("C:\\Users\\a\\book.pdf"), "book.pdf");
        assert_eq!(clean_file_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_file_name("a\u{0}b\n.mp3"), "ab.mp3");
        assert_eq!(clean_file_name(&"x".repeat(300)).chars().count(), 255);
        assert_eq!(clean_file_name("dir/"), "");
    }
}
