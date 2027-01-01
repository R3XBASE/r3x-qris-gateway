// Rust, Cloudflare Worker (wasm32-unknown-unknown): QRIS static->dynamic gateway on D1.
pub mod core;
mod account;

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use serde_json::{json, Value};
use worker::wasm_bindgen::JsValue;
use worker::*;

const DAILY_MAX: f64 = 200.0;
const CODES: i64 = 100; // unique code 1..=CODES added to the amount
const TTL: i64 = 10 * 60;
const GRACE: i64 = 10 * 60; // late notifications still match; the total stays reserved
const SKEW: i64 = 300;
const HOOK_MAX: i64 = 8;

#[derive(Deserialize, Serialize)]
struct Invoice {
    id: String,
    user_id: String,
    order_ref: String,
    provider: String,
    amount: i64,
    total: i64,
    qris: String,
    status: String,
    callback_url: Option<String>,
    created_at: i64,
    expires_at: i64,
    paid_at: Option<i64>,
    hook_tries: i64,
    hook_done: i64,
}

#[derive(Deserialize)]
struct NewInvoice {
    order_ref: String,
    amount: i64,
    provider: Option<String>,
    callback_url: Option<String>,
}

#[derive(Deserialize)]
struct Notice {
    event_id: String,
    package: String,
    title: String,
    text: String,
    posted_at: i64,
}

#[derive(Deserialize, Serialize)]
struct Merchant {
    provider: String,
    qris: String,
    package: String,
}

pub(crate) fn now() -> i64 {
    (Date::now().as_millis() / 1000) as i64
}

pub(crate) fn s(v: &str) -> JsValue {
    JsValue::from_str(v)
}

pub(crate) fn n(v: i64) -> JsValue {
    JsValue::from_f64(v as f64)
}

pub(crate) fn fail(status: u16, message: &str) -> Result<Response> {
    Ok(Response::from_json(&json!({ "ok": false, "error": message }))?.with_status(status))
}

pub(crate) fn secret(env: &Env, name: &str) -> Option<String> {
    env.secret(name).ok().map(|v| v.to_string()).filter(|v| v.len() >= 16)
}

async fn find_ref(db: &D1Database, user: &str, order_ref: &str) -> Result<Option<Invoice>> {
    db.prepare("SELECT * FROM invoices WHERE user_id=?1 AND order_ref=?2").bind(&[s(user), s(order_ref)])?.first::<Invoice>(None).await
}

async fn find(db: &D1Database, column: &str, value: &str) -> Result<Option<Invoice>> {
    db.prepare(format!("SELECT * FROM invoices WHERE {column} = ?1"))
        .bind(&[s(value)])?
        .first::<Invoice>(None)
        .await
}

fn view(inv: &Invoice, origin: &str) -> Value {
    let status = if inv.status == "open" && now() > inv.expires_at { "expired" } else { inv.status.as_str() };
    json!({
        "ok": true, "id": inv.id, "order_ref": inv.order_ref, "provider": inv.provider,
        "amount": inv.amount, "total": inv.total, "status": status, "expires_at": inv.expires_at,
        "paid_at": inv.paid_at, "qris": inv.qris, "pay_url": format!("{origin}/pay/{}", inv.id),
    })
}

