// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 翻译服务（对应 C# Neo `Services/Translation/`：ITranslationService + 三个实现 +
//! TextProtector）。
//!
//! - `Index-Translate`（默认）：bilibili 官方免费公共 API，OpenAI 兼容、无需 key。
//!   走 SSE 流式，整段文本一次交给模型翻译并要求保留 Markdown 结构；只有超出
//!   上下文（400/413/504 / `finish_reason=length`）才按段落回退分块。
//! - `MyMemory`：`api.mymemory.translated.net`，免费无需 key，按段/句分块（块间
//!   延迟 1s），块间的换行原样拼回。
//! - `Google`：`translate.googleapis.com`（client=gtx），翻译后做全角标点修正
//!   （源 FixMarkdownPunctuation）。
//! - `Bing`：Microsoft Translator v3，需要 API key；无 key 直接返回未翻译
//!   （源判空即 null）。
//!
//! 占位符保护（TextProtector）只用于非 AI 接口：把 HTML 注释/标签、图片、链接、
//! 裸 URL、围栏代码块替换为占位符，翻译完成后再还原；Index-Translate 由提示词
//! 约束格式，不经占位符。

use std::collections::HashMap;

use futures::StreamExt;
use serde_json::{json, Value};

/// Index-Translate 官方免费公共 API（OpenAI 兼容，无需 key）。
const INDEX_API_BASE: &str = "https://index-translate.bilibili.com/v1";
const INDEX_MODEL: &str = "Index-Translate-35B-A3B";
/// 整段翻译的字符上限；超过才直接走分块（模型上下文约 32k token）。
const INDEX_MAX_CHARS: usize = 24_000;
/// 超上下文回退分块时的单块上限（UTF-8 字节）。
const INDEX_CHUNK_BYTES: usize = 6_000;
/// 分块总预算：必须小于前端 240s 超时，否则前端会先中止，失败归因于网络。
const INDEX_CHUNK_TOTAL: std::time::Duration = std::time::Duration::from_secs(200);
/// 分块继续对半切的最小字节数：再小仍失败说明不是长度问题。
const INDEX_MIN_SPLIT: usize = 400;

/// 翻译提供商（源：`ITranslationService` + Program.cs 按 settings 分派）。
pub enum TranslationProvider {
    Index,
    MyMemory,
    Google,
    Bing(Option<String>),
}

/// 翻译入口：`None` 表示失败，调用方据此提示「翻译失败」，不伪造失败译文。
pub async fn translate_markdown(
    http: &reqwest::Client,
    provider: &TranslationProvider,
    text: &str,
) -> Option<String> {
    let normalized = text.replace("\r\n", "\n");
    let text = normalized.trim();
    if text.is_empty() {
        return None;
    }
    match provider {
        TranslationProvider::Index => index_translate(http, text).await,
        _ => {
            let (protected, map) = protect(text);
            let translated = match provider {
                TranslationProvider::Google => google_translate(http, &protected).await,
                TranslationProvider::Bing(key) => {
                    bing_translate(http, key.as_deref(), &protected).await
                }
                _ => mymemory_translate(http, &protected, 480).await,
            }?;
            Some(restore(&translated, &map))
        }
    }
}

/// Index-Translate 整段翻译；只有超出上下文（400/413/504）或输出被截断才按段落回退分块。
async fn index_translate(http: &reqwest::Client, text: &str) -> Option<String> {
    let deadline = tokio::time::Instant::now() + INDEX_CHUNK_TOTAL;
    if text.chars().count() <= INDEX_MAX_CHARS {
        match index_request(http, text).await {
            IndexOutcome::Done(t) => return Some(t),
            IndexOutcome::Failed => return None,
            IndexOutcome::TooLong => {}
        }
    }
    // 分块失败（尤其是 504 网关超时）时继续对半切，避免原样重发同一个请求。
    let mut queue: Vec<String> = split_text(text, INDEX_CHUNK_BYTES);
    queue.reverse();
    let mut out = String::new();
    while let Some(chunk) = queue.pop() {
        let (body, tail) = split_trailing_whitespace(&chunk);
        if body.trim().is_empty() {
            out.push_str(tail);
            continue;
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return None;
        }
        let outcome = match tokio::time::timeout(remaining, index_request(http, body)).await {
            Ok(outcome) => outcome,
            Err(_) => return None,
        };
        match outcome {
            IndexOutcome::Done(t) => {
                out.push_str(t.trim_end());
                out.push_str(tail);
            }
            IndexOutcome::TooLong if chunk.len() > INDEX_MIN_SPLIT => {
                let mut pieces = split_text(&chunk, chunk.len() / 2);
                if pieces.len() <= 1 {
                    return None;
                }
                pieces.reverse();
                queue.extend(pieces);
            }
            IndexOutcome::TooLong | IndexOutcome::Failed => return None,
        }
    }
    if out.trim().is_empty() {
        None
    } else {
        Some(out)
    }
}

