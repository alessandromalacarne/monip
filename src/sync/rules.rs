use crate::pluggy::PluggyTransaction;

use super::mapping::{clean_text, counterparty_name};

/// Where an imported transaction's opposite leg lands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ImportTarget {
    External(String),
    /// A savings bucket inside the synced wallet. The name is the
    /// bucket's name as the bank spells it in the description.
    Savings(String),
}

impl ImportTarget {
    pub(super) fn name(&self) -> &str {
        match self {
            Self::External(name) | Self::Savings(name) => name,
        }
    }
}

#[derive(Clone, Copy)]
enum Sign {
    Negative,
    Positive,
    Any,
}

#[derive(Clone, Copy)]
enum TargetKind {
    External,
    Savings,
}

#[derive(Clone, Copy)]
enum NameSource {
    /// Everything after the prefix is the account name.
    Remainder,
    /// The whole description is the account name.
    Whole,
}

/// One row of a bank's description pack: a literal prefix of the
/// cleaned description, the amount sign it is only valid for, where
/// the money went, and where the account name comes from.
#[derive(Clone, Copy)]
struct DescriptionRule {
    prefix: &'static str,
    sign: Sign,
    target: TargetKind,
    name: NameSource,
}

/// Mercado Pago (via Meu Pluggy) exposes no structured counterparty;
/// everything below is recovered from its description templates.
const MERCADO_PAGO_RULES: &[DescriptionRule] = &[
    DescriptionRule {
        prefix: "Dinheiro reservado ",
        sign: Sign::Negative,
        target: TargetKind::Savings,
        name: NameSource::Remainder,
    },
    DescriptionRule {
        prefix: "Dinheiro retirado ",
        sign: Sign::Positive,
        target: TargetKind::Savings,
        name: NameSource::Remainder,
    },
    DescriptionRule {
        prefix: "Pix enviado ",
        sign: Sign::Any,
        target: TargetKind::External,
        name: NameSource::Remainder,
    },
    DescriptionRule {
        prefix: "Pix recebido ",
        sign: Sign::Any,
        target: TargetKind::External,
        name: NameSource::Remainder,
    },
    DescriptionRule {
        prefix: "Transferência Pix recebida ",
        sign: Sign::Any,
        target: TargetKind::External,
        name: NameSource::Remainder,
    },
    DescriptionRule {
        prefix: "Transferência recebida ",
        sign: Sign::Any,
        target: TargetKind::External,
        name: NameSource::Remainder,
    },
    DescriptionRule {
        prefix: "Transferência enviada ",
        sign: Sign::Any,
        target: TargetKind::External,
        name: NameSource::Remainder,
    },
    DescriptionRule {
        prefix: "Transferência cancelada ",
        sign: Sign::Any,
        target: TargetKind::External,
        name: NameSource::Remainder,
    },
    DescriptionRule {
        prefix: "Pagamento ",
        sign: Sign::Any,
        target: TargetKind::External,
        name: NameSource::Remainder,
    },
    DescriptionRule {
        prefix: "Compra de ",
        sign: Sign::Any,
        target: TargetKind::External,
        name: NameSource::Remainder,
    },
    DescriptionRule {
        prefix: "Rendimentos",
        sign: Sign::Any,
        target: TargetKind::External,
        name: NameSource::Whole,
    },
    DescriptionRule {
        prefix: "Depósito de dinheiro",
        sign: Sign::Any,
        target: TargetKind::External,
        name: NameSource::Whole,
    },
];

/// Ordered rule packs, one per connector. First match wins; adding a
/// bank is adding a pack here, never touching the engine below.
const DESCRIPTION_RULES: &[&[DescriptionRule]] = &[MERCADO_PAGO_RULES];

/// Classifies a transaction into its import target, in precedence
/// order: savings rules first (internal moves are the one thing
/// structured data cannot express, and some connectors provide
/// nothing else), then the structured Pluggy counterparty, then the
/// remaining description rules. `Err(())` means a savings rule
/// prefix matched with the wrong amount sign — the description
/// claims a savings move the money direction contradicts, so the
/// row is skipped instead of guessing. `Ok(None)` means no rule and
/// no structured counterparty matched.
pub(super) fn import_target(tx: &PluggyTransaction) -> Result<Option<ImportTarget>, ()> {
    let description = clean_text(&tx.description);
    if let Some(target) = match_rules(tx, &description, true)? {
        return Ok(Some(target));
    }
    if let Some(name) = counterparty_name(tx) {
        return Ok(Some(ImportTarget::External(name)));
    }
    match_rules(tx, &description, false)
}

