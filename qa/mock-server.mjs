// Mock OpenAI-compatible + Anthropic-compatible model server for QA and demos.
//   node qa/mock-server.mjs [port=8080]
// Streams tokens after a short delay; calls a desktop tool when asked to look at the screen;
// and asks for payment confirmation when the user mentions paying.

import http from "node:http";

const port = Number(process.argv[2] || 8080);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function sse(res, payload) {
  res.write(`data: ${JSON.stringify(payload)}\n\n`);
}

function lastUserText(messages) {
  for (let i = messages.length - 1; i >= 0; i--) {
    const m = messages[i];
    if (m.role === "user") {
      if (typeof m.content === "string") return m.content;
      if (Array.isArray(m.content)) return m.content.filter((p) => p.type === "text").map((p) => p.text).join("\n");
    }
  }
  return "";
}

async function handleOpenAI(req, res, body) {
  const messages = body.messages || [];
  const last = messages[messages.length - 1] || {};
  const lastText = lastUserText(messages).toLowerCase();
  const tools = body.tools || [];
  const toolNames = new Set(tools.map((t) => t.function?.name));

  res.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-cache", Connection: "keep-alive" });

  // If the last message is a tool result, summarize it as text.
  if (last.role === "tool") {
    const text = typeof last.content === "string" ? last.content : JSON.stringify(last.content);
    const reply = `Done: ${text.slice(0, 240)}${text.length > 240 ? "..." : ""}`;
    await streamText(res, reply);
    res.end();
    return;
  }

  // Payment intent → request_payment tool call
  if (/pay|payment|buy|purchase|transfer/.test(lastText) && toolNames.has("request_payment")) {
    await sleep(350);
    const call = {
      id: "call_" + Math.random().toString(36).slice(2, 10),
      type: "function",
      function: {
        name: "request_payment",
        arguments: JSON.stringify({
          title: "Pay invoice #2041",
          amount: "$49.00",
          recipient: "Acme Cloud",
          details: "Monthly hosting invoice for Acme Cloud (invoice #2041).",
        }),
      },
    };
    sse(res, { id: "chatcmpl", object: "chat.completion.chunk", choices: [{ index: 0, delta: { role: "assistant", tool_calls: [{ index: 0, ...call }] }, finish_reason: null }] });
    await sleep(120);
    sse(res, { id: "chatcmpl", object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }] });
    res.write("data: [DONE]\n\n");
    res.end();
    return;
  }

  // A scripted multi-tool run (used by qa/tooltest to exercise every desktop tool).
  if (/run the tool test/.test(lastText) && toolNames.has("files")) {
    const dir = process.env.OPENSlave_TOOLTEST_DIR || `${process.env.TEMP}\\openslave-tooltest`;
    const calls = [
      { name: "files", args: { action: "list", path: dir } },
      { name: "files", args: { action: "read", path: `${dir}\\hello.txt` } },
      { name: "files", args: { action: "write", path: `${dir}\\out.txt`, content: "written by openslave" } },
      { name: "run_command", args: { command: `Get-Content "${dir}\\out.txt"` } },
      { name: "list_windows", args: {} },
      { name: "clipboard", args: { action: "write", text: "openslave-clip" } },
      { name: "clipboard", args: { action: "read" } },
      { name: "screenshot", args: {} },
      { name: "open", args: { target: dir } },
    ];
    await sleep(250);
    calls.forEach((c, i) => {
      sse(res, {
        id: "chatcmpl",
        object: "chat.completion.chunk",
        choices: [{
          index: 0,
          delta: {
            role: "assistant",
            tool_calls: [{ index: i, id: `call_${i}`, type: "function", function: { name: c.name, arguments: JSON.stringify(c.args) } }],
          },
          finish_reason: null,
        }],
      });
    });
    await sleep(100);
    sse(res, { id: "chatcmpl", object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }] });
    res.write("data: [DONE]\n\n");
    res.end();
    return;
  }

  // Screen intent → screenshot tool call
  if (/screen|look|see|screenshot|desktop/.test(lastText) && toolNames.has("screenshot")) {
    await sleep(300);
    const call = {
      id: "call_" + Math.random().toString(36).slice(2, 10),
      type: "function",
      function: { name: "screenshot", arguments: "{}" },
    };
    sse(res, { id: "chatcmpl", object: "chat.completion.chunk", choices: [{ index: 0, delta: { role: "assistant", tool_calls: [{ index: 0, ...call }] }, finish_reason: null }] });
    await sleep(100);
    sse(res, { id: "chatcmpl", object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }] });
    res.write("data: [DONE]\n\n");
    res.end();
    return;
  }

  let reply;
  if (/^hey!?$/.test(lastText.trim())) {
    reply = "Hey! What's up?";
  } else if (/hello|hi\b|hey/.test(lastText)) {
    reply = "Hey! I'm **KitKat**, your little desktop sidekick.\n\nI can look at your screen, click around, run commands and tidy files for you. What are we doing today?";
  } else if (/who are you|what can you do|help/.test(lastText)) {
    reply = "I live in your tray and slide out when you click me.\n\n- **Look**: take a screenshot and read what's on screen\n- **Act**: move the mouse, type, press shortcuts\n- **Build**: run PowerShell commands and edit files\n- **Pay**: only ever after you confirm with a *Yes*\n\nAsk me anything.";
  } else if (/attachment|photo|image|camera|picture/.test(lastText)) {
    reply = "Got the picture, looks great!\n\nTell me what you'd like me to do with it.";
  } else {
    reply = `Here's what I've got for you:\n\n> ${lastText.slice(0, 120) || "..."}\n\nThis is a mock reply streaming token by token, so you can watch the **Sent to Seen** receipt flip on the first token.`;
  }
  await streamText(res, reply);
  res.end();
}