enum IndexOutcome {
    Done(String),
    /// 超上下文、输出被截断或网关超时，调用方应回退分块。
    TooLong,
    Failed,
}

async fn index_request(http: &reqwest::Client, text: &str) -> IndexOutcome {
    let prompt = format!(
        "请将以下 Markdown 文本完整翻译为简体中文，保留原文的 Markdown 语法与结构（标题层级、列表、表格、链接地址、图片、代码块、HTML 标签），只输出译文，不要任何解释。\n\n{text}"
    );
    let body = json!({
        "model": INDEX_MODEL,
        "messages": [{ "role": "user", "content": prompt }],
        "temperature": 0.0,
        "max_tokens": 16384,
        // 必须流式：网关对 30s 内没有完整响应的请求直接 504，非流式在译文
        // 超过一两千字符时必然超时。
        "stream": true,
        "chat_template_kwargs": { "enable_thinking": false },
    });
    let resp = match http
        .post(format!("{INDEX_API_BASE}/chat/completions"))
        .header("User-Agent", "Index-Translate-Client/1.0")
        .json(&body)
        .timeout(std::time::Duration::from_secs(120))
        .send()
        .await
    {
        Ok(r) => r,
        Err(_) => return IndexOutcome::Failed,
    };
    let status = resp.status();
    // 400/413 为上下文超限；504 是网关等不到完整响应（预填充或上游过慢）。
    // 两者都交给分块重试（块更小更快），其它失败直接返回。
    if matches!(status.as_u16(), 400 | 413 | 504) {
        return IndexOutcome::TooLong;
    }
    if !status.is_success() {
        return IndexOutcome::Failed;
    }

    let mut sse = SseTranslation::default();
    let mut stream = resp.bytes_stream();
    while let Some(item) = stream.next().await {
        let Ok(bytes) = item else {
            return IndexOutcome::Failed;
        };
        if sse.push(&bytes) == Some("length") {
            return IndexOutcome::TooLong;
        }
    }
    // 没有 stop 说明流被截断或上游报错，部分译文不能当成功结果返回。
    if sse.finish_reason.as_deref() == Some("length") {
        return IndexOutcome::TooLong;
    }
    if !sse.is_complete() {
        return IndexOutcome::Failed;
    }
    let content = strip_think(&sse.content);
    if content.is_empty() {
        IndexOutcome::Failed
    } else {
        IndexOutcome::Done(content)
    }
}

/// Index SSE 响应累积器：只取 `choices[0].delta.content`，记录 `finish_reason`。
///
/// 网络块可以切在多字节字符中间，所以按字节缓存、只消费到完整行；行尾兼容
/// LF / CRLF / 单独的 CR（SSE 允许三种换行）。
#[derive(Default)]
struct SseTranslation {
    buf: Vec<u8>,
    content: String,
    finish_reason: Option<String>,
}

impl SseTranslation {
    /// 消费一块网络字节；返回本次新出现的 `finish_reason`。
    fn push(&mut self, bytes: &[u8]) -> Option<&'static str> {
        self.buf.extend_from_slice(bytes);
        let mut new_reason = None;
        while let Some(pos) = self.buf.iter().position(|b| *b == b'\n' || *b == b'\r') {
            let line: Vec<u8> = self.buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line);
            if let Some(reason) = self.handle_line(&line) {
                self.finish_reason = Some(reason.to_string());
                new_reason = Some(reason);
            }
        }
        new_reason
    }

    /// 只有收到 `finish_reason: stop` 才算完整译文。
    fn is_complete(&self) -> bool {
        self.finish_reason.as_deref() == Some("stop")
    }

    fn handle_line(&mut self, line: &str) -> Option<&'static str> {
        let line = line.trim_end_matches(['\r', '\n']);
        let data = line.strip_prefix("data:")?.trim();
        if data.is_empty() || data == "[DONE]" {
            return None;
        }
        let value: Value = serde_json::from_str(data).ok()?;
        let choice = value
            .get("choices")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())?;
        if let Some(text) = choice
            .get("delta")
            .and_then(|d| d.get("content"))
            .and_then(|c| c.as_str())
        {
            self.content.push_str(text);
        }
        match choice.get("finish_reason").and_then(|v| v.as_str()) {
            Some("length") => Some("length"),
            Some("stop") => Some("stop"),
            _ => None,
        }
    }
}

