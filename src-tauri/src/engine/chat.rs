//! Prompt building for the Default engine.
//!
//! Dory2.0 is a looped model: llama.cpp runs its internal recurrent block four
//! times per token (`dory2.num_loops=4`). On top of that, the manager repeats
//! the whole generation pass four times (the "4x loop"): each pass is
//! conditioned on the previous pass's answer and told to check and refine it;
//! the final pass is surfaced to the user.

use crate::tools::ToolCall;
use serde_json::Value;

pub const LOOP_COUNT: usize = 4;

#[derive(Clone, Debug)]
pub enum BuiltMessage {
    User { text: String, images: Vec<(String, String)> },
    Assistant { text: String, tool_call: Option<ToolCall> },
    Tool { call_id: String, name: String, text: String, image: Option<(String, String)> },
}

pub fn system_prompt(settings_prompt: &str, agent_name: &str, tools_enabled: bool) -> String {
    let mut p = format!(
        "{}\n\nYou are {}. Today is {}. Answer in plain text. Put your reasoning inside <think>...</think> and then give the user-facing answer. The user only sees the user-facing answer, never your reasoning or tool calls. Never use em dashes. Do not use emojis unless the user explicitly asks for them. Only use a tool when the user clearly asks you to do something on their computer; if no tools are listed, do not call any tool, just reply in text.",
        settings_prompt.trim(),
        agent_name,
        chrono::Local::now().format("%Y-%m-%d %H:%M")
    );
    if tools_enabled {
        p.push_str("\n\nYou have a set of computer tools listed below. Only call a tool when the user asks you to do something on their computer. For greetings, small talk and ordinary questions, do not call any tool: just reply in text. To call a tool, write the call as <tool_call>...</tool_call> using the tool definitions below.");
        let defs = crate::tools::tool_definitions(true);
        p.push_str("\n\n# Tools\n\nYou have access to the following functions:\n\n<tools>");
        for d in &defs {
            if let Some(f) = d.get("function") {
                p.push_str("\n<function>\n<name>");
                p.push_str(f["name"].as_str().unwrap_or(""));
                p.push_str("</name>\n<description>");
                p.push_str(f["description"].as_str().unwrap_or("").trim());
                p.push_str("</description>\n<parameters>");
                if let Some(props) = f["parameters"]["properties"].as_object() {
                    for (k, v) in props {
                        p.push_str("\n<parameter>\n<name>");
                        p.push_str(k);
                        p.push_str("</name>");
                        if let Some(t) = v["type"].as_str() {
                            p.push_str("\n<type>");
                            p.push_str(t);
                            p.push_str("</type>");
                        }
                        if let Some(dsc) = v["description"].as_str() {
                            p.push_str("\n<description>");
                            p.push_str(dsc.trim());
                            p.push_str("</description>");
                        }
                        p.push_str("\n</parameter>");
                    }
                }
                if let Some(req) = f["parameters"]["required"].as_array() {
                    if !req.is_empty() {
                        p.push_str("\n<required>");
                        for r in req {
                            if let Some(s) = r.as_str() {
                                p.push_str(s);
                                p.push(' ');
                            }
                        }
                        p.push_str("</required>");
                    }
                }
                p.push_str("\n</parameters>\n</function>");
            }
        }
        p.push_str("\n</tools>");
    }
    p
}

/// Render engine messages into Dory2's ChatML-like prompt with tool XML.
pub fn render_prompt(system: &str, msgs: &[BuiltMessage], thinking: bool) -> String {
    let mut s = String::with_capacity(2048);
    s.push_str("<|im_start|>system\n");
    s.push_str(system);
    s.push_str("<|im_end|>\n");
    for m in msgs {
        match m {
            BuiltMessage::User { text, .. } => {
                s.push_str("<|im_start|>user\n");
                s.push_str(text);
                s.push_str("<|im_end|>\n");
            }
            BuiltMessage::Assistant { text, tool_call } => {
                s.push_str("<|im_start|>assistant\n");
                if let Some(tc) = tool_call {
                    s.push_str(text.trim());
                    if !text.trim().is_empty() {
                        s.push('\n');
                    }
                    s.push_str("<tool_call>\n<function=");
                    s.push_str(&tc.name);
                    s.push_str(">\n");
                    if let Ok(obj) = serde_json::from_str::<Value>(&tc.arguments) {
                        if let Some(map) = obj.as_object() {
                            for (k, v) in map {
                                s.push_str("<parameter=");
                                s.push_str(k);
                                s.push_str(">\n");
                                s.push_str(&serde_json::to_string(v).unwrap_or_else(|_| v.to_string()));
                                s.push_str("\n</parameter>\n");
                            }
                        }
                    }
                    s.push_str("</function>\n</tool_call>");
                } else {
                    s.push_str(text.trim());
                }
                s.push_str("<|im_end|>\n");
            }
            BuiltMessage::Tool { name, text, image, .. } => {
                s.push_str("<|im_start|>user\n<tool_response>\n");
                s.push_str(&format!("[{name}]\n"));
                s.push_str(text);
                if image.is_some() {
                    s.push_str("\n(An image was returned by this tool; it is described above.)");
                }
                s.push_str("\n</tool_response>\n<|im_end|>\n");
            }
        }
    }
    s.push_str("<|im_start|>assistant\n");
    if thinking {
        s.push_str("<think>\n");
    } else {
        s.push_str("<think></think>");
    }
    s
}

