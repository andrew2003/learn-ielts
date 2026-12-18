//! Where in a JSON text each value starts, by path (`exercises[3].accepted[0]`), so a problem
//! can name a line. The text is already known to be valid JSON when this runs.

use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct LineMap {
    lines: HashMap<String, usize>,
}

impl LineMap {
    /// The line of every object key and array element. The root is line 1.
    pub fn new(text: &str) -> Self {
        let mut scanner = Scanner {
            bytes: text.as_bytes(),
            pos: 0,
            line: 1,
            lines: HashMap::new(),
        };
        scanner.skip_space();
        scanner.value(String::new(), 1);
        Self {
            lines: scanner.lines,
        }
    }

    /// The line of the path, or of its nearest parent that exists, or 1.
    pub fn line(&self, path: &str) -> usize {
        let mut path = path;
        loop {
            if path.is_empty() {
                return 1;
            }
            if let Some(line) = self.lines.get(path) {
                return *line;
            }
            match path.rfind(['.', '[']) {
                Some(cut) => path = &path[..cut],
                None => return 1,
            }
        }
    }
}

struct Scanner<'a> {
    bytes: &'a [u8],
    pos: usize,
    line: usize,
    lines: HashMap<String, usize>,
}

impl Scanner<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) {
        if self.peek() == Some(b'\n') {
            self.line += 1;
        }
        self.pos += 1;
    }

    fn skip_space(&mut self) {
        while self
            .peek()
            .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
        {
            self.bump();
        }
    }

    fn string(&mut self) -> Vec<u8> {
        let start = self.pos;
        self.bump();
        while let Some(byte) = self.peek() {
            match byte {
                b'\\' => {
                    self.bump();
                    self.bump();
                }
                b'"' => {
                    self.bump();
                    break;
                }
                _ => self.bump(),
            }
        }
        self.bytes[start..self.pos.min(self.bytes.len())].to_vec()
    }

    fn value(&mut self, path: String, line: usize) {
        self.lines.insert(path.clone(), line);
        match self.peek() {
            Some(b'{') => self.object(&path),
            Some(b'[') => self.array(&path),
            Some(b'"') => {
                self.string();
            }
            _ => {
                while self.peek().is_some_and(|byte| {
                    !matches!(byte, b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n')
                }) {
                    self.bump();
                }
            }
        }
    }

    fn object(&mut self, path: &str) {
        self.bump();
        loop {
            self.skip_space();
            match self.peek() {
                Some(b'"') => {}
                Some(b',') => {
                    self.bump();
                    continue;
                }
                _ => {
                    self.bump();
                    return;
                }
            }
            let line = self.line;
            let raw = self.string();
            let key: String = serde_json::from_slice(&raw).unwrap_or_default();
            self.skip_space();
            if self.peek() == Some(b':') {
                self.bump();
            }
            self.skip_space();
            let child = if path.is_empty() {
                key
            } else {
                format!("{path}.{key}")
            };
            self.value(child, line);
        }
    }

    fn array(&mut self, path: &str) {
        self.bump();
        let mut index = 0;
        loop {
            self.skip_space();
            match self.peek() {
                Some(b',') => {
                    self.bump();
                    continue;
                }
                Some(b']') | None => {
                    self.bump();
                    return;
                }
                _ => {}
            }
            let line = self.line;
            self.value(format!("{path}[{index}]"), line);
            index += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f08_r02_lines_of_keys_and_elements_in_nested_text() {
        let text = concat!(
            "{\n",                          // 1
            "  \"a\": \"x { [ \\\" y\",\n", // 2
            "  \"b\": [\n",                 // 3
            "    1,\n",                     // 4
            "    {\"c\": \"d\",\n",         // 5
            "     \"e\": [\"f\",\n",        // 6
            "       \"g\"]},\n",            // 7
            "    [true, null]\n",           // 8
            "  ],\n",                       // 9
            "  \"k.j\": {\n",               // 10
            "    \"z\": 2.5e3\n",           // 11
            "  }\n",                        // 12
            "}\n",
        );
        let map = LineMap::new(text);
        assert_eq!(map.line(""), 1);
        assert_eq!(map.line("a"), 2);
        assert_eq!(map.line("b"), 3);
        assert_eq!(map.line("b[0]"), 4);
        assert_eq!(map.line("b[1]"), 5);
        assert_eq!(map.line("b[1].c"), 5);
        assert_eq!(map.line("b[1].e"), 6);
        assert_eq!(map.line("b[1].e[0]"), 6);
        assert_eq!(map.line("b[1].e[1]"), 7);
        assert_eq!(map.line("b[2]"), 8);
        assert_eq!(map.line("b[2][1]"), 8);
        assert_eq!(map.line("k.j"), 10);
        assert_eq!(map.line("k.j.z"), 11);
    }

    #[test]
    fn f08_r02_a_missing_path_points_to_its_nearest_parent() {
        let map = LineMap::new("{\n  \"a\": {\n    \"b\": 1\n  }\n}");
        assert_eq!(map.line("a.missing"), 2);
        assert_eq!(map.line("a.b.deeper"), 3);
        assert_eq!(map.line("nothing"), 1);
    }

    #[test]
    fn f08_r02_crlf_line_ends_count_once() {
        let map = LineMap::new("{\r\n  \"a\": 1,\r\n  \"b\": [\r\n    2\r\n  ]\r\n}\r\n");
        assert_eq!(map.line("a"), 2);
        assert_eq!(map.line("b"), 3);
        assert_eq!(map.line("b[0]"), 4);
    }
}
