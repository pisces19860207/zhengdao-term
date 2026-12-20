// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的公开标准：RFC 7578 multipart/form-data。
//
//! multipart/form-data 流式上传构造器：文件名/字段名安全转义，大文件按块写出，
//! 不把文件整体读入内存；`content_length` 预计算供 Content-Length 使用。

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone)]
enum PartBody {
    Bytes(Vec<u8>),
    File { path: PathBuf, len: u64 },
}

#[derive(Clone)]
struct Part {
    name: String,
    filename: Option<String>,
    content_type: Option<String>,
    body: PartBody,
}

#[derive(Clone)]
pub struct Multipart {
    boundary: String,
    parts: Vec<Part>,
    total_len: usize,
}

fn random_boundary() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let mut rnd = [0u8; 16];
    let _ = rustls::crypto::ring::default_provider().secure_random.fill(&mut rnd);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let mut s = String::from("----zdhttp");
    for b in rnd {
        s.push_str(&format!("{b:02x}"));
    }
    s.push_str(&format!("{seq:04x}"));
    s
}

/// 参数/文件名转义：去掉 CR/LF/NUL 防头注入，反斜杠与引号按 quoted-string 转义。
pub fn escape_param(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    for ch in raw.chars() {
        match ch {
            '\r' | '\n' | '\0' => out.push(' '),
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            // 非 ASCII 文件名保留 UTF-8；RFC 7578 常见做法，浏览器同样发送 UTF-8。
            c => out.push(c),
        }
    }
    out
}

impl Multipart {
    pub fn new() -> Self {
        let boundary = random_boundary();
        let total_len = boundary.len() + 6; // 结尾 "--{boundary}--\r\n"
        Self {
            boundary,
            parts: Vec::new(),
            total_len,
        }
    }

    pub fn with_boundary(boundary: &str) -> Self {
        Self {
            boundary: boundary.to_string(),
            parts: Vec::new(),
            total_len: boundary.len() + 6,
        }
    }

    pub fn boundary(&self) -> &str {
        &self.boundary
    }

    pub fn content_type(&self) -> String {
        format!("multipart/form-data; boundary={}", self.boundary)
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn content_length(&self) -> u64 {
        self.total_len as u64
    }

    fn push_part(&mut self, part: Part) {
        self.total_len += self.render_head(&part).len();
        match &part.body {
            PartBody::Bytes(b) => self.total_len += b.len(),
            PartBody::File { len, .. } => self.total_len += *len as usize,
        }
        self.total_len += 2; // trailing CRLF
        self.parts.push(part);
    }

    pub fn text(&mut self, name: &str, value: &str) -> &mut Self {
        self.push_part(Part {
            name: name.to_string(),
            filename: None,
            content_type: None,
            body: PartBody::Bytes(value.as_bytes().to_vec()),
        });
        self
    }

    pub fn bytes(&mut self, name: &str, filename: Option<&str>, content_type: Option<&str>, data: Vec<u8>) -> &mut Self {
        self.push_part(Part {
            name: name.to_string(),
            filename: filename.map(str::to_string),
            content_type: content_type.map(str::to_string),
            body: PartBody::Bytes(data),
        });
        self
    }

    /// 追加一个文件 part：只记录路径与长度，写出时按 64KiB 分块流式读取。
    pub fn file(&mut self, name: &str, filename: Option<&str>, content_type: Option<&str>, path: &std::path::Path) -> Result<&mut Self, String> {
        let meta = fs::metadata(path).map_err(|e| format!("multipart 读取文件元数据失败: {e}"))?;
        if !meta.is_file() {
            return Err("multipart 文件 part 不是普通文件".into());
        }
        let fname = filename
            .map(str::to_string)
            .or_else(|| path.file_name().and_then(|s| s.to_str()).map(str::to_string));
        self.push_part(Part {
            name: name.to_string(),
            filename: fname,
            content_type: content_type.map(str::to_string),
            body: PartBody::File { path: path.to_path_buf(), len: meta.len() },
        });
        Ok(self)
    }

    fn render_head(&self, part: &Part) -> Vec<u8> {
        let mut h = String::new();
        h.push_str("--");
        h.push_str(&self.boundary);
        h.push_str("\r\n");
        h.push_str(&format!("Content-Disposition: form-data; name=\"{}\"", escape_param(&part.name)));
        if let Some(f) = &part.filename {
            h.push_str(&format!("; filename=\"{}\"", escape_param(f)));
        }
        h.push_str("\r\n");
        if let Some(ct) = &part.content_type {
            h.push_str(&format!("Content-Type: {ct}\r\n"));
        } else if part.filename.is_some() {
            h.push_str("Content-Type: application/octet-stream\r\n");
        }
        h.push_str("\r\n");
        h.into_bytes()
    }

    pub fn write_to(&self, out: &mut dyn Write) -> io::Result<()> {
        for part in &self.parts {
            out.write_all(&self.render_head(part))?;
            match &part.body {
                PartBody::Bytes(b) => out.write_all(b)?,
                PartBody::File { path, len } => {
                    let f = File::open(path)?;
                    let mut limited = f.take(*len);
                    let copied = io::copy(&mut limited, out)?;
                    if copied != *len {
                        return Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            format!("multipart 文件在上传过程中变短（{copied}/{}）", len),
                        ));
                    }
                }
            }
            out.write_all(b"\r\n")?;
        }
        out.write_all(format!("--{}--\r\n", self.boundary).as_bytes())?;
        out.flush()
    }
}

impl Default for Multipart {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Multipart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Multipart")
            .field("boundary", &self.boundary)
            .field("parts", &self.parts.len())
            .field("total_len", &self.total_len)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn multipart_escapes_filename_and_serializes_parts() {
        let mut m = Multipart::with_boundary("BOUND");
        m.text("field", "a b&c");
        m.bytes("file", Some("a\"b\\c\r\n.txt"), Some("text/plain"), b"hello".to_vec());
        let mut buf = Vec::new();
        m.write_to(&mut buf).unwrap();
        assert_eq!(buf.len() as u64, m.content_length());
        let s = String::from_utf8(buf).unwrap();
        assert!(s.contains("Content-Disposition: form-data; name=\"field\"\r\n\r\na b&c\r\n"));
        assert!(s.contains("filename=\"a\\\"b\\\\c  .txt\""), "转义结果: {s}");
        assert!(s.contains("\r\n\r\nhello\r\n--BOUND--\r\n"));
        assert_eq!(m.content_type(), "multipart/form-data; boundary=BOUND");
    }

    #[test]
    fn multipart_large_file_streams_without_buffering() {
        let dir = std::env::temp_dir().join(format!("zdhttp_mp_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("big.bin");
        let len = 5 * 1024 * 1024 + 17;
        {
            let mut f = File::create(&path).unwrap();
            let chunk = vec![0x5Au8; 64 * 1024];
            let mut left = len;
            while left > 0 {
                let n = left.min(chunk.len());
                f.write_all(&chunk[..n]).unwrap();
                left -= n;
            }
        }
        let mut m = Multipart::with_boundary("BOUND");
        m.file("upload", Some("big.bin"), Some("application/octet-stream"), &path).unwrap();
        let expected = m.content_length();
        struct CountingSink(u64);
        impl Write for CountingSink {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.0 += buf.len() as u64;
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> { Ok(()) }
        }
        let mut sink = CountingSink(0);
        m.write_to(&mut sink).unwrap();
        assert_eq!(sink.0, expected);
        assert!(sink.0 > len as u64);
        let _ = fs::remove_dir_all(&dir);
    }
}