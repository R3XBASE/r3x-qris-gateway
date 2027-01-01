// Rust, Worker: accounts, sessions and the per-user dashboard API.
use crate::{core, create_invoice, fail, n, now, s, secret, Merchant};
use serde::Deserialize;
use serde_json::{json, Value};
use worker::*;

const SESSION: i64 = 7 * 86400;

#[derive(Deserialize)]
struct Login {
    email: String,
    /// PBKDF2(password) computed in the browser: the free plan's CPU limit rules out doing it here.
    key: String,
}

#[derive(Deserialize)]
struct User {
    id: String,
    salt: String,
    pass_hash: String,
}

fn random() -> Result<String> {
    let mut raw = [0u8; 24];
    getrandom::getrandom(&mut raw).map_err(|_| Error::RustError("rng".into()))?;
    Ok(hex::encode(raw))
}

fn digest(value: &str) -> String {
    core::sign("r3x-token", value)
}

async fn allowed(db: &D1Database, key: &str, max: f64, window: i64) -> Result<bool> {
    let t = now();
    let count = db
        .prepare("INSERT INTO attempts (key,count,reset_at) VALUES (?1,1,?2) ON CONFLICT(key) DO UPDATE SET count=CASE WHEN reset_at<=?3 THEN 1 ELSE count+1 END, reset_at=CASE WHEN reset_at<=?3 THEN ?2 ELSE reset_at END RETURNING count")
        .bind(&[s(key), n(t + window), n(t)])?
        .first::<f64>(Some("count"))
        .await?;
    Ok(count.is_some_and(|c| c <= max))
}

pub async fn api_user(req: &Request, env: &Env) -> Result<Option<String>> {
    let header = req.headers().get("Authorization")?.unwrap_or_default();
    let Some(key) = header.strip_prefix("Bearer ") else { return Ok(None) };
    env.d1("DB")?.prepare("SELECT id FROM users WHERE api_hash=?1").bind(&[s(&digest(key))])?.first::<String>(Some("id")).await
}

fn cookie_token(req: &Request) -> Result<String> {
    let header = req.headers().get("Cookie")?.unwrap_or_default();
    Ok(header.split(';').filter_map(|p| p.trim().strip_prefix("r3x=")).next().unwrap_or_default().to_string())
}

fn with_cookie(body: Value, token: &str, age: i64) -> Result<Response> {
    let res = Response::from_json(&body)?;
    res.headers().set("Set-Cookie", &format!("r3x={token}; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age={age}"))?;
    Ok(res)
}

async fn start_session(db: &D1Database, user: &str, mut body: Value) -> Result<Response> {
    let token = random()?;
    db.prepare("INSERT INTO sessions (token_hash,user_id,expires_at) VALUES (?1,?2,?3)")
        .bind(&[s(&digest(&token)), s(user), n(now() + SESSION)])?
        .run()
        .await?;
    body["ok"] = json!(true);
    with_cookie(body, &token, SESSION)
}

