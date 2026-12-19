// Debug/test helper: evaluate JavaScript inside the running aicoder Chat window through WebView2's
// DevTools protocol. Start the app with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9223.
//   node app/tools/cdp.mjs "<js expression>"        prints the (awaited) result as JSON
//   node app/tools/cdp.mjs --console 5               collects console messages/exceptions for 5 s after a reload
const port = process.env.CDP_PORT || 9223;
const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
// the app's own UI by default; CDP_MATCH=<text> picks another webview (e.g. the in-app browser)
const match = process.env.CDP_MATCH || "tauri.localhost";
const page = targets.find((t) => t.type === "page" && t.url.includes(match)) || targets.find((t) => t.type === "page");
const ws = new WebSocket(page.webSocketDebuggerUrl);
let n = 0;
const pending = new Map();
const call = (method, params = {}) => new Promise((res) => { const id = ++n; pending.set(id, res); ws.send(JSON.stringify({ id, method, params })); });
const logs = [];
ws.onmessage = (m) => {
  const d = JSON.parse(m.data);
  if (d.id && pending.has(d.id)) { pending.get(d.id)(d); pending.delete(d.id); }
  if (d.method === "Runtime.consoleAPICalled") logs.push(`[${d.params.type}] ` + d.params.args.map((a) => a.value ?? a.description).join(" "));
  if (d.method === "Runtime.exceptionThrown") logs.push(`[exception] ${d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text}`);
  if (d.method === "Log.entryAdded") logs.push(`[${d.params.entry.level}] ${d.params.entry.text} ${d.params.entry.url || ""}`);
};
await new Promise((r) => (ws.onopen = r));
if (process.argv[2] === "--console") {
  await call("Runtime.enable"); await call("Log.enable");
  await call("Page.reload", { ignoreCache: true });
  await new Promise((r) => setTimeout(r, 1000 * Number(process.argv[3] || 5)));
  console.log(logs.join("\n") || "(no console output)");
} else {
  const r = await call("Runtime.evaluate", { expression: process.argv[2], awaitPromise: true, returnByValue: true });
  console.log(JSON.stringify(r.result.result?.value ?? r.result.exceptionDetails?.exception?.description ?? r.result, null, 1));
}
ws.close();
process.exit(0);
