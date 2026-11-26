// Minimal MCP stdio smoke test.
const { spawn } = require("node:child_process");
const readline = require("node:readline");

const exe = process.argv[2];
const child = spawn(exe, [], { stdio: ["pipe", "pipe", "pipe"] });

const rl = readline.createInterface({ input: child.stdout });
const pending = new Map();
let nextId = 1;

rl.on("line", (line) => {
  let msg;
  try {
    msg = JSON.parse(line);
  } catch {
    console.log("NON-JSON:", line);
    return;
  }
  if (msg.id !== undefined && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  } else {
    console.log("NOTIFICATION:", JSON.stringify(msg));
  }
});

child.stderr.on("data", (d) => process.stderr.write("[stderr] " + d));

function request(method, params) {
  const id = nextId++;
  const payload = { jsonrpc: "2.0", id, method, params };
  child.stdin.write(JSON.stringify(payload) + "\n");
  return new Promise((resolve) => pending.set(id, resolve));
}

function notify(method, params) {
  child.stdin.write(JSON.stringify({ jsonrpc: "2.0", method, params }) + "\n");
}

(async () => {
  const init = await request("initialize", {
    protocolVersion: "2025-06-18",
    capabilities: {},
    clientInfo: { name: "smoke", version: "0.0.1" },
  });
  console.log("initialize:", JSON.stringify(init.result?.serverInfo), "caps:", Object.keys(init.result?.capabilities || {}));
  console.log("instructions:", (init.result?.instructions || "").slice(0, 80).replace(/\n/g, " | "));
  notify("notifications/initialized", {});

  const tools = await request("tools/list", {});
  console.log("tools:", tools.result?.tools?.map((t) => t.name));

  const search = await request("tools/call", {
    name: "search_files",
    arguments: { query: "*.rs path:E:\\sout_engine", max_results: 3, sort: "date_modified_desc" },
  });
  console.log("search isError:", search.result?.isError);
  console.log("search text:", (search.result?.content?.[0]?.text || "").slice(0, 700));

  const count = await request("tools/call", {
    name: "count_files",
    arguments: { query: "ext:rs path:E:\\sout_engine" },
  });
  console.log("count:", count.result?.content?.[0]?.text);

  const status = await request("tools/call", { name: "everything_status", arguments: {} });
  console.log("status:", status.result?.content?.[0]?.text);

  const bad = await request("tools/call", { name: "search_files", arguments: { query: "x", regex: true } });
  console.log("bad regex isError:", bad.result?.isError, (bad.result?.content?.[0]?.text || "").slice(0, 160));

  child.kill();
  process.exit(0);
})();

setTimeout(() => {
  console.error("timeout");
  child.kill();
  process.exit(1);
}, 30000);