/// 去掉 CoT 思考块：只在响应以 `<think...>` 开头时剥掉对应封装，避免正文里的
/// `</think>`（例如代码示例）导致后半段译文被截断。
fn strip_think(text: &str) -> String {
    let trimmed = text.trim_start();
    if trimmed.starts_with("<think") {
        if let Some(pos) = trimmed.find("</think") {
            if let Some(end) = trimmed[pos..].find('>') {
                return trimmed[pos + end + 1..].trim().to_string();
            }
        }
    }
    text.trim().to_string()
}

/// 文本保护占位符映射（源：TextProtector.Protect / Restore）。
pub fn protect(text: &str) -> (String, HashMap<String, String>) {
    let mut map = HashMap::new();
    let mut index = 0usize;

    // 0. 围栏代码块整块保护：代码内容不该被翻译（AI 接口另有提示词约束）。
    let mut result = protect_fenced_code(text, &mut index, &mut map);

    // 1. HTML 注释 `<!-- ... -->`（Singleline：`.*` 跨行）
    let mut next = String::new();
    let mut rest = result.as_str();
    while let Some(start) = rest.find("<!--") {
        next.push_str(&rest[..start]);
        let tail = &rest[start..];
        let end = tail.find("-->").map(|e| e + 3).unwrap_or(tail.len());
        let key = format!("ZMCOM{index:04}");
        index += 1;
        map.insert(key.clone(), tail[..end].to_string());
        next.push_str(&key);
        rest = &tail[end..];
    }
    next.push_str(rest);
    result = next;

    // 2. HTML 标签 `</?[a-zA-Z][a-zA-Z0-9]*(?:\s[^>]*)?/?>`
    let mut next = String::new();
    let mut rest = result.as_str();
    while let Some(rel) = rest.find('<') {
        let tail = &rest[rel..];
        let rest_of_tag = &tail[1..];
        let first = rest_of_tag.chars().next();
        let is_tag =
            matches!(first, Some(c) if c.is_ascii_alphabetic()) || rest_of_tag.starts_with('/');
        if is_tag {
            let mut end = 1usize;
            for (i, c) in rest_of_tag.char_indices() {
                if c == '>' {
                    end = 1 + i + 1;
                    break;
                }
            }
            let key = format!("ZMTAG{index:04}");
            index += 1;
            map.insert(key.clone(), tail[..end].to_string());
            next.push_str(&rest[..rel]);
            next.push_str(&key);
            rest = &tail[end..];
        } else {
            // 普通 `<` 不是标签：它前面的正文也要保留（`a < b` 不能丢掉 `a `）
            next.push_str(&rest[..rel]);
            next.push_str(&tail[..1]);
            rest = &tail[1..];
        }
    }
    next.push_str(rest);
    result = next;

    // 3. 图片 `![alt](url)`
    result = protect_markdown(&result, "![", "ZMIMG", &mut index, &mut map);

    // 4. 链接 `[text](url)`（非图片，前置非 !）
    result = protect_markdown(&result, "[", "ZMLNK", &mut index, &mut map);

    // 5. 裸 URL `https?://[^\s)]+`（已在 map 中的跳过——源 ContainsValue 检查）
    let mut next = String::new();
    let mut rest = result.as_str();
    while let Some((start, end)) = find_url(rest) {
        next.push_str(&rest[..start]);
        let url = &rest[start..end];
        if !map.values().any(|v| v == url) {
            let key = format!("ZMURL{index:04}");
            index += 1;
            map.insert(key.clone(), url.to_string());
            next.push_str(&key);
        } else {
            next.push_str(url);
        }
        rest = &rest[end..];
    }
    next.push_str(rest);
    result = next;

    // 6. 软换行 `  \n`（Markdown 行尾两空格换行）
    let mut next = String::new();
    let mut rest = result.as_str();
    while let Some(rel) = rest.find("  \n") {
        next.push_str(&rest[..rel]);
        let key = format!("ZMBRK{index:04}");
        index += 1;
        map.insert(key.clone(), "  \n".to_string());
        next.push_str(&key);
        rest = &rest[rel + 3..];
    }
    next.push_str(rest);
    result = next;

    (result, map)
}