/// Strip `<think>...</think>` sections from model output, returning (reasoning, answer).
/// Dory2 is prompted with an open `<think>` block, so the raw output may start
/// with unlabeled reasoning that ends at the first `</think>` tag.
pub fn split_thinking(raw: &str) -> (String, String) {
    let mut reasoning = String::new();
    let mut answer = String::new();
    let mut rest = raw;
    let mut in_think = false;
    loop {
        if in_think {
            if let Some(end) = rest.find("</think>") {
                reasoning.push_str(&rest[..end]);
                rest = &rest[end + 8..];
                in_think = false;
            } else {
                reasoning.push_str(rest);
                break;
            }
        } else if let Some(start) = rest.find("<think>") {
            answer.push_str(&rest[..start]);
            rest = &rest[start + 7..];
            in_think = true;
        } else if let Some(end) = rest.find("</think>") {
            // The prompt opened the think block; everything before the closing
            // tag is reasoning.
            reasoning.push_str(&rest[..end]);
            rest = &rest[end + 8..];
        } else {
            answer.push_str(rest);
            break;
        }
    }
    if !reasoning.is_empty() && !reasoning.ends_with('\n') {
        reasoning.push('\n');
    }
    (reasoning.trim().to_string(), answer.trim().to_string())
}

/// The visible answer while the model is still generating: nothing until a
/// `</think>` closing tag has been produced, then everything after it.
/// `opened_think` is true when the prompt ends with an open `<think>` block.
pub fn streaming_answer(raw: &str, opened_think: bool) -> String {
    // Reasoning can show up as <think>...</think>, </think>...</think> or, because
    // the model copies the prompt wording, a <reasoning>...</reasoning> block.
    // Remove every complete reasoning block, then treat anything before a stray
    // closing tag as reasoning too.
    const OPENERS: [&str; 2] = ["<think>", "<reasoning>"];
    const CLOSERS: [&str; 2] = ["</think", "</reasoning"];
    let mut text = raw.to_string();
    let mut saw_close = false;
    loop {
        let lower = text.to_lowercase();
        let opener = OPENERS
            .iter()
            .filter_map(|t| lower.find(t).map(|idx| (idx, t.len())))
            .min_by_key(|(idx, _)| *idx);
        let Some((start, open_len)) = opener else { break };
        let close = CLOSERS
            .iter()
            .filter_map(|t| lower[start + open_len..].find(t).map(|rel| (start + open_len + rel, t.len())))
            .min_by_key(|(idx, _)| *idx);
        let Some((close_at, close_len)) = close else {
            // Unterminated block: everything from the opener on is reasoning.
            text.truncate(start);
            break;
        };
        let after_tag = close_at + close_len;
        let end = match text[after_tag..].find('>') {
            Some(gt) => after_tag + gt + 1,
            None => after_tag,
        };
        text.replace_range(start..end, "");
        saw_close = true;
    }
    let lower = text.to_lowercase();
    let last_close = CLOSERS
        .iter()
        .filter_map(|t| lower.rfind(t).map(|idx| (idx, t.len())))
        .max_by_key(|(idx, _)| *idx);
    if let Some((pos, _)) = last_close {
        let after = match text[pos..].find('>') {
            Some(gt) => pos + gt + 1,
            None => text.len(),
        };
        return text[after..].trim_start().to_string();
    }
    if opened_think && !saw_close {
        return String::new();
    }
    text.trim().to_string()
}