pub(crate) async fn create_invoice(mut req: Request, env: &Env, origin: &str, user: &str) -> Result<Response> {
    let Ok(input) = req.json::<NewInvoice>().await else { return fail(400, "JSON tidak valid") };
    if input.order_ref.is_empty() || input.order_ref.len() > 80 || !(1..=9_999_000).contains(&input.amount) {
        return fail(400, "order_ref 1..80 karakter, amount 1..9999000");
    }
    if input.callback_url.as_deref().is_some_and(|u| !u.starts_with("https://") || u.len() > 300) {
        return fail(400, "callback_url harus https");
    }
    let db = env.d1("DB")?;
    if let Some(old) = find_ref(&db, user, &input.order_ref).await? {
        if old.amount != input.amount {
            return fail(409, "order_ref sudah dipakai dengan nominal lain");
        }
        return Response::from_json(&view(&old, origin));
    }
    // one account must not eat the shared free quota
    let used = db.prepare("SELECT COUNT(*) AS c FROM invoices WHERE user_id=?1 AND created_at>?2")
        .bind(&[s(user), n(now() - 86400)])?.first::<f64>(Some("c")).await?.unwrap_or(0.0);
    if used >= DAILY_MAX {
        return fail(429, "batas 200 invoice per 24 jam tercapai");
    }
    let merchants = db.prepare("SELECT * FROM merchants WHERE user_id=?1 ORDER BY provider").bind(&[s(user)])?.all().await?.results::<Merchant>()?;
    let Some(m) = merchants.iter().find(|m| input.provider.as_ref().is_none_or(|p| *p == m.provider)) else {
        return fail(422, "merchant QRIS belum dikonfigurasi");
    };
    let mut raw = [0u8; 16];
    getrandom::getrandom(&mut raw).map_err(|_| Error::RustError("rng".into()))?;
    let id = hex::encode(raw);
    let t = now();
    for attempt in 0..3usize {
        let taken = db
            .prepare("SELECT total FROM invoices WHERE user_id=?1 AND status='open' AND total>?2 AND total<=?3")
            .bind(&[s(user), n(input.amount), n(input.amount + CODES)])?
            .all()
            .await?
            .results::<Value>()?;
        let taken: Vec<i64> = taken.iter().filter_map(|r| r["total"].as_f64()).map(|v| v as i64).collect();
        let free: Vec<i64> = (input.amount + 1..=input.amount + CODES).filter(|v| !taken.contains(v)).collect();
        if free.is_empty() {
            break;
        }
        let total = free[(usize::from(u16::from_le_bytes([raw[0], raw[1]])) + attempt) % free.len()];
        let qris = match core::make_dynamic(&m.qris, total as u64) {
            Ok(q) => q,
            Err(e) => return fail(422, e),
        };
        let done = db
            .prepare("INSERT OR IGNORE INTO invoices (id,order_ref,provider,amount,total,qris,callback_url,created_at,expires_at,user_id) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)")
            .bind(&[
                s(&id), s(&input.order_ref), s(&m.provider), n(input.amount), n(total), s(&qris),
                input.callback_url.as_deref().map_or(JsValue::NULL, s), n(t), n(t + TTL), s(user),
            ])?
            .run()
            .await?;
        if done.meta()?.and_then(|x| x.changes).unwrap_or(0) == 1 {
            let inv = find(&db, "id", &id).await?.ok_or(Error::RustError("insert".into()))?;
            return Response::from_json(&view(&inv, origin));
        }
        if let Some(old) = find_ref(&db, user, &input.order_ref).await? {
            return Response::from_json(&view(&old, origin));
        }
    }
    fail(503, "kode unik penuh, coba lagi")
}

async fn send_hook(db: &D1Database, inv: &Invoice) -> Result<()> {
    let Some(url) = inv.callback_url.as_deref() else { return Ok(()) };
    let Some(key) = db.prepare("SELECT webhook_secret FROM users WHERE id=?1").bind(&[s(&inv.user_id)])?.first::<String>(Some("webhook_secret")).await? else {
        return Ok(());
    };
    let t = now();
    let body = json!({ "event": "invoice.paid", "id": inv.id, "order_ref": inv.order_ref,
        "amount": inv.amount, "total": inv.total, "paid_at": inv.paid_at })
    .to_string();
    let headers = Headers::new();
    headers.set("Content-Type", "application/json")?;
    headers.set("X-R3X-Timestamp", &t.to_string())?;
    headers.set("X-R3X-Signature", &core::sign(&key, &format!("{t}.{body}")))?;
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(headers)
        .with_body(Some(s(&body)))
        .with_redirect(RequestRedirect::Manual);
    let ok = match Fetch::Request(Request::new_with_init(url, &init)?).send().await {
        Ok(r) => (200..300).contains(&r.status_code()),
        Err(_) => false,
    };
    db.prepare("UPDATE invoices SET hook_done=?1, hook_tries=hook_tries+1, hook_next=?2 WHERE id=?3")
        .bind(&[n(ok.into()), n(t + (30 << inv.hook_tries.clamp(0, 10))), s(&inv.id)])?
        .run()
        .await?;
    Ok(())
}