async function streamText(res, text) {
  // first token arrives after a noticeable pause so the "Sent" state is visible
  await sleep(900);
  const words = text.split(/(\s+)/);
  for (const w of words) {
    sse(res, { id: "chatcmpl", object: "chat.completion.chunk", choices: [{ index: 0, delta: { content: w }, finish_reason: null }] });
    await sleep(w.trim() ? 28 : 10);
  }
  sse(res, { id: "chatcmpl", object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: "stop" }] });
  res.write("data: [DONE]\n\n");
}

function handleAnthropic(req, res, body) {
  const messages = body.messages || [];
  const last = messages[messages.length - 1] || {};
  res.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-cache" });
  const send = (type, payload) => res.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...payload })}\n\n`);
  send("message_start", { message: { id: "msg_1", type: "message", role: "assistant", content: [], model: body.model } });
  const text = `Anthropic-format reply from ${body.model}: hello from OpenSlave's mock server.`;
  const chunks = text.match(/.{1,6}/g) || [];
  (async () => {
    send("content_block_start", { index: 0, content_block: { type: "text", text: "" } });
    await sleep(500);
    for (const c of chunks) {
      send("content_block_delta", { index: 0, delta: { type: "text_delta", text: c } });
      await sleep(25);
    }
    send("content_block_stop", { index: 0 });
    send("message_delta", { delta: { stop_reason: "end_turn" }, usage: { output_tokens: 12 } });
    send("message_stop", {});
    res.end();
  })();
}

const server = http.createServer((req, res) => {
  let raw = "";
  req.on("data", (c) => (raw += c));
  req.on("end", async () => {
    try {
      if (req.url === "/v1/chat/completions" && req.method === "POST") {
        await handleOpenAI(req, res, JSON.parse(raw || "{}"));
      } else if (req.url === "/v1/messages" && req.method === "POST") {
        handleAnthropic(req, res, JSON.parse(raw || "{}"));
      } else if (req.url === "/v1/models") {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ data: [{ id: "default" }, { id: "mock-gpt" }] }));
      } else {
        res.writeHead(404);
        res.end("not found");
      }
    } catch (e) {
      res.writeHead(500);
      res.end(String(e));
    }
  });
});

server.listen(port, "127.0.0.1", () => {
  console.log(`mock model server on http://localhost:${port}`);
});
