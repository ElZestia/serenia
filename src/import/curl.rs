//! Turn a bash-style curl command into a request.

use crate::model::{Auth, Body, FormField, FormKind, KeyValue, Request};
use anyhow::{Result, anyhow, bail};

const IGNORED: &[&str] = &[
    "--compressed", "-L", "--location", "-s", "--silent", "-S", "--show-error", "-k", "--insecure", "-i", "-v",
    "--verbose",
];

struct Data {
    value: String,
}

fn arg(toks: &[String], i: &mut usize, flag: &str) -> Result<String> {
    let v = toks.get(*i).cloned().ok_or_else(|| anyhow!("Missing value after {flag}"))?;
    *i += 1;
    Ok(v)
}

fn parse_form(spec: &str) -> FormField {
    let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
    if let Some(path) = value.strip_prefix('@') {
        let (path, content_type) = match path.split_once(";type=") {
            Some((p, ct)) => (p, Some(ct.to_string())),
            None => (path, None),
        };
        FormField { key: key.into(), value: path.into(), kind: FormKind::File, content_type, enabled: true }
    } else {
        FormField { key: key.into(), value: value.into(), kind: FormKind::Text, content_type: None, enabled: true }
    }
}

/// `k=v&k2=v2` with no `{` or `[` at the start: sent as urlencoded fields.
fn is_urlencoded_shape(text: &str) -> bool {
    !text.starts_with(['{', '[']) && text.split('&').all(|p| p.contains('='))
}

fn pairs(text: &str) -> Vec<KeyValue> {
    text.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            KeyValue::new(k, v)
        })
        .collect()
}

/// Rewrite bash `$'...'` strings (what Chrome's "Copy as cURL (bash)" emits) as plain single-quoted strings.
fn expand_ansi_c(s: &str) -> String {
    let mut out = String::new();
    let (mut single, mut double) = (false, false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\'' if !double => { single = !single; out.push(c); }
            '"' if !single => { double = !double; out.push(c); }
            '\\' if !single => { out.push(c); if let Some(n) = it.next() { out.push(n); } }
            '$' if !single && !double && it.peek() == Some(&'\'') => {
                it.next();
                out.push('\'');
                while let Some(c) = it.next() {
                    let ch = match c {
                        '\'' => break,
                        '\\' => match it.next() {
                            Some('n') => '\n', Some('t') => '\t', Some('r') => '\r',
                            Some(e @ ('x' | 'u' | 'U')) => {
                                let max = match e { 'x' => 2, 'u' => 4, _ => 8 };
                                let mut hex = String::new();
                                while hex.len() < max && it.peek().is_some_and(|h| h.is_ascii_hexdigit()) { hex.push(it.next().unwrap()); }
                                u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('?')
                            }
                            Some(o) => o,
                            None => '\\',
                        },
                        o => o,
                    };
                    if ch == '\'' { out.push_str("'\\''"); } else { out.push(ch); }
                }
                out.push('\'');
            }
            _ => out.push(c),
        }
    }
    out
}