/// Best-effort target name for skip reporting: like `import_target`
/// but ignoring the sign guard, so a skipped row still shows the
/// account it would have landed on.
pub(super) fn target_name(tx: &PluggyTransaction) -> Option<String> {
    let description = clean_text(&tx.description);
    // Savings names ignore the sign guard here: a sign-mismatched row
    // is skipped precisely because of that guard, but reporting
    // should still name the bucket it claimed to move money to.
    for rule in DESCRIPTION_RULES.iter().flat_map(|pack| pack.iter()) {
        if matches!(rule.target, TargetKind::Savings)
            && let Some(name) = rule_name(rule, &description)
        {
            return Some(name);
        }
    }
    if let Some(name) = counterparty_name(tx) {
        return Some(name);
    }
    match_rules(tx, &description, false)
        .ok()
        .flatten()
        .map(|target| target.name().to_string())
}

fn match_rules(
    tx: &PluggyTransaction,
    description: &str,
    savings_only: bool,
) -> Result<Option<ImportTarget>, ()> {
    for rule in DESCRIPTION_RULES.iter().flat_map(|pack| pack.iter()) {
        if savings_only != matches!(rule.target, TargetKind::Savings) {
            continue;
        }
        let Some(name) = rule_name(rule, description) else {
            continue;
        };
        if !sign_matches(rule.sign, tx.amount) {
            return Err(());
        }
        return Ok(Some(match rule.target {
            TargetKind::External => ImportTarget::External(name),
            TargetKind::Savings => ImportTarget::Savings(name),
        }));
    }
    Ok(None)
}

fn rule_name(rule: &DescriptionRule, description: &str) -> Option<String> {
    let remainder = strip_prefix_case_insensitive(description, rule.prefix)?;
    let name = match rule.name {
        NameSource::Remainder => clean_text(remainder),
        NameSource::Whole => description.to_string(),
    };
    (!name.is_empty()).then_some(name)
}

fn sign_matches(sign: Sign, amount: f64) -> bool {
    match sign {
        Sign::Negative => amount < 0.0,
        Sign::Positive => amount > 0.0,
        Sign::Any => true,
    }
}

