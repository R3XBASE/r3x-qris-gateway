// Node, end-to-end against `wrangler dev`: two accounts, full payment flow, isolation.
import { createHash, createHmac } from "node:crypto";
import assert from "node:assert/strict";

const base = process.argv[2] ?? "http://127.0.0.1:8787";
const call = async (path, method = "GET", body, headers = {}) => {
  const r = await fetch(base + path, { method, body, headers });
  return [r.status, await r.json(), r.headers.get("set-cookie")?.split(";")[0]];
};
const web = (cookie, path, method = "GET", body) =>
  call(path, method, body && JSON.stringify(body), { "X-R3X": "1", Cookie: cookie ?? "", "Content-Type": "application/json" });
const crc = (s) => { let c = 0xffff; for (const b of Buffer.from(s)) { c ^= b << 8; for (let i = 0; i < 8; i++) c = (c & 0x8000 ? (c << 1) ^ 0x1021 : c << 1) & 0xffff; } return c.toString(16).toUpperCase().padStart(4, "0"); };
const qr = "00020101021126200016ID.CO.EXAMPLE.WW5802ID5904TOKO6007JAKARTA6304";

async function account(name) {
  const login = { email: `${name}${Date.now()}@example.com`, key: createHash("sha256").update(name).digest("hex") };
  const [status, j, cookie] = await web(null, "/api/auth/register", "POST", login);
  assert.equal(status, 200, JSON.stringify(j));
  assert.equal((await web(null, "/api/auth/register", "POST", login))[0], 409);
  assert.equal((await web(null, "/api/auth/login", "POST", { ...login, key: "0".repeat(64) }))[0], 401);
  assert.equal((await web(null, "/api/auth/login", "POST", login))[0], 200);
  assert.equal((await web(cookie, "/api/me/merchant", "PUT", { provider: "dana", qris: qr + crc(qr), package: "test.merchant" }))[0], 200);
  return { cookie, api: j.api_key, device: (await web(cookie, "/api/me"))[1].me.device_secret };
}
const a = await account("a"), b = await account("b");
assert.equal((await web(null, "/api/me"))[0], 401);

const invoice = (u) => call("/api/v1/invoices", "POST", JSON.stringify({ order_ref: "INV-1", amount: 15000 }), { Authorization: `Bearer ${u.api}` });
const [status, inv] = await invoice(a);
assert.equal(status, 200, JSON.stringify(inv));
assert.equal((await invoice(a))[1].id, inv.id);
assert.notEqual((await invoice(b))[1].id, inv.id, "same order_ref, different accounts");

const notify = (u, event_id, secret = u.device) => {
  const now = Math.floor(Date.now() / 1000);
  const body = JSON.stringify({ event_id, package: "test.merchant", title: "Pembayaran", text: `Kamu menerima Rp${inv.total.toLocaleString("id-ID")}`, posted_at: now });
  return call("/api/listener/notify", "POST", body, { "X-R3X-Device": u.device.split(".")[0], "X-R3X-Timestamp": String(now), "X-R3X-Signature": createHmac("sha256", secret).update(`${now}.${body}`).digest("hex") });
};
assert.equal((await notify(a, "x", b.device))[0], 401);
await notify(b, "y");
assert.equal((await call(`/api/status/${inv.id}`))[1].status, "open", "other account must not pay it");
assert.equal((await notify(a, "z"))[1].matched, true);
assert.equal((await call(`/api/status/${inv.id}`))[1].status, "paid");
assert.ok(!(await web(b.cookie, "/api/me"))[1].invoices.some((i) => i.id === inv.id));
assert.equal((await fetch(`${base}/__scheduled?cron=*+*+*+*+*`)).status, 200);
const order = (ref) => call("/api/v1/invoices", "POST", JSON.stringify({ order_ref: ref, amount: 100 }), { Authorization: `Bearer ${a.api}` });
const totals = [];
for (let i = 0; i < 100; i++) totals.push((await order(`C-${i}`))[1].total);
assert.deepEqual(totals.sort((x, y) => x - y), Array.from({ length: 100 }, (_, i) => 101 + i));
assert.equal((await order("C-100"))[0], 503);
console.log("E2E multi-user OK");