pub fn parse(input: &str) -> Result<Request> {
    let text = input.trim();
    let rest = text.strip_prefix("curl").filter(|r| r.is_empty() || r.starts_with(char::is_whitespace));
    let Some(rest) = rest else { bail!("Not a curl command") };
    if text.contains("^\"") {
        bail!("Only bash-style curl is supported. Use \"Copy as cURL (bash)\" instead of the Windows copy.");
    }
    let joined = expand_ansi_c(&rest.replace("\\\r\n", " ").replace("\\\n", " "));
    let mut toks = vec!["curl".to_string()];
    toks.extend(shell_words::split(&joined).map_err(|e| anyhow!("Could not read the curl command: {e}"))?);

    let mut method: Option<String> = None;
    let mut url: Option<String> = None;
    let mut headers: Vec<KeyValue> = vec![];
    let mut data: Vec<Data> = vec![];
    let mut forms: Vec<FormField> = vec![];
    let mut basic: Option<(String, String)> = None;
    let mut get = false;

    let mut i = 1;
    while i < toks.len() {
        let tok = toks[i].clone();
        i += 1;
        match tok.as_str() {
            "-X" | "--request" => method = Some(arg(&toks, &mut i, &tok)?.to_uppercase()),
            "-H" | "--header" => {
                let h = arg(&toks, &mut i, &tok)?;
                let (k, v) = h.split_once(':').ok_or_else(|| anyhow!("Invalid header: {h}"))?;
                headers.push(KeyValue::new(k.trim(), v.trim()));
            }
            "-d" | "--data" | "--data-raw" | "--data-ascii" | "--data-urlencode" => {
                data.push(Data { value: arg(&toks, &mut i, &tok)? });
            }
            "--json" => {
                data.push(Data { value: arg(&toks, &mut i, &tok)? });
                if !headers.iter().any(|h| h.key.eq_ignore_ascii_case("content-type")) {
                    headers.push(KeyValue::new("Content-Type", "application/json"));
                }
            }
            "--data-binary" => data.push(Data { value: arg(&toks, &mut i, &tok)? }),
            "-F" | "--form" => forms.push(parse_form(&arg(&toks, &mut i, &tok)?)),
            "-u" | "--user" => {
                let v = arg(&toks, &mut i, &tok)?;
                basic = Some(match v.split_once(':') {
                    Some((u, p)) => (u.into(), p.into()),
                    None => (v, String::new()),
                });
            }
            "-b" | "--cookie" => {
                let v = arg(&toks, &mut i, &tok)?;
                // Without `=` curl reads the value as a cookie file, which an import can't follow.
                if !v.contains('=') {
                    bail!("Cookie files are not supported: {tok} {v}");
                }
                headers.push(KeyValue::new("Cookie", v.trim()));
            }
            "--url" => url = Some(arg(&toks, &mut i, &tok)?),
            "-G" | "--get" => get = true,
            t if IGNORED.contains(&t) => {}
            t if t.starts_with("--") => bail!("Unsupported curl option: {t}"),
            t if t.len() > 1 && t.starts_with('-') && t[1..].chars().all(|c| "sSLkivG".contains(c)) => {
                get |= t.contains('G');
            }
            t if t.starts_with('-') => bail!("Unsupported curl option: {t}"),
            _ if url.is_none() => url = Some(tok),
            _ => bail!("Unexpected argument: {tok}"),
        }
    }

    let url = url.ok_or_else(|| anyhow!("No URL in curl command"))?;
    let mut req = Request::new("Imported request");
    req.url = url;

    let has_body = !data.is_empty() || !forms.is_empty();
    if get {
        req.method = method.unwrap_or_else(|| "GET".into());
        for d in &data {
            req.params.extend(pairs(&d.value));
        }
    } else {
        req.method = method.unwrap_or_else(|| if has_body { "POST".into() } else { "GET".into() });
        req.body = if !forms.is_empty() {
            Body::FormData { fields: forms }
        } else if let Some(first) = data.first().filter(|d| d.value.starts_with('@')) {
            Body::Binary { path: first.value[1..].to_string() }
        } else if !data.is_empty() {
            let text = data.iter().map(|d| d.value.as_str()).collect::<Vec<_>>().join("&");
            let header_type = headers.iter().find(|h| h.key.eq_ignore_ascii_case("content-type")).map(|h| h.value.clone());
            if let Some(content_type) = header_type {
                Body::Raw { content_type, text }
            } else if is_urlencoded_shape(&text) {
                Body::Urlencoded { fields: pairs(&text) }
            } else {
                let content_type = if text.starts_with(['{', '[']) { "application/json" } else { "text/plain" };
                Body::Raw { content_type: content_type.into(), text }
            }
        } else {
            Body::None
        };
    }

    if let Some((username, password)) = basic {
        req.auth = Auth::Basic { username, password };
    }
    if let Some(pos) = headers.iter().position(|h| h.key.eq_ignore_ascii_case("authorization") && h.value.starts_with("Bearer ")) {
        let token = headers.remove(pos).value["Bearer ".len()..].to_string();
        req.auth = Auth::Bearer { token };
    }
    req.headers = headers;
    crate::http::move_query_to_params(&mut req);
    Ok(req)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_ansi_c_json_and_file_bodies_and_query_params() {
        let r = parse("curl 'https://x/a?b=1&c=2' -H 'content-type: application/json' --data-raw $'{\"a\":\"it\\'s\\n\"}'").unwrap();
        assert_eq!(r.url, "https://x/a");
        assert_eq!(r.params, [KeyValue::new("b", "1"), KeyValue::new("c", "2")]);
        assert_eq!(r.body, Body::Raw { content_type: "application/json".into(), text: "{\"a\":\"it's\n\"}".into() });
        let j = parse("curl https://x --json '{\"a\":1}'").unwrap();
        assert_eq!(j.headers, [KeyValue::new("Content-Type", "application/json")]);
        assert_eq!(parse("curl https://x -d @f.json").unwrap().body, Body::Binary { path: "f.json".into() });
    }

    #[test]
    fn get_with_headers_continuations_and_compressed() {
        let r = parse("curl https://api.x.com/v1/items \\\n  -H 'Accept: application/json' \\\n  --compressed").unwrap();
        assert_eq!(r.method, "GET");
        assert_eq!(r.url, "https://api.x.com/v1/items");
        assert_eq!(r.headers, [KeyValue::new("Accept", "application/json")]);
    }

    #[test]
    fn cookie_flag_becomes_a_cookie_header_and_cookie_files_are_refused() {
        let r = parse("curl https://x -b 'a=1; b=2' --cookie c=3").unwrap();
        assert_eq!(r.headers, [KeyValue::new("Cookie", "a=1; b=2"), KeyValue::new("Cookie", "c=3")]);
        assert!(parse("curl https://x -b jar.txt").unwrap_err().to_string().contains("Cookie files"));
    }

    #[test]
    fn json_data_with_content_type_is_raw_post() {
        let r = parse(r#"curl -H "Content-Type: application/json" -d '{"a":1}' https://x"#).unwrap();
        assert_eq!(r.method, "POST");
        assert_eq!(r.body, Body::Raw { content_type: "application/json".into(), text: "{\"a\":1}".into() });
    }

    #[test]
    fn repeated_data_is_urlencoded_and_g_moves_it_to_params() {
        let r = parse("curl https://x -d a=1 -d b=2").unwrap();
        assert_eq!(r.method, "POST");
        assert_eq!(r.body, Body::Urlencoded { fields: vec![KeyValue::new("a", "1"), KeyValue::new("b", "2")] });

        let g = parse("curl -G -d a=1 -d b=2 https://x").unwrap();
        assert_eq!(g.method, "GET");
        assert_eq!(g.params, [KeyValue::new("a", "1"), KeyValue::new("b", "2")]);
        assert_eq!(g.body, Body::None);
    }

    #[test]
    fn bearer_header_becomes_auth_and_basic_from_u() {
        let r = parse("curl -H 'Authorization: Bearer abc' https://x").unwrap();
        assert_eq!(r.auth, Auth::Bearer { token: "abc".into() });
        assert!(r.headers.is_empty());

        let b = parse("curl -u u:p https://x").unwrap();
        assert_eq!(b.auth, Auth::Basic { username: "u".into(), password: "p".into() });
    }

    #[test]
    fn form_and_binary_bodies() {
        let f = parse("curl -F avatar=@./a.png -F caption=hi https://x").unwrap();
        assert_eq!(f.body, Body::FormData {
            fields: vec![
                FormField { key: "avatar".into(), value: "./a.png".into(), kind: FormKind::File, content_type: None, enabled: true },
                FormField { key: "caption".into(), value: "hi".into(), kind: FormKind::Text, content_type: None, enabled: true },
            ],
        });

        let b = parse("curl --data-binary @f.bin https://x").unwrap();
        assert_eq!(b.method, "POST");
        assert_eq!(b.body, Body::Binary { path: "f.bin".into() });
    }

    #[test]
    fn rejects_non_curl_and_cmd_style() {
        assert_eq!(parse("wget x").unwrap_err().to_string(), "Not a curl command");
        let cmd = parse("curl -H ^\"A: b^\" https://x").unwrap_err().to_string();
        assert!(cmd.contains("bash"), "{cmd}");
    }
}