fn strip_prefix_case_insensitive<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(text[prefix.len()..].trim_start())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pluggy::{Merchant, Party, PaymentData};

    fn sample(amount: f64, description: &str) -> PluggyTransaction {
        PluggyTransaction {
            id: "tx-1".to_string(),
            amount,
            description: description.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn cofrinho_descriptions_classify_as_savings_with_remainder_name() {
        assert_eq!(
            import_target(&sample(-739.65, "Dinheiro reservado Cofrinho de exemplo")),
            Ok(Some(ImportTarget::Savings(
                "Cofrinho de exemplo".to_string()
            )))
        );
        assert_eq!(
            import_target(&sample(2717.57, "Dinheiro retirado Reserva de exemplo")),
            Ok(Some(ImportTarget::Savings(
                "Reserva de exemplo".to_string()
            )))
        );
    }

    #[test]
    fn savings_rule_with_wrong_sign_is_rejected_not_guessed() {
        assert_eq!(
            import_target(&sample(100.0, "Dinheiro reservado Cofrinho de exemplo")),
            Err(())
        );
        assert_eq!(
            import_target(&sample(-100.0, "Dinheiro retirado Cofrinho de exemplo")),
            Err(())
        );
        // Reporting still names the bucket it would have landed on.
        assert_eq!(
            target_name(&sample(100.0, "Dinheiro reservado Cofrinho de exemplo")),
            Some("Cofrinho de exemplo".to_string())
        );
    }

    #[test]
    fn pix_and_pagamento_descriptions_classify_as_external_remainder() {
        assert_eq!(
            import_target(&sample(-447.37, "Pix enviado Ana Souza")),
            Ok(Some(ImportTarget::External("Ana Souza".to_string())))
        );
        assert_eq!(
            import_target(&sample(24.67, "Pix recebido Bruno Lima")),
            Ok(Some(ImportTarget::External("Bruno Lima".to_string())))
        );
        assert_eq!(
            import_target(&sample(-6.0, "Pagamento Padaria Exemplo")),
            Ok(Some(ImportTarget::External("Padaria Exemplo".to_string())))
        );
        // Prefix matching ignores case; the remainder keeps its own.
        assert_eq!(
            import_target(&sample(-6.0, "pagamento Padaria Exemplo")),
            Ok(Some(ImportTarget::External("Padaria Exemplo".to_string())))
        );
    }

    #[test]
    fn transferencia_descriptions_classify_as_external_remainder() {
        assert_eq!(
            import_target(&sample(15.90, "Transferência Pix recebida Ana Souza")),
            Ok(Some(ImportTarget::External("Ana Souza".to_string())))
        );
        assert_eq!(
            import_target(&sample(250.0, "Transferência recebida Bruno Lima")),
            Ok(Some(ImportTarget::External("Bruno Lima".to_string())))
        );
        assert_eq!(
            import_target(&sample(-80.0, "Transferência enviada Ana Souza")),
            Ok(Some(ImportTarget::External("Ana Souza".to_string())))
        );
        assert_eq!(
            import_target(&sample(-3.50, "Transferência cancelada Bruno Lima")),
            Ok(Some(ImportTarget::External("Bruno Lima".to_string())))
        );
    }

    #[test]
    fn whole_description_rules_name_the_external_account() {
        assert_eq!(
            import_target(&sample(0.01, "Rendimentos")),
            Ok(Some(ImportTarget::External("Rendimentos".to_string())))
        );
        assert_eq!(
            import_target(&sample(90.0, "Depósito de dinheiro")),
            Ok(Some(ImportTarget::External(
                "Depósito de dinheiro".to_string()
            )))
        );
        assert_eq!(
            import_target(&sample(-200.0, "Compra de Bitcoin")),
            Ok(Some(ImportTarget::External("Bitcoin".to_string())))
        );
    }

    #[test]
    fn structured_counterparty_is_the_fallback_when_no_rule_matches() {
        let mut tx = sample(-20.0, "Compra no débito");
        tx.payment_data = Some(PaymentData {
            payer: None,
            receiver: Some(Party {
                name: Some("Padaria".to_string()),
            }),
            payment_method: None,
        });
        assert_eq!(
            import_target(&tx),
            Ok(Some(ImportTarget::External("Padaria".to_string())))
        );
        tx.payment_data = None;
        tx.merchant = Some(Merchant {
            name: Some("Livraria".to_string()),
        });
        assert_eq!(
            import_target(&tx),
            Ok(Some(ImportTarget::External("Livraria".to_string())))
        );
        tx.merchant = None;
        assert_eq!(import_target(&tx), Ok(None));
        assert_eq!(import_target(&sample(-5.0, "Sem contraparte")), Ok(None));
    }

    #[test]
    fn structured_counterparty_wins_over_external_description_rules() {
        // A connector that does send structured data keeps its richer
        // counterparty name over the truncated description remainder.
        let mut tx = sample(50.0, "Pix recebido Ana");
        tx.payment_data = Some(PaymentData {
            payer: Some(Party {
                name: Some("Ana Souza".to_string()),
            }),
            receiver: None,
            payment_method: None,
        });
        assert_eq!(
            import_target(&tx),
            Ok(Some(ImportTarget::External("Ana Souza".to_string())))
        );
        assert_eq!(target_name(&tx), Some("Ana Souza".to_string()));
    }

    #[test]
    fn savings_rules_win_over_structured_parties() {
        let mut tx = sample(-100.0, "Dinheiro reservado Cofrinho de exemplo");
        tx.payment_data = Some(PaymentData {
            payer: None,
            receiver: Some(Party {
                name: Some("Mercado Pago".to_string()),
            }),
            payment_method: None,
        });
        assert_eq!(
            import_target(&tx),
            Ok(Some(ImportTarget::Savings(
                "Cofrinho de exemplo".to_string()
            )))
        );
    }
}