/// 围栏代码块 ```` ``` ```` / `~~~` 整块替换为占位符（未闭合时保护到文末）。
fn protect_fenced_code(text: &str, index: &mut usize, map: &mut HashMap<String, String>) -> String {
    let mut out = String::new();
    let mut block = String::new();
    let mut fence: Option<(char, usize)> = None;

    for line in text.split_inclusive('\n') {
        if let Some((marker, len)) = fence {
            block.push_str(line);
            let trimmed = line.trim();
            let marker_count = trimmed.chars().take_while(|c| *c == marker).count();
            if marker_count >= len && trimmed.chars().all(|c| c == marker) {
                let key = format!("ZMCODE{index:04}");
                *index += 1;
                map.insert(key.clone(), std::mem::take(&mut block));
                out.push_str(&key);
                fence = None;
            }
            continue;
        }

        let trimmed = line.trim_start();
        let marker = trimmed.chars().next().filter(|c| *c == '`' || *c == '~');
        let Some(marker) = marker else {
            out.push_str(line);
            continue;
        };
        if !trimmed.starts_with("```") && !trimmed.starts_with("~~~") {
            out.push_str(line);
            continue;
        }
        let len = trimmed.chars().take_while(|c| *c == marker).count();
        // CommonMark：反引号围栏的信息串不能包含反引号，否则该行是行内代码，
        // 不能当作围栏起点（否则后续正文会被一直保护到文末）。
        let info = &trimmed[len..];
        if marker == '`' && info.contains('`') {
            out.push_str(line);
            continue;
        }
        fence = Some((marker, len));
        block.push_str(line);
    }

    if !block.is_empty() {
        let key = format!("ZMCODE{index:04}");
        *index += 1;
        map.insert(key.clone(), block);
        out.push_str(&key);
    }
    out
}

/// 还原占位符（源：Restore —— 逐项 Replace）。
pub fn restore(text: &str, map: &HashMap<String, String>) -> String {
    let mut result = String::from(text);
    for (key, value) in map {
        result = result.replace(key, value);
    }
    result
}

/// Markdown 图片/链接占位（源 ImageRegex / LinkRegex）：
/// `[text](url)` 模式，前缀为 `![`（图片）或 `[`（链接，前一个字符非 !）。
fn protect_markdown(
    text: &str,
    prefix: &str,
    key_prefix: &str,
    index: &mut usize,
    map: &mut HashMap<String, String>,
) -> String {
    let mut next = String::new();
    let mut rest = text;
    let mut search_from = 0usize;
    while let Some(rel) = rest[search_from..].find(prefix) {
        let abs = search_from + rel;
        // 前一字符必须是 `!` 才算图片。用字符判断，`rest[abs - 1..abs]` 会切在
        // 多字节字符中间 panic（`中[x](url)`）。
        if prefix == "[" && abs > 0 && rest[..abs].ends_with('!') {
            // 链接正则 `(?<!!)\[` —— 图片已被保护，跳过已占位的 `![...]`
            let end = rest[abs..]
                .find(']')
                .map(|e| abs + e + 1)
                .unwrap_or(rest.len());
            search_from = end;
            continue;
        }
        let head = &rest[abs..];
        let Some(close_idx) = head.find(']') else {
            break;
        };
        if head[close_idx..].starts_with("](") {
            let Some(paren_end) = head[close_idx + 2..].find(')') else {
                search_from = abs + close_idx + 1;
                continue;
            };
            let end = close_idx + 2 + paren_end + 1;
            let key = format!("{key_prefix}{index:04}");
            *index += 1;
            map.insert(key.clone(), head[..end].to_string());
            next.push_str(&rest[..abs]);
            next.push_str(&key);
            rest = &head[end..];
            search_from = 0;
        } else {
            search_from = abs + 1;
        }
    }
    next.push_str(rest);
    next
}

