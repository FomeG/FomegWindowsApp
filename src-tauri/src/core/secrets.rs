// Nhận ra mật khẩu / khoá / token trong biến môi trường và dòng lệnh, để che trước khi đưa cho trợ lý AI hoặc MCP (và che
// trên giao diện). Nhận theo tên và hình dạng nên không thể bắt hết: nghi ngờ thì che. Đường dẫn chương trình và tên script
// vẫn đọc được vì trợ lý cần chúng để giải thích tiến trình.

pub const HIDDEN: &str = "[đã ẩn]";
/// Dấu dùng trong lúc xử lý: không có khoảng trắng nên không bị tách hay che lần nữa khi xét dòng lệnh lồng nhau.
const MARK: &str = "\u{1}";

/// Có trong tên biến môi trường (đã bỏ dấu "_") thì giá trị có thể là bí mật.
const IN_NAME: &[&str] = &["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "PASSPHRASE", "PWD", "CREDENTIAL", "AUTH", "PRIVATE", "CONNECTIONSTRING", "CONNSTR", "COOKIE", "SESSION"];
/// Như trên nhưng phải là trọn một từ giữa các dấu "_" (PAT không được trúng PATH, PASS không trúng COMPASS).
const NAME_WORDS: &[&str] = &["PASS", "PAT", "CRED", "CREDS", "DSN", "WEBHOOK", "SAS", "JWT"];

/// Có trong tên tham số / header / trường của một dòng lệnh.
const IN_OPTION: &[&str] = &["password", "passwd", "passphrase", "requirepass", "pwd", "secret", "token", "apikey", "accesskey", "privatekey", "accountkey", "sharedaccess", "credential", "cookie"];
const OPTION_WORDS: &[&str] = &["pass", "passin", "passout", "pat", "jwt", "sas", "sig", "creds"];

/// Tiền tố của các loại token thường gặp và độ dài tối thiểu (tránh trúng tên tệp ngắn).
const PREFIXES: &[(&str, usize)] = &[
    ("sk-", 17), ("sk_live_", 17), ("rk_live_", 17), ("whsec_", 17), ("ghp_", 17), ("gho_", 17), ("ghs_", 17), ("ghu_", 17), ("ghr_", 17), ("github_pat_", 17),
    ("glpat-", 17), ("xoxb-", 17), ("xoxp-", 17), ("xoxa-", 17), ("xoxr-", 17), ("xapp-", 17), ("AKIA", 17), ("ASIA", 17), ("AIza", 30), ("ya29.", 17), ("eyJ", 17),
    ("hf_", 30), ("npm_", 30), ("SG.", 30), ("dop_v1_", 17),
];

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}
fn joined(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Tên biến môi trường gợi ý một bí mật (OPENAI_API_KEY, DB_PASS, SENTRY_DSN…).
pub fn secret_name(name: &str) -> bool {
    let up = name.to_uppercase();
    let all = joined(&up);
    IN_NAME.iter().any(|h| all.contains(h)) || words(&up).any(|w| NAME_WORDS.contains(&w))
}

/// Giá trị có hình dạng chứa bí mật: https://user:pass@máy, chuỗi kết nối có Password=, token có tiền tố quen.
pub fn secret_value(value: &str) -> bool {
    mask_inside(value) != value
}

/// Tên tham số / header / trường mà phần sau nó là bí mật (`--db-password`, `Authorization`, `x-api-key`).
fn secret_option(name: &str) -> bool {
    let low = name.to_lowercase();
    if words(&low).next() == Some("no") {
        return false;
    }
    let all = joined(&low);
    if ["maxtoken", "numtoken", "tokeniz"].iter().any(|x| all.contains(x)) {
        return false;
    }
    IN_OPTION.iter().any(|h| all.contains(h)) || words(&low).any(|w| OPTION_WORDS.contains(&w) || (w.starts_with("auth") && (!w.starts_with("author") || w.starts_with("authori"))))
}

/// Che bí mật trong một dòng lệnh. Tách tham số như Windows (dấu ngoặc kép), phần không phải bí mật giữ nguyên từng ký tự.
pub fn redact(cmd: &str) -> String {
    redact_args(cmd, 0).replace(MARK, HIDDEN)
}

#[derive(PartialEq)]
enum Next {
    Plain,
    /// tham số kế tiếp là bí mật
    Secret,
    /// sau "Bearer" / "Basic"
    Scheme,
    /// tham số kế tiếp là tên:mật_khẩu
    UserPass,
}

fn redact_args(cmd: &str, depth: u8) -> String {
    let mut out = String::with_capacity(cmd.len());
    let mut next = Next::Plain;
    let mut mysql = false;
    let (args, tail) = split_args(cmd);
    for (i, (gap, raw)) in args.into_iter().enumerate() {
        out.push_str(gap);
        let bare = raw.replace("\\\"", "").replace('"', "");
        let bare = bare.trim_matches('\'');
        let first = i == 0 && depth == 0;
        if first {
            let low = bare.to_lowercase();
            mysql = low.rsplit(['\\', '/']).next().is_some_and(|f| f.starts_with("mysql") || f.starts_with("mariadb"));
        }
        let was = std::mem::replace(&mut next, Next::Plain);
        let hide = match was {
            Next::Secret => !bare.starts_with("--"),
            Next::Scheme => !bare.starts_with('-'),
            _ => false,
        };
        if hide {
            if ["bearer", "basic", "digest"].contains(&bare.to_lowercase().as_str()) {
                out.push_str(raw);
                next = Next::Scheme;
            } else {
                out.push_str(MARK);
            }
            continue;
        }
        if was == Next::UserPass {
            if let Some(user) = user_pass(bare) {
                out.push_str(user);
                out.push_str(MARK);
                continue;
            }
        }
        if let Some((dash, name, sep)) = option(bare).filter(|_| !first) {
            let secret = secret_option(name);
            let user = dash && ["u", "user", "proxy-user"].contains(&name.to_lowercase().as_str());
            match sep {
                Some(at) if secret && !bare[at + 1..].trim().is_empty() => {
                    out.push_str(&bare[..=at]);
                    out.push_str(MARK);
                    continue;
                }
                Some(at) if user && user_pass(&bare[at + 1..]).is_some() => {
                    out.push_str(&bare[..=at]);
                    out.push_str(user_pass(&bare[at + 1..]).unwrap_or_default());
                    out.push_str(MARK);
                    continue;
                }
                None if dash && mysql && bare.starts_with("-p") && !bare.starts_with("--") && bare.len() > 2 => {
                    out.push_str("-p");
                    out.push_str(MARK);
                    continue;
                }
                None if user => next = Next::UserPass,
                _ if secret && (dash || sep.is_some()) => next = Next::Secret,
                None if ["password", "passwd", "token", "secret", "apikey", "bearer"].contains(&name.to_lowercase().as_str()) => next = Next::Secret,
                _ => {}
            }
        }
        // tham số có dấu cách có thể là cả một dòng lệnh khác (cmd /c "…", powershell -Command "…")
        let mut inner = mask_inside(bare);
        if depth < 2 && bare.contains(char::is_whitespace) {
            inner = redact_args(&inner, depth + 1);
        }
        out.push_str(if inner == bare { raw } else { &inner });
    }
    out.push_str(tail);
    out
}

/// "tên:mật_khẩu" -> "tên:"; đường dẫn C:\… và địa chỉ http://… thì không phải.
fn user_pass(s: &str) -> Option<&str> {
    let at = s.find(':')?;
    let rest = &s[at + 1..];
    (at > 1 && !rest.is_empty() && !rest.starts_with(['/', '\\'])).then(|| &s[..=at])
}

/// ([(khoảng trắng phía trước, tham số nguyên văn)], khoảng trắng cuối)
fn split_args(s: &str) -> (Vec<(&str, &str)>, &str) {
    let mut v = Vec::new();
    let (mut gap, mut start) = (0, None::<usize>);
    let (mut quoted, mut slashes) = (false, 0usize);
    for (i, c) in s.char_indices() {
        if c.is_whitespace() && !quoted {
            if let Some(a) = start.take() {
                v.push((&s[gap..a], &s[a..i]));
                gap = i;
            }
        } else {
            start.get_or_insert(i);
            if c == '"' && slashes.is_multiple_of(2) {
                quoted = !quoted;
            }
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
    }
    match start {
        Some(a) => {
            v.push((&s[gap..a], &s[a..]));
            (v, "")
        }
        None => (v, &s[gap..]),
    }
}

/// `--tên`, `/tên`, `--tên=…`, `Tên:…`, `tên` -> (có gạch đầu, tên, vị trí dấu = hoặc :). Ổ đĩa C: và đường dẫn thì không.
fn option(bare: &str) -> Option<(bool, &str, Option<usize>)> {
    let body = bare.trim_start_matches(['-', '/']);
    let from = bare.len() - body.len();
    let len = body.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))).unwrap_or(body.len());
    let sep = body[len..].chars().next();
    let ok = len > 0 && len <= 40 && matches!(sep, None | Some('=' | ':')) && !(len == 1 && sep == Some(':') && from == 0);
    ok.then(|| (from > 0, &body[..len], sep.map(|_| from + len)))
}

