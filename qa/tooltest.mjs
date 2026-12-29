// Exercises the desktop tools end-to-end through the live agent + mock model.
//   node qa/mock-server.mjs 8080   (in another terminal)
//   node qa/tooltest.mjs
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const API = "http://127.0.0.1:7452";
const dir = path.join(os.tmpdir(), "openslave-tooltest");
fs.mkdirSync(dir, { recursive: true });
fs.writeFileSync(path.join(dir, "hello.txt"), "hello from openslave test");

const state = await (await fetch(API + "/api/state")).json();
if (state.status.generating) {
  console.log("agent busy, waiting…");
}

const res = await (
  await fetch(API + "/api/messages", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ text: "run the tool test", attachments: [] }),
  })
).json();
console.log("sent:", JSON.stringify(res));

let reply = null;
for (let i = 0; i < 240; i++) {
  await new Promise((r) => setTimeout(r, 250));
  const s = await (await fetch(API + "/api/state")).json();
  if (!s.status.generating) {
    reply = s.messages[s.messages.length - 1];
    break;
  }
}
if (!reply) {
  console.log("timeout");
  process.exit(1);
}
console.log("assistant:", reply.content.slice(0, 1500));
console.log("activity:", (reply.activity || []).map((a) => a.summary).join(", "));
console.log("out.txt exists:", fs.existsSync(path.join(dir, "out.txt")), fs.existsSync(path.join(dir, "out.txt")) ? fs.readFileSync(path.join(dir, "out.txt"), "utf8") : "");