/// 在 `s` 中找下一个 `http(s)://` 直到空白或 `)` 的位置。
fn find_url(s: &str) -> Option<(usize, usize)> {
    let start = s.find("http://").or_else(|| s.find("https://"))?;
    let rest = &s[start..];
    let end = rest.find([' ', '\n', '\t', ')']).unwrap_or(rest.len());
    Some((start, start + end))
}

/// MyMemory 免费翻译（源：MyMemoryTranslationService）。
///
/// `langpair=en|zh-CN`；按段落分块（单块最长 `max_chunk` 字节，源
/// MaxChunkLength=480），块间 sleep 1s（源 Task.Delay(1000)）；任一块失败或
/// 命中配额告警则整体判失败。
async fn mymemory_translate(
    http: &reqwest::Client,
    text: &str,
    max_chunk: usize,
) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    let chunks = split_text(text, max_chunk);
    let mut out = String::new();
    let mut sent = 0usize;
    for chunk in &chunks {
        let (body, tail) = split_trailing_whitespace(chunk);
        if body.trim().is_empty() {
            out.push_str(tail);
            continue;
        }
        if sent > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        sent += 1;
        let translated = mymemory_chunk(http, body).await?;
        out.push_str(translated.trim_end());
        out.push_str(tail);
    }
    if out.trim().is_empty() {
        None
    } else {
        Some(out)
    }
}

async fn mymemory_chunk(http: &reqwest::Client, chunk: &str) -> Option<String> {
    let url = format!(
        "https://api.mymemory.translated.net/get?q={}&langpair=en%7Czh-CN",
        urlencode(chunk)
    );
    let body = http.get(&url).send().await.ok()?.text().await.ok()?;
    parse_mymemory_response(&body)
}

/// 解析 MyMemory 响应：非 200 或配额告警文本（`MYMEMORY WARNING...`）都算失败，
/// 不能把告警当成译文返回。
fn parse_mymemory_response(body: &str) -> Option<String> {
    let doc: Value = serde_json::from_str(body).ok()?;
    let status = doc.get("responseStatus").and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
    });
    if status != Some(200) {
        return None;
    }
    let text = doc.get("responseData")?.get("translatedText")?.as_str()?;
    if text.trim().is_empty() || text.to_ascii_uppercase().contains("MYMEMORY WARNING") {
        return None;
    }
    Some(text.to_string())
}

/// Google 免费翻译（源：GoogleTranslationService）。
/// `client=gtx&sl=en&tl=zh-CN&dt=t`，响应为嵌套数组；翻译后全角标点修正。
async fn google_translate(http: &reqwest::Client, text: &str) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    let url = format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl=en&tl=zh-CN&dt=t&q={}",
        urlencode(text)
    );
    let body = http.get(&url).send().await.ok()?.text().await.ok()?;
    let doc: Value = serde_json::from_str(&body).ok()?;
    let mut result = String::new();
    if let Some(segments) = doc
        .as_array()
        .and_then(|a| a.first())
        .and_then(Value::as_array)
    {
        for seg in segments {
            if let Some(t) = seg
                .as_array()
                .and_then(|s| s.first())
                .and_then(Value::as_str)
            {
                if !t.is_empty() {
                    result.push_str(t);
                }
            }
        }
    }
    if result.is_empty() {
        None
    } else {
        Some(fix_markdown_punctuation(&result))
    }
}

/// Bing 翻译（源：BingTranslationService）。无 key 直接返回 None。
async fn bing_translate(
    http: &reqwest::Client,
    api_key: Option<&str>,
    text: &str,
) -> Option<String> {
    let key = api_key?;
    if key.is_empty() || text.trim().is_empty() {
        return None;
    }
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    let body = format!("[{{\"Text\":\"{escaped}\"}}]");
    let resp = http
        .post("https://api.cognitive.microsofttranslator.com/translate?api-version=3.0&from=en&to=zh-Hans")
        .header("Content-Type", "application/json")
        .header("Ocp-Apim-Subscription-Key", key)
        .header("Ocp-Apim-Subscription-Region", "global")
        .body(body)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    let doc: Value = serde_json::from_str(&body).ok()?;
    doc.as_array()?
        .first()?
        .get("translations")?
        .as_array()?
        .first()?
        .get("text")?
        .as_str()
        .map(String::from)
}