/// Che phần bí mật nằm bên trong một chuỗi: tên:mật_khẩu@ trong địa chỉ, trường Password= / ?access_token=, token quen mặt.
fn mask_inside(s: &str) -> String {
    mask_tokens(&mask_fields(&mask_urls(s)))
}

fn mask_urls(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find("://") {
        let (head, after) = rest.split_at(p + 3);
        out.push_str(head);
        let end = after.find(|c: char| matches!(c, '/' | '?' | '#' | '"' | '\'') || c.is_whitespace()).unwrap_or(after.len());
        rest = match after[..end].rfind('@') {
            Some(at) if &after[..at] != "git" => {
                out.push_str(MARK);
                &after[at..]
            }
            _ => after,
        };
    }
    out.push_str(rest);
    out
}

fn mask_fields(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut done = 0;
    for (i, c) in s.char_indices().filter(|(_, c)| matches!(c, '=' | ':')) {
        if i < done {
            continue;
        }
        let name_at = s[done..i].rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))).map(|p| done + p);
        let before = name_at.and_then(|p| s[p..].chars().next());
        let name = &s[name_at.map_or(done, |p| p + before.map_or(0, char::len_utf8))..i];
        let query = matches!(before, Some('?' | '&'));
        let json = matches!(before, Some('{' | ','));
        let field = match c {
            '=' => done == 0 && before.is_none() || query || json || before.is_some_and(|b| matches!(b, ';' | '"' | '\'') || b.is_whitespace()),
            _ => json,
        };
        if name.is_empty() || !field || !(secret_option(name) || (query && name.eq_ignore_ascii_case("key"))) {
            continue;
        }
        let value = &s[i + 1..];
        let end = value.find(|c: char| matches!(c, '"' | '\'') || (query && matches!(c, '&' | '#')) || (json && matches!(c, ',' | '}')) || (!query && !json && c == ';')).unwrap_or(value.len());
        if value[..end].trim().is_empty() {
            continue;
        }
        out.push_str(&s[done..=i]);
        out.push_str(MARK);
        done = i + 1 + end;
    }
    out.push_str(&s[done..]);
    out
}