pub async fn handle(mut req: Request, env: &Env, path: &str, origin: &str) -> Result<Response> {
    let method = req.method();
    // a cross-site form cannot set a custom header
    if method != Method::Get && req.headers().get("X-R3X")?.as_deref() != Some("1") {
        return fail(403, "header X-R3X wajib");
    }
    let db = env.d1("DB")?;
    if method == Method::Post && (path == "/api/auth/register" || path == "/api/auth/login" || path == "/api/listener/login") {
        let Some(pepper) = secret(env, "AUTH_PEPPER") else { return fail(503, "AUTH_PEPPER belum diset") };
        let Ok(input) = req.json::<Login>().await else { return fail(400, "JSON tidak valid") };
        let email = input.email.trim().to_lowercase();
        if email.len() > 120 || !email.contains('@') || input.key.len() != 64 {
            return fail(400, "email atau password tidak valid");
        }
        let ip = req.headers().get("CF-Connecting-IP")?.unwrap_or_default();
        let registering = path.ends_with("register");
        let ok = if registering {
            allowed(&db, &format!("reg:{ip}"), 5.0, 3600).await?
        } else {
            allowed(&db, &format!("ip:{ip}"), 20.0, 900).await? && allowed(&db, &format!("mail:{email}"), 10.0, 900).await?
        };
        if !ok {
            return fail(429, "terlalu banyak percobaan, coba lagi nanti");
        }
        if registering {
            let (id, salt, api) = (random()?, random()?, format!("r3x_{}", random()?));
            let device = format!("{id}.{}", random()?);
            let hash = core::sign(&pepper, &format!("{salt}{}", input.key));
            let done = db
                .prepare("INSERT OR IGNORE INTO users (id,email,salt,pass_hash,api_hash,device_secret,webhook_secret) VALUES (?1,?2,?3,?4,?5,?6,?7)")
                .bind(&[s(&id), s(&email), s(&salt), s(&hash), s(&digest(&api)), s(&device), s(&random()?)])?
                .run()
                .await?;
            if done.meta()?.and_then(|m| m.changes).unwrap_or(0) == 0 {
                return fail(409, "email sudah terdaftar");
            }
            return start_session(&db, &id, json!({ "api_key": api })).await;
        }
        let user = db.prepare("SELECT id,salt,pass_hash FROM users WHERE email=?1").bind(&[s(&email)])?.first::<User>(None).await?;
        return match user {
            Some(u) if core::verify(&pepper, &format!("{}{}", u.salt, input.key), &u.pass_hash) => {
                if path == "/api/listener/login" {
                    let device = db.prepare("SELECT device_secret FROM users WHERE id=?1").bind(&[s(&u.id)])?.first::<String>(Some("device_secret")).await?;
                    return Response::from_json(&json!({ "ok": true, "device": device }));
                }
                start_session(&db, &u.id, json!({})).await
            }
            _ => fail(401, "email atau password salah"),
        };
    }

    let token = digest(&cookie_token(&req)?);
    let user = db.prepare("SELECT user_id FROM sessions WHERE token_hash=?1 AND expires_at>?2")
        .bind(&[s(&token), n(now())])?
        .first::<String>(Some("user_id"))
        .await?;
    let Some(user) = user else { return fail(401, "silakan masuk") };
    let mine = |sql: &str| db.prepare(sql).bind(&[s(&user)]);
    match (method, path) {
        (Method::Get, "/api/me") => {
            let me = mine("SELECT email,device_secret,webhook_secret,last_seen FROM users WHERE id=?1")?.first::<Value>(None).await?;
            let merchants = mine("SELECT provider,package FROM merchants WHERE user_id=?1")?.all().await?.results::<Value>()?;
            let invoices = mine("SELECT id,order_ref,provider,total,status,created_at,expires_at,hook_done FROM invoices WHERE user_id=?1 ORDER BY created_at DESC LIMIT 50")?.all().await?.results::<Value>()?;
            let events = mine("SELECT package,body,amount,invoice_id FROM events WHERE user_id=?1 ORDER BY received_at DESC LIMIT 20")?.all().await?.results::<Value>()?;
            // days are counted in WIB (UTC+7)
            let days = mine("SELECT CAST((paid_at+25200)/86400 AS INTEGER) AS day, SUM(total) AS sum, COUNT(*) AS count FROM invoices WHERE user_id=?1 AND status='paid' AND paid_at>CAST(strftime('%s','now') AS INTEGER)-691200 GROUP BY day")?.all().await?.results::<Value>()?;
            Response::from_json(&json!({ "ok": true, "days": days, "me": me, "merchants": merchants, "invoices": invoices, "events": events, "now": now() }))
        }
        (Method::Put, "/api/me/merchant") => {
            let Ok(m) = req.json::<Merchant>().await else { return fail(400, "JSON tidak valid") };
            if !["dana", "gopay", "shopeepay", "lainnya"].contains(&m.provider.as_str()) || m.package.len() > 150 {
                return fail(400, "provider/package tidak valid");
            }
            // an empty QRIS keeps the saved one, so the package can be filled in later
            if m.qris.trim().is_empty() {
                let done = db.prepare("UPDATE merchants SET package=?1 WHERE user_id=?2 AND provider=?3")
                    .bind(&[s(m.package.trim()), s(&user), s(&m.provider)])?.run().await?;
                return match done.meta()?.and_then(|x| x.changes) {
                    Some(1) => Response::from_json(&json!({ "ok": true })),
                    _ => fail(400, "unggah QRIS dulu"),
                };
            }
            if let Err(e) = core::make_dynamic(&m.qris, 1) {
                return fail(400, e);
            }
            db.prepare("INSERT OR REPLACE INTO merchants (user_id,provider,qris,package) VALUES (?1,?2,?3,?4)")
                .bind(&[s(&user), s(&m.provider), s(m.qris.trim()), s(m.package.trim())])?
                .run()
                .await?;
            Response::from_json(&json!({ "ok": true }))
        }
        (Method::Post, "/api/me/invoices") => create_invoice(req, env, origin, &user).await,
        (Method::Post, "/api/me/apikey") => {
            let api = format!("r3x_{}", random()?);
            db.prepare("UPDATE users SET api_hash=?1 WHERE id=?2").bind(&[s(&digest(&api)), s(&user)])?.run().await?;
            Response::from_json(&json!({ "ok": true, "api_key": api }))
        }
        (Method::Post, "/api/me/logout") => {
            db.prepare("DELETE FROM sessions WHERE token_hash=?1").bind(&[s(&token)])?.run().await?;
            with_cookie(json!({ "ok": true }), "", 0)
        }
        _ => fail(404, "tidak ditemukan"),
    }
}