/// Remove `<tool_call>...</tool_call>` blocks and stray tags from visible text.
pub fn strip_tool_calls(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<tool_call>") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 11..];
        if let Some(end) = after.find("</tool_call>") {
            rest = &after[end + 12..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    let out = out.replace("<|im_end|>", "").replace("<|im_start|>", "");
    out.trim().to_string()
}

/// Parse `<tool_call><function=name><parameter=k>v</parameter></function></tool_call>` blocks.
pub fn extract_tool_calls(text: &str) -> Vec<ToolCall> {
    let mut calls = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<tool_call>") {
        let after = &rest[start + 11..];
        let Some(end) = after.find("</tool_call>") else { break };
        let block = &after[..end];
        rest = &after[end + 12..];
        if let Some(fpos) = block.find("<function=") {
            let fafter = &block[fpos + 10..];
            let Some(fend) = fafter.find('>') else { continue };
            let name = fafter[..fend].trim().to_string();
            let mut body = &fafter[fend + 1..];
            if let Some(fx) = body.find("</function>") {
                body = &body[..fx];
            }
            let mut args = serde_json::Map::new();
            while let Some(ppos) = body.find("<parameter=") {
                let pafter = &body[ppos + 11..];
                let Some(pend) = pafter.find('>') else { break };
                let key = pafter[..pend].trim().to_string();
                let mut vrest = &pafter[pend + 1..];
                if let Some(ls) = vrest.find('\n') {
                    // The template emits a newline after the opening tag.
                    if vrest[..ls].trim().is_empty() {
                        vrest = &vrest[ls + 1..];
                    }
                }
                let Some(ve) = vrest.find("</parameter>") else { break };
                let raw_val = vrest[..ve].trim_end_matches('\n');
                body = &vrest[ve + 12..];
                let parsed: Value = serde_json::from_str(raw_val).unwrap_or_else(|_| Value::String(raw_val.trim().to_string()));
                args.insert(key, parsed);
            }
            if !name.is_empty() {
                calls.push(ToolCall {
                    id: format!("call_{}", calls.len() + 1),
                    name,
                    arguments: Value::Object(args).to_string(),
                });
            }
        }
    }
    calls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinking_split() {
        let (r, a) = split_thinking("<think>1+1=2</think>2");
        assert_eq!(r, "1+1=2");
        assert_eq!(a, "2");
        let (r2, a2) = split_thinking("plain");
        assert_eq!(r2, "");
        assert_eq!(a2, "plain");
        // Opened think block with no opening tag: all reasoning before </think>.
        let (r3, a3) = split_thinking("The user asks. I'll answer.</think>The answer is 2.");
        assert_eq!(r3, "The user asks. I'll answer.");
        assert_eq!(a3, "The answer is 2.");
    }

    #[test]
    fn stream_answer_hides_reasoning() {
        assert_eq!(streaming_answer("The user is asking", true), "");
        assert_eq!(streaming_answer("reason</think>", true), "");
        assert_eq!(streaming_answer("reason</think>The answer", true), "The answer");
        assert_eq!(streaming_answer("reason</think>The answer", false), "The answer");
        assert_eq!(streaming_answer("plain answer", false), "plain answer");
        // A labeled think block mid-output is hidden too, with or without the closing tag.
        assert_eq!(streaming_answer("<think>\nreasoning\n</think>\n\nHello.", true), "Hello.");
        assert_eq!(streaming_answer("</think>\n<think>\nreasoning\n</thinking>\n\nHello.", true), "Hello.");
        assert_eq!(streaming_answer("</think>\n<think>\nstill reasoning", true), "");
        assert_eq!(
            streaming_answer("<reasoning>let me think</reasoning>\nParis.", true),
            "Paris."
        );
        assert_eq!(streaming_answer("</think>\n<reasoning>more</reasoning>\n\nParis.", true), "Paris.");
    }

    #[test]
    fn strips_tool_call_xml() {
        let t = "Let me look.<tool_call>\n<function=screenshot>\n</function>\n</tool_call>";
        assert_eq!(strip_tool_calls(t), "Let me look.");
    }

    #[test]
    fn tool_calls() {
        let text = "Let me look.<tool_call>\n<function=screenshot>\n</function>\n</tool_call>";
        let calls = extract_tool_calls(text);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "screenshot");
        let t2 = "<tool_call><function=mouse><parameter=action>\nclick\n</parameter><parameter=x>\n10\n</parameter></function></tool_call>";
        let c2 = extract_tool_calls(t2);
        let v: Value = serde_json::from_str(&c2[0].arguments).unwrap();
        assert_eq!(v["action"], "click");
        assert_eq!(v["x"], 10);
    }

    #[test]
    fn render_has_structure() {
        let msgs = vec![
            BuiltMessage::User { text: "hi".into(), images: vec![] },
            BuiltMessage::Assistant { text: "hello".into(), tool_call: None },
        ];
        let p = render_prompt("sys", &msgs, true);
        assert!(p.contains("<|im_start|>system\nsys<|im_end|>"));
        assert!(p.contains("<|im_start|>user\nhi<|im_end|>"));
        assert!(p.ends_with("<|im_start|>assistant\n<think>\n"));
        let no_tools = system_prompt("sys", "KitKat", false);
        assert!(!no_tools.contains("# Tools"));
        assert!(!no_tools.contains("<tool_call>"));
        assert!(no_tools.contains("do not call any tool"));
        let with_tools = system_prompt("sys", "KitKat", true);
        assert!(with_tools.contains("# Tools"));
        assert!(with_tools.contains("<function>"));
    }
}