fn mask_tokens(s: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        let len = rest.find(|c| !word(c)).unwrap_or(rest.len());
        if len == 0 {
            let n = rest.find(word).unwrap_or(rest.len());
            out.push_str(&rest[..n]);
            rest = &rest[n..];
            continue;
        }
        let w = &rest[..len];
        out.push_str(if PREFIXES.iter().any(|(p, min)| w.starts_with(p) && w.len() >= *min) { MARK } else { w });
        rest = &rest[len..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines_hide_secrets() {
        for (cmd, want) in [
            ("app.exe --password=hunter2 --port 80", "app.exe --password=[đã ẩn] --port 80"),
            ("cli --token abc123 run", "cli --token [đã ẩn] run"),
            ("x --password \"two words\" y", "x --password [đã ẩn] y"),
            ("x --password= abc y", "x --password= [đã ẩn] y"),
            ("x --passphrase abc", "x --passphrase [đã ẩn]"),
            ("redis --requirepass abc --port 1", "redis --requirepass [đã ẩn] --port 1"),
            ("openssl rsa -passin pass:abc -in a.pem", "openssl rsa -passin [đã ẩn] -in a.pem"),
            ("x -pass pass:abc", "x -pass [đã ẩn]"),
            ("curl --header \"Authorization: Bearer abc\" https://a.b", "curl --header Authorization:[đã ẩn] https://a.b"),
            ("curl -H \"X-Api-Key: abc\" https://a.b", "curl -H X-Api-Key:[đã ẩn] https://a.b"),
            ("curl -H Authorization: Bearer abc -v", "curl -H Authorization: Bearer [đã ẩn] -v"),
            ("curl -u me:abc https://a.b", "curl -u me:[đã ẩn] https://a.b"),
            ("curl --user=me:abc https://a.b", "curl --user=me:[đã ẩn] https://a.b"),
            ("git clone https://me:pw@host/x", "git clone https://[đã ẩn]@host/x"),
            ("git clone https://me:p@X@host/x", "git clone https://[đã ẩn]@host/x"),
            ("git clone https://TOKEN@github.com/a", "git clone https://[đã ẩn]@github.com/a"),
            ("x https://a.b/?q=1&access_token=abc&r=2", "x https://a.b/?q=1&access_token=[đã ẩn]&r=2"),
            ("x \"Server=a;User Id=sa;Password=ab c;Timeout=3\"", "x Server=a;User Id=sa;Password=[đã ẩn];Timeout=3"),
            ("\"C:\\Program Files\\MySQL\\mysql.exe\" -uroot -pabc db", "\"C:\\Program Files\\MySQL\\mysql.exe\" -uroot -p[đã ẩn] db"),
            ("cmd /c \"app --token abc --port 80\"", "cmd /c app --token [đã ẩn] --port 80"),
            ("x sk-abcdefghijklmnopqrstu", "x [đã ẩn]"),
            ("x github_pat_11AAAAAAAAAA_bbbbbbbb glpat-abcdefghijklmnop", "x [đã ẩn] [đã ẩn]"),
        ] {
            assert_eq!(redact(cmd), want, "{cmd}");
        }
    }

    #[test]
    fn harmless_command_lines_stay_as_they_are() {
        for cmd in [
            "node server.js",
            "\"C:\\Program Files\\Authy Desktop\\Authy Desktop.exe\" --hidden",
            "C:\\Program Files\\Authy Desktop\\Authy Desktop.exe",
            "python -u C:\\work\\main.py --max-tokens 4096",
            "git commit --author \"A B <a@b.c>\"",
            "git clone ssh://git@github.com/a/b",
            "svchost.exe -k LocalServiceNetworkRestricted -p -s Dhcp",
            "msedge.exe --type=renderer --lang=vi --no-auth --port 80",
            "\"C:\\a b\\x.exe\"  /c:\"D:\\dữ liệu\\cấu hình.json\"  ",
            "app --path=C:\\tokens\\x --url=http://localhost:1420/a?b=c",
            "",
        ] {
            assert_eq!(redact(cmd), cmd);
        }
    }

    #[test]
    fn environment_names_and_values() {
        for n in ["OPENAI_API_KEY", "AZURE_STORAGE_CONNECTION_STRING", "DB_PASS", "GITHUB_PAT", "GPG_PASSPHRASE", "SENTRY_DSN", "SLACK_WEBHOOK_URL", "JWT", "CONN_STR"] {
            assert!(secret_name(n), "{n}");
        }
        for n in ["PATH", "JAVA_HOME", "COMPASS_DIR", "PATHEXT", "GEODE_SDK", "PASSENGER"] {
            assert!(!secret_name(n), "{n}");
        }
        for v in ["postgres://u:p@h/db", "http://u:p@proxy:8080", "Server=a;Pwd=b", "DefaultEndpointsProtocol=https;AccountName=a;AccountKey=abc==;", "https://x.blob/?sv=1&sig=abc", "ghp_abcdefghijklmnopqrst"] {
            assert!(secret_value(v), "{v}");
        }
        for v in ["C:\\Program Files\\Git", "http://proxy:8080", "https://pypi.org/simple", "8", "Intel64 Family 6"] {
            assert!(!secret_value(v), "{v}");
        }
    }
}