async fn listener(mut req: Request, env: &Env, ping: bool) -> Result<Response> {
    let user = req.headers().get("X-R3X-Device")?.unwrap_or_default();
    let db = env.d1("DB")?;
    let Some(key) = db.prepare("SELECT device_secret FROM users WHERE id=?1").bind(&[s(&user)])?.first::<String>(Some("device_secret")).await? else {
        return fail(401, "kunci perangkat tidak dikenal");
    };
    let ts = req.headers().get("X-R3X-Timestamp")?.unwrap_or_default();
    let sig = req.headers().get("X-R3X-Signature")?.unwrap_or_default();
    let body = req.text().await?;
    if body.len() > 4096 || (now() - ts.parse::<i64>().unwrap_or(0)).abs() > SKEW {
        return fail(401, "timestamp di luar toleransi (cek jam HP)");
    }
    if !core::verify(&key, &format!("{ts}.{body}"), &sig) {
        return fail(401, "signature salah");
    }
    db.prepare("UPDATE users SET last_seen=?1 WHERE id=?2").bind(&[n(now()), s(&user)])?.run().await?;
    if ping {
        return Response::from_json(&json!({ "ok": true }));
    }
    let Ok(note) = serde_json::from_str::<Notice>(&body) else { return fail(400, "JSON tidak valid") };
    let text = format!("{} {}", note.title, note.text);
    let merchants = db.prepare("SELECT * FROM merchants WHERE user_id=?1").bind(&[s(&user)])?.all().await?.results::<Merchant>()?;
    let amount = core::parse_amount(&text).map(|a| a as i64);
    db.prepare("INSERT OR IGNORE INTO events (id,package,body,amount,posted_at,received_at,user_id) VALUES (?1,?2,?3,?4,?5,?6,?7)")
        .bind(&[s(&note.event_id), s(&note.package), s(&text), amount.map_or(JsValue::NULL, n), n(note.posted_at), n(now()), s(&user)])?
        .run()
        .await?;
    let providers: Vec<&Merchant> = merchants.iter().filter(|m| (m.package.is_empty() || m.package == note.package)).collect();
    let (Some(total), false) = (amount, providers.is_empty()) else {
        return Response::from_json(&json!({ "ok": true, "matched": false }));
    };
    for m in providers {
        // the event can settle one invoice only, even if the phone re-sends it
        let paid = db
            .prepare("UPDATE invoices SET status='paid', paid_at=?1 WHERE status='open' AND total=?2 AND provider=?3 AND ?1>=created_at-60 AND ?1<=expires_at AND NOT EXISTS (SELECT 1 FROM events WHERE user_id=?5 AND id=?4 AND invoice_id IS NOT NULL) AND user_id=?5 RETURNING *")
            .bind(&[n(note.posted_at), n(total), s(&m.provider), s(&note.event_id), s(&user)])?
            .first::<Invoice>(None)
            .await?;
        if let Some(inv) = paid {
            db.prepare("UPDATE events SET invoice_id=?1 WHERE id=?2 AND user_id=?3").bind(&[s(&inv.id), s(&note.event_id), s(&user)])?.run().await?;
            send_hook(&db, &inv).await?;
            return Response::from_json(&json!({ "ok": true, "matched": true }));
        }
    }
    Response::from_json(&json!({ "ok": true, "matched": false }))
}

fn page(html: String) -> Result<Response> {
    let res = Response::from_html(html.replace("/*ui*/", include_str!("../web/ui.css")))?;
    res.headers().set("Content-Security-Policy", "default-src 'self'; script-src 'self' 'unsafe-inline' https://cdn.jsdelivr.net; style-src 'unsafe-inline' https://fonts.googleapis.com; font-src https://fonts.gstatic.com; img-src 'self' blob: data:; frame-ancestors 'none'")?;
    res.headers().set("Referrer-Policy", "no-referrer")?;
    res.headers().set("Cache-Control", "no-store")?;
    Ok(res)
}

/// Creates missing tables once per isolate, so a dashboard deploy needs no SQL step.
async fn ensure_schema(env: &Env) -> Result<()> {
    static READY: AtomicBool = AtomicBool::new(false);
    if READY.load(Ordering::Relaxed) {
        return Ok(());
    }
    let db = env.d1("DB")?;
    let sql: String = include_str!("schema.sql").lines().filter(|l| !l.starts_with("--")).collect::<Vec<_>>().join("\n");
    let statements = sql.split(';').map(str::trim).filter(|q| !q.is_empty()).map(|q| db.prepare(q)).collect();
    db.batch(statements).await?;
    READY.store(true, Ordering::Relaxed);
    Ok(())
}

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let path = req.path();
    let result = match path.starts_with("/api/") || path.starts_with("/pay/") {
        true => match ensure_schema(&env).await {
            Ok(()) => route(req, env).await,
            Err(e) => Err(e),
        },
        false => route(req, env).await,
    };
    result.or_else(|e| {
        // always answer in JSON, the cause goes to the Worker log
        console_error!("{path}: {e}");
        fail(500, "database/server error, cek binding D1 bernama DB dan log Worker")
    })
}

