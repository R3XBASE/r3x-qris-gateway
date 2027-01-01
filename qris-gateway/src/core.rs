// Rust, pure logic (host + wasm32): QRIS TLV/CRC, notification parsing, signatures.
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub fn crc16(data: &[u8]) -> u16 {
    data.iter().fold(0xFFFF, |mut crc, &b| {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
        crc
    })
}

fn parse_tlv(s: &str) -> Option<Vec<(&str, &str)>> {
    let mut out = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        let tag = rest.get(0..2)?;
        let len: usize = rest.get(2..4)?.parse().ok()?;
        out.push((tag, rest.get(4..4 + len)?));
        rest = &rest[4 + len..];
    }
    Some(out)
}

/// Turns a static merchant QRIS into a dynamic one carrying `amount` rupiah.
pub fn make_dynamic(qris: &str, amount: u64) -> Result<String, &'static str> {
    let qris = qris.trim();
    if !qris.is_ascii() || qris.len() < 20 || qris.len() > 512 {
        return Err("panjang/karakter QRIS tidak valid");
    }
    let (body, crc) = qris.split_at(qris.len() - 4);
    if !body.ends_with("6304") || u16::from_str_radix(crc, 16) != Ok(crc16(body.as_bytes())) {
        return Err("CRC QRIS salah");
    }
    let tags = parse_tlv(qris).ok_or("struktur TLV rusak")?;
    if tags.first() != Some(&("00", "01")) || !tags.iter().any(|t| t.0 == "58") {
        return Err("bukan QRIS/EMV");
    }
    if amount == 0 || amount > 10_000_000 {
        return Err("nominal di luar 1..10.000.000");
    }
    let mut out = String::new();
    let mut push = |tag: &str, value: &str| out.push_str(&format!("{tag}{:02}{value}", value.len()));
    for (tag, value) in tags {
        match tag {
            "01" => push("01", "12"),
            "54" | "55" | "56" | "57" | "63" => {}
            "58" => {
                push("54", &amount.to_string());
                push("58", value);
            }
            _ => push(tag, value),
        }
    }
    out.push_str("6304");
    let crc = crc16(out.as_bytes());
    out.push_str(&format!("{crc:04X}"));
    Ok(out)
}

/// Incoming-payment amount from a notification; None for anything that is not clearly money in.
pub fn parse_amount(text: &str) -> Option<u64> {
    let low = text.to_lowercase();
    const IN: [&str; 6] = ["diterima", "menerima", "terima", "masuk", "berhasil dibayar", "received"];
    const OUT: [&str; 8] = ["gagal", "refund", "dikembalikan", "penarikan", "tarik", "transfer ke", "pembayaran ke", "kamu membayar"];
    if !IN.iter().any(|w| low.contains(w)) || OUT.iter().any(|w| low.contains(w)) {
        return None;
    }
    let mut found = Vec::new();
    for marker in ["rp", "idr"] {
        for (at, _) in low.match_indices(marker) {
            if low[..at].chars().next_back().is_some_and(char::is_alphabetic) {
                continue;
            }
            let rest = low[at + marker.len()..].trim_start_matches(['.', ' ', '\u{a0}']);
            let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(rest.len());
            let mut number = rest[..end].trim_end_matches(['.', ',']);
            // drop a two-digit decimal tail: "12.345,00" or "12,345.00"
            let b = number.as_bytes();
            if b.len() > 3 && matches!(b[b.len() - 3], b'.' | b',') {
                number = &number[..b.len() - 3];
            }
            let digits: String = number.chars().filter(char::is_ascii_digit).collect();
            if let Ok(v) = digits.parse::<u64>() {
                found.push(v);
            }
        }
    }
    found.dedup();
    // two different amounts (e.g. payment + balance) is ambiguous: leave it for manual review
    match found.as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}

/// Tag 59 of the payload, shown to the payer.
pub fn merchant_name(qris: &str) -> String {
    parse_tlv(qris).and_then(|t| t.iter().find(|x| x.0 == "59").map(|x| x.1.to_string())).unwrap_or_default()
}

pub fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn sign(secret: &str, message: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac accepts any key");
    mac.update(message.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub fn verify(secret: &str, message: &str, signature: &str) -> bool {
    let Ok(sig) = hex::decode(signature) else { return false };
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac accepts any key");
    mac.update(message.as_bytes());
    mac.verify_slice(&sig).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        let body = "00020101021126200016ID.CO.EXAMPLE.WW5802ID5904TOKO6007JAKARTA6304";
        format!("{body}{:04X}", crc16(body.as_bytes()))
    }

    #[test]
    fn crc_known_vector() {
        assert_eq!(crc16(b"123456789"), 0x29B1);
    }

    #[test]
    fn dynamic_qris() {
        let d = make_dynamic(&sample(), 15123).unwrap();
        assert!(d.contains("010212") && d.contains("5405151235802ID"));
        assert_eq!(u16::from_str_radix(&d[d.len() - 4..], 16).unwrap(), crc16(d[..d.len() - 4].as_bytes()));
        assert!(make_dynamic(&sample().replace("TOKO", "TOKA"), 1).is_err());
    }

    #[test]
    fn amounts() {
        assert_eq!(parse_amount("Kamu menerima Rp15.123 dari BUDI"), Some(15123));
        assert_eq!(parse_amount("Pembayaran diterima IDR 15,123.00"), Some(15123));
        assert_eq!(parse_amount("Dana masuk Rp 99.001,00."), Some(99001));
        assert_eq!(parse_amount("Transfer ke BUDI Rp15.000 berhasil diterima"), None);
        assert_eq!(parse_amount("Diterima Rp15.000. Saldo Rp90.000"), None);
        assert_eq!(parse_amount("Promo cashback Rp10.000"), None);
    }

    #[test]
    fn name_and_escape() {
        assert_eq!(merchant_name(&sample()), "TOKO");
        assert_eq!(html_escape("<a&\">"), "&lt;a&amp;&quot;&gt;");
    }

    #[test]
    fn signatures() {
        let s = sign("k", "1.{}");
        assert!(verify("k", "1.{}", &s) && !verify("x", "1.{}", &s));
    }
}