/// 按空行分段、段内按行/句切块；块按顺序拼接即为原文（分隔符保留在块内）。
/// `max_length` 是 UTF-8 字节预算（MyMemory 的 `q` 上限 500 字节）。
/// 围栏代码块视为不可分割：块内不切、也不把代码切开。
fn split_text(text: &str, max_length: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut fence: Option<(char, usize)> = None;

    for paragraph in text.split_inclusive("\n\n") {
        let (body, sep) = match paragraph.strip_suffix("\n\n") {
            Some(b) => (b, "\n\n"),
            None => (paragraph, ""),
        };
        let was_in_fence = fence.is_some();
        let mut fence_touched = false;
        for line in body.split_inclusive('\n') {
            fence_touched |= update_fence_state(line, &mut fence);
        }

        // 围栏可能在本段开启、在靠后的段落里才闭合（代码块内有空行）。
        // 这种段必须和后续代码一起进入同一块，否则模型会收到不成对的围栏。
        let opens_unclosed_fence = !was_in_fence && fence.is_some();
        if was_in_fence || opens_unclosed_fence {
            if opens_unclosed_fence && !current.is_empty() {
                chunks.push(std::mem::take(&mut current));
            }
            current.push_str(body);
            current.push_str(sep);
            continue;
        }
        if body.len() <= max_length {
            if !current.is_empty() && current.len() + body.len() + sep.len() > max_length {
                chunks.push(std::mem::take(&mut current));
            }
            current.push_str(body);
            current.push_str(sep);
            continue;
        }

        if !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
        }
        if fence_touched {
            // 超长段里含围栏代码块：整段保留，不按句切。
            chunks.push(format!("{body}{sep}"));
            continue;
        }
        let pieces = split_long_paragraph(body, max_length);
        let last = pieces.len().saturating_sub(1);
        for (i, piece) in pieces.into_iter().enumerate() {
            if i == last {
                chunks.push(format!("{piece}{sep}"));
            } else {
                chunks.push(piece);
            }
        }
    }

    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// 更新围栏代码块状态；返回状态是否发生变化。
fn update_fence_state(line: &str, fence: &mut Option<(char, usize)>) -> bool {
    let before = *fence;
    if let Some((marker, len)) = *fence {
        let trimmed = line.trim();
        let count = trimmed.chars().take_while(|c| *c == marker).count();
        if count >= len && trimmed.chars().all(|c| c == marker) {
            *fence = None;
        }
    } else {
        let trimmed = line.trim_start();
        let marker = trimmed.chars().next().filter(|c| *c == '`' || *c == '~');
        if let Some(marker) = marker {
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                let len = trimmed.chars().take_while(|c| *c == marker).count();
                let info = &trimmed[len..];
                if !(marker == '`' && info.contains('`')) {
                    *fence = Some((marker, len));
                }
            }
        }
    }
    *fence != before
}

/// 超长段落切块：优先在换行/句末标点后切，找不到边界时按字节预算硬切；
/// 各块拼接严格等于入参（不增删字符）。
fn split_long_paragraph(body: &str, max_bytes: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut rest = body;
    while rest.len() > max_bytes {
        let mut bytes = 0usize;
        let mut best: Option<usize> = None;
        for (idx, ch) in rest.char_indices() {
            if bytes + ch.len_utf8() > max_bytes {
                break;
            }
            bytes += ch.len_utf8();
            if ch == '\n' || matches!(ch, '.' | '!' | '?' | '。' | '！' | '？' | '；' | ';') {
                best = Some(idx + ch.len_utf8());
            }
        }
        let cut = best.unwrap_or_else(|| {
            let mut end = 0usize;
            let mut used = 0usize;
            for (idx, ch) in rest.char_indices() {
                if used + ch.len_utf8() > max_bytes {
                    break;
                }
                used += ch.len_utf8();
                end = idx + ch.len_utf8();
            }
            end
        });
        if cut == 0 {
            // 单字符就超预算（异常输入）：剩余整体作为一块，保证有进展。
            break;
        }
        pieces.push(rest[..cut].to_string());
        rest = &rest[cut..];
    }
    pieces.push(rest.to_string());
    pieces
}

/// 拆出块尾空白（换行与行尾空格）：翻译器常吞掉行尾空白，拼回时按原文补上，
/// 否则 Markdown 硬换行（行尾两空格）会退化成软换行。
fn split_trailing_whitespace(s: &str) -> (&str, &str) {
    let trimmed = s.trim_end();
    (trimmed, &s[trimmed.len()..])
}