async fn route(mut_req: Request, env: Env) -> Result<Response> {
    let url = mut_req.url()?;
    let (path, origin) = (url.path().to_string(), url.origin().ascii_serialization());
    let method = mut_req.method();
    if method == Method::Get && path == "/" {
        return page(include_str!("../web/app.html").into());
    }
    if method == Method::Get && path == "/docs" {
        return page(include_str!("../web/docs.html").into());
    }
    if method == Method::Get && path == "/download/apk" {
        // GitHub resolves "latest" itself, so a new release needs no redeploy
        let repo = env.var("GITHUB_REPO").map(|v| v.to_string()).unwrap_or_default();
        if repo.split('/').filter(|p| !p.is_empty()).count() != 2 {
            return fail(404, "APK belum tersedia: GITHUB_REPO belum diisi di wrangler.toml");
        }
        return Response::redirect(Url::parse(&format!("https://github.com/{repo}/releases/latest/download/r3x-listener.apk"))?);
    }
    if method == Method::Post && path == "/api/listener/notify" {
        return listener(mut_req, &env, false).await;
    }
    if method == Method::Post && path == "/api/listener/ping" {
        return listener(mut_req, &env, true).await;
    }
    if path == "/api/listener/login" || path.starts_with("/api/auth/") || path.starts_with("/api/me") {
        return account::handle(mut_req, &env, &path, &origin).await;
    }
    if method == Method::Post && path == "/api/v1/invoices" {
        let Some(user) = account::api_user(&mut_req, &env).await? else { return fail(401, "API key salah") };
        return create_invoice(mut_req, &env, &origin, &user).await;
    }
    if method == Method::Get {
        let db = env.d1("DB")?;
        if let Some(id) = path.strip_prefix("/pay/") {
            let Some(inv) = find(&db, "id", id).await? else { return fail(404, "invoice tidak ada") };
            let svg = qrcode::QrCode::new(inv.qris.as_bytes())
                .map_err(|_| Error::RustError("qr".into()))?
                .render::<qrcode::render::svg::Color>()
                .min_dimensions(280, 280)
                .build();
            return page(include_str!("../web/pay.html")
                .replace("{{QR}}", &svg)
                .replace("{{NAME}}", &core::html_escape(&core::merchant_name(&inv.qris)))
                .replace("{{ID}}", &inv.id)
                .replace("{{TOTAL}}", &inv.total.to_string()));
        }
        // the 128-bit invoice id is the capability for the public status
        if let Some(id) = path.strip_prefix("/api/status/") {
            let Some(inv) = find(&db, "id", id).await? else { return fail(404, "invoice tidak ada") };
            let v = view(&inv, &origin);
            return Response::from_json(&json!({ "status": v["status"], "expires_at": inv.expires_at, "now": now() }));
        }
    }
    fail(404, "tidak ditemukan")
}

#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    let run = async {
        let db = env.d1("DB")?;
        let t = now();
        db.prepare("UPDATE invoices SET status='expired' WHERE status='open' AND expires_at < ?1").bind(&[n(t - GRACE)])?.run().await?;
        db.prepare("DELETE FROM events WHERE received_at < ?1").bind(&[n(t - 30 * 86400)])?.run().await?;
        db.prepare("DELETE FROM sessions WHERE expires_at < ?1").bind(&[n(t)])?.run().await?;
        db.prepare("DELETE FROM attempts WHERE reset_at < ?1").bind(&[n(t)])?.run().await?;
        let due = db
            .prepare("SELECT * FROM invoices WHERE status='paid' AND hook_done=0 AND callback_url IS NOT NULL AND hook_tries < ?1 AND hook_next <= ?2 ORDER BY hook_next LIMIT 15")
            .bind(&[n(HOOK_MAX), n(t)])?
            .all()
            .await?
            .results::<Invoice>()?;
        for inv in &due {
            send_hook(&db, inv).await?;
        }
        Ok::<(), Error>(())
    };
    if let Err(e) = run.await {
        console_error!("cron: {e}");
    }
}
