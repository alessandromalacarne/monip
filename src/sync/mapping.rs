use chrono::{DateTime, FixedOffset};

use crate::pluggy::PluggyTransaction;
use crate::validation::validate_date;

pub(super) fn clean_text(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn amount_to_cents(amount: f64) -> Option<i64> {
    if !amount.is_finite() {
        return None;
    }
    let scaled = amount * 100.0;
    let rounded = scaled.round();
    if (scaled - rounded).abs() > 0.01 {
        return None;
    }
    i64::try_from(rounded as i128).ok()
}

pub(super) fn supported_amount_cents(tx: &PluggyTransaction) -> Option<i64> {
    if tx.currency_code.as_deref() != Some("BRL") {
        return None;
    }
    amount_to_cents(tx.amount).filter(|cents| *cents != 0)
}

/// Pluggy dates are ISO-8601 UTC; the ledger date is the Brazilian (GMT-3)
/// calendar date, per Pluggy's own guidance. Brazil has no DST since 2019,
/// so a fixed -03:00 offset is the calendar rule this ledger already uses.
fn brazil_offset() -> Option<FixedOffset> {
    FixedOffset::east_opt(-3 * 60 * 60)
}

pub(super) fn today_in_brazil() -> String {
    let now = chrono::Utc::now();
    match brazil_offset() {
        Some(offset) => now.with_timezone(&offset).date_naive(),
        None => now.date_naive(),
    }
    .format("%Y-%m-%d")
    .to_string()
}

pub(super) fn pluggy_date(value: &str) -> Option<String> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        let offset = brazil_offset()?;
        return Some(parsed.with_timezone(&offset).format("%Y-%m-%d").to_string());
    }
    let prefix = value.get(..10)?;
    validate_date(prefix).ok()
}

pub(super) fn counterparty_name(tx: &PluggyTransaction) -> Option<String> {
    let raw = if tx.amount >= 0.0 {
        tx.payment_data
            .as_ref()
            .and_then(|data| data.payer.as_ref())
            .and_then(|payer| payer.name.as_deref())
    } else {
        tx.merchant
            .as_ref()
            .and_then(|merchant| merchant.name.as_deref())
            .or_else(|| {
                tx.payment_data
                    .as_ref()
                    .and_then(|data| data.receiver.as_ref())
                    .and_then(|receiver| receiver.name.as_deref())
            })
    }?;
    let cleaned = clean_text(raw);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

pub(super) fn description_for(tx: &PluggyTransaction, counterparty: &str) -> String {
    let description = clean_text(&tx.description);
    if !description.is_empty() {
        return description;
    }
    let method = tx
        .payment_data
        .as_ref()
        .and_then(|data| data.payment_method.as_deref())
        .or(tx.operation_type.as_deref())
        .map(clean_text)
        .filter(|method| !method.is_empty());
    match method {
        Some(method) => format!("{method} - {counterparty}"),
        None => counterparty.to_string(),
    }
}

/// Open Finance exposes the institution's own id (`providerId`), which stays
/// stable across reconnects; direct connections fall back to Pluggy's id.
pub(super) fn external_id(tx: &PluggyTransaction) -> String {
    tx.provider_id
        .as_deref()
        .map(clean_text)
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| tx.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pluggy::PaymentData;

    fn sample(amount: f64) -> PluggyTransaction {
        PluggyTransaction {
            id: "tx-1".to_string(),
            amount,
            ..Default::default()
        }
    }

    #[test]
    fn amount_to_cents_converts_exact_brl_amounts() {
        assert_eq!(amount_to_cents(100.00), Some(10000));
        assert_eq!(amount_to_cents(-25.90), Some(-2590));
        assert_eq!(amount_to_cents(212.45), Some(21245));
        assert_eq!(amount_to_cents(0.01), Some(1));
        assert_eq!(amount_to_cents(10.005), None);
        assert_eq!(amount_to_cents(f64::NAN), None);
    }

    #[test]
    fn pluggy_date_uses_brazilian_calendar_date() {
        assert_eq!(
            pluggy_date("2026-01-10T15:00:00.000Z"),
            Some("2026-01-10".to_string())
        );
        assert_eq!(
            pluggy_date("2026-01-10T01:00:00.000Z"),
            Some("2026-01-09".to_string())
        );
        assert_eq!(pluggy_date("2026-01-10"), Some("2026-01-10".to_string()));
        assert_eq!(pluggy_date("not-a-date"), None);
    }

    #[test]
    fn counterparty_comes_from_payer_for_credits_and_receiver_for_debits() {
        let mut credit = sample(50.0);
        credit.payment_data = Some(PaymentData {
            payer: Some(crate::pluggy::Party {
                name: Some("  Ana   Souza ".to_string()),
            }),
            receiver: Some(crate::pluggy::Party {
                name: Some("Wrong Side".to_string()),
            }),
            payment_method: None,
        });
        assert_eq!(counterparty_name(&credit), Some("Ana Souza".to_string()));

        let mut debit = sample(-20.0);
        debit.payment_data = Some(PaymentData {
            payer: Some(crate::pluggy::Party {
                name: Some("Wrong Side".to_string()),
            }),
            receiver: Some(crate::pluggy::Party {
                name: Some("Padaria".to_string()),
            }),
            payment_method: None,
        });
        assert_eq!(counterparty_name(&debit), Some("Padaria".to_string()));
        assert_eq!(counterparty_name(&sample(-20.0)), None);
    }

    #[test]
    fn description_falls_back_to_method_and_counterparty() {
        let mut tx = sample(-20.0);
        tx.payment_data = Some(PaymentData {
            payer: None,
            receiver: None,
            payment_method: Some("PIX".to_string()),
        });
        assert_eq!(description_for(&tx, "Padaria"), "PIX - Padaria");

        tx.description = "  Compra   mercado  ".to_string();
        assert_eq!(description_for(&tx, "Padaria"), "Compra mercado");
    }

    #[test]
    fn external_id_prefers_provider_id() {
        let mut tx = sample(10.0);
        assert_eq!(external_id(&tx), "tx-1");
        tx.provider_id = Some("prov-9".to_string());
        assert_eq!(external_id(&tx), "prov-9");
    }
}