/// 源 FixMarkdownPunctuation：全角标点 → 半角（保 Markdown 语法）。
fn fix_markdown_punctuation(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{ff08}' => '(',
            '\u{ff09}' => ')',
            '\u{ff3b}' => '[',
            '\u{ff3d}' => ']',
            '\u{ff5b}' => '{',
            '\u{ff5d}' => '}',
            '\u{ff03}' => '#',
            '\u{ff01}' => '!',
            '\u{ff0a}' => '*',
            '\u{ff40}' => '`',
            '\u{ff1c}' => '<',
            '\u{ff1e}' => '>',
            '\u{ff0f}' => '/',
            other => other,
        })
        .collect()
}

/// URI 编码（源 Uri.EscapeDataString —— 保留字母数字与 -._~）。
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// 按 settings 的 translation_provider 选择服务（源 Program.cs 注入 + switch）。
pub fn create_provider(provider: &str, bing_api_key: Option<String>) -> TranslationProvider {
    match provider {
        "index" => TranslationProvider::Index,
        "google" => TranslationProvider::Google,
        "bing" => TranslationProvider::Bing(bing_api_key),
        _ => TranslationProvider::MyMemory,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protect_keeps_text_before_html_tags() {
        // 旧实现按字节切分，前缀比剩余部分长时越界 panic 打死 worker
        // （`end byte index ... is out of bounds`），短时又把正文换成标签开头。
        let padded = "x".repeat(64);
        let (out, map) = protect(&format!("{padded}<details>body</details>"));
        assert!(out.starts_with(&padded), "标签前正文丢失: {out}");
        assert!(out.contains("body"), "标签间正文丢失: {out}");
        assert_eq!(map.len(), 2, "两个标签都应被保护: {map:?}");

        // 多字节正文（中文）：字节下标必须是字符边界，否则会 panic 在切分处
        let cn = "中文正文".repeat(32);
        let (out, _) = protect(&format!("{cn}<b>x</b>"));
        assert!(out.starts_with(&cn), "多字节正文被破坏: {out}");

        // 非标签的 `<` 前的正文同样不能丢（`a < b`）
        let (out, _) = protect("a < b <b>x</b>");
        assert!(out.starts_with("a < b "), "非标签 < 前正文丢失: {out}");

        // 中文紧贴 Markdown 链接：上一字符检查必须按字符边界
        let (out, _) = protect("中[x](https://example.com)<b>1</b>");
        assert!(out.starts_with('中'), "多字节前缀被破坏: {out}");
    }

    #[test]
    fn fenced_code_is_protected_and_restored() {
        let src = "# 标题\n\n```rust\nfn main() {\n    // <b>not a tag</b>\n}\n```\n\n正文";
        let (out, map) = protect(src);
        assert!(!out.contains("fn main"), "代码内容不应进入翻译文本: {out}");
        assert!(out.contains("正文"), "代码块后的正文不能丢: {out}");
        assert_eq!(restore(&out, &map), src, "代码块必须原样还原");
    }

    #[test]
    fn split_text_keeps_markdown_structure() {
        let text = "# 标题\n\n第一段。\n\n- 一\n- 二\n\n```\ncode\n```\n";
        let chunks = split_text(text, 20);
        assert_eq!(chunks.concat(), text, "分块拼接必须还原原文");
        assert!(chunks.len() > 1, "应切成多块: {chunks:?}");

        let long = "Sentence. ".repeat(40);
        let chunks = split_text(&long, 40);
        assert_eq!(chunks.concat(), long, "长段分块拼接必须还原原文");
        assert!(
            chunks.iter().all(|c| c.len() <= 40),
            "切块不应超长: {chunks:?}"
        );
    }

    #[test]
    fn mymemory_quota_warning_is_not_translation() {
        assert_eq!(
            parse_mymemory_response(
                r#"{"responseData":{"translatedText":"你好"},"responseStatus":200}"#
            ),
            Some("你好".to_string())
        );
        assert_eq!(
            parse_mymemory_response(
                r#"{"responseData":{"translatedText":"MYMEMORY WARNING: YOU USED ALL AVAILABLE FREE TRANSLATIONS FOR TODAY"},"responseStatus":429}"#
            ),
            None
        );
        assert_eq!(
            parse_mymemory_response(
                r#"{"responseData":{"translatedText":"x"},"responseStatus":"429"}"#
            ),
            None
        );
    }

    #[test]
    fn split_text_never_breaks_inside_fence() {
        let text = "para\n\n```\ncode\n\nmore code\n```\n\nend";
        let chunks = split_text(text, 20);
        assert_eq!(chunks.concat(), text, "分块拼接必须还原原文");
        for chunk in &chunks {
            assert_eq!(
                chunk.matches("```").count() % 2,
                0,
                "围栏代码块被拆开: {chunk:?}"
            );
        }
    }

    #[test]
    fn split_text_respects_byte_budget_for_multibyte() {
        // MyMemory 的 q 上限按 UTF-8 字节算：400 个 é 是 800 字节，必须切成两块。
        let text = "é".repeat(400);
        let chunks = split_text(&text, 480);
        assert_eq!(chunks.concat(), text, "分块拼接必须还原原文");
        assert!(chunks.len() >= 2, "应按字节切块: {chunks:?}");
        for chunk in &chunks {
            assert!(chunk.len() <= 480, "单块超出字节预算: {}", chunk.len());
        }
    }

    #[test]
    fn chunk_budget_finishes_before_frontend_timeout() {
        assert!(INDEX_CHUNK_TOTAL < std::time::Duration::from_secs(240));
    }

    #[test]
    fn split_text_keeps_unclosed_fence_with_its_body() {
        // 围栏在超长段内开启、在下一段（代码块内的空行之后）才闭合：
        // 两段必须落在同一块，否则模型收到不成对的围栏。
        let text = format!("```\n{}\n\ncode\n```\n\nafter", "a".repeat(7000));
        let chunks = split_text(&text, 6000);
        assert_eq!(chunks.concat(), text, "分块拼接必须还原原文");
        for chunk in &chunks {
            assert_eq!(chunk.matches("```").count() % 2, 0, "围栏被拆开: {chunk:?}");
        }
    }

    #[test]
    fn trailing_hard_break_is_preserved() {
        let (body, tail) = split_trailing_whitespace("line  \n\n");
        assert_eq!(body, "line");
        assert_eq!(tail, "  \n\n", "Markdown 硬换行的行尾空格必须保留");
    }

    #[test]
    fn sse_accumulates_deltas_across_split_chunks() {
        let sse = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"，世界\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        );
        let bytes = sse.as_bytes();
        // 每个字节位置都切一刀：多字节字符被网络块切断时不能乱码。
        for cut in 1..bytes.len() {
            let (head, tail) = bytes.split_at(cut);
            let mut sse = SseTranslation::default();
            sse.push(head);
            sse.push(tail);
            assert_eq!(sse.content, "你好，世界", "cut={cut}");
            assert_eq!(sse.finish_reason.as_deref(), Some("stop"), "cut={cut}");
        }
    }

    #[test]
    fn sse_reports_length_finish() {
        let mut sse = SseTranslation::default();
        let reason = sse.push(
            b"data: {\"choices\":[{\"delta\":{\"content\":\"a\"},\"finish_reason\":\"length\"}]}\n",
        );
        assert_eq!(reason, Some("length"));
        assert_eq!(sse.content, "a");
    }

    #[test]
    fn sse_accepts_cr_line_endings() {
        let mut sse = SseTranslation::default();
        sse.push(b"data: {\"choices\":[{\"delta\":{\"content\":\"\xe4\xbd\xa0\"},\"finish_reason\":null}]}\r");
        sse.push(b"\rdata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\r\r");
        assert_eq!(sse.content, "你");
        assert!(sse.is_complete());
    }

    #[test]
    fn sse_without_stop_is_incomplete() {
        let mut sse = SseTranslation::default();
        sse.push(b"data: {\"choices\":[{\"delta\":{\"content\":\"partial\"},\"finish_reason\":null}]}\n\n");
        assert!(!sse.is_complete(), "缺少 stop 不能当完整译文");
    }

    #[test]
    fn think_block_only_stripped_at_prefix() {
        let body = "译文 </think > 后续";
        assert_eq!(strip_think(body), body, "正文中的 </think> 不能截断译文");
        assert_eq!(strip_think("<think r>xx</think >译文"), "译文");
    }
}
