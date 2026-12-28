use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::account::{AccountKind, AccountStore};
use crate::api::{ApiJson, deleted, found};
use crate::error::{AppError, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentMethodKind {
    Pix,
    CreditCard,
    DebitCard,
    Cash,
}

impl PaymentMethodKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pix => "pix",
            Self::CreditCard => "credit_card",
            Self::DebitCard => "debit_card",
            Self::Cash => "cash",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [Self::Pix, Self::CreditCard, Self::DebitCard, Self::Cash]
            .into_iter()
            .find(|kind| kind.as_str() == value)
    }

    pub fn behavior(&self) -> &'static dyn PaymentMethodKindBehavior {
        static PIX: PixMethod = PixMethod;
        static CREDIT_CARD: CreditCardMethod = CreditCardMethod;
        static DEBIT_CARD: DebitCardMethod = DebitCardMethod;
        static CASH: CashMethod = CashMethod;
        match self {
            Self::Pix => &PIX,
            Self::CreditCard => &CREDIT_CARD,
            Self::DebitCard => &DEBIT_CARD,
            Self::Cash => &CASH,
        }
    }

    /// Card-only behavior; `None` for kinds where being virtual is
    /// meaningless (Pix, cash).
    pub fn card_behavior(&self) -> Option<&'static dyn CardPaymentMethodBehavior> {
        static CREDIT_CARD: CreditCardMethod = CreditCardMethod;
        static DEBIT_CARD: DebitCardMethod = DebitCardMethod;
        match self {
            Self::CreditCard => Some(&CREDIT_CARD),
            Self::DebitCard => Some(&DEBIT_CARD),
            Self::Pix | Self::Cash => None,
        }
    }
}

/// Per-kind rules for a payment method: how its identifier is normalized
/// for storage and whether a wallet may hold several of the kind.
/// Implemented once per kind; storage code stays kind-agnostic and
/// dispatches through this trait.
pub trait PaymentMethodKindBehavior {
    fn kind(&self) -> PaymentMethodKind;
    fn multiple_per_account(&self) -> bool;

    /// Validates the caller-supplied identifier and returns the value
    /// to store, if any. For Pix the raw chave is masked here and never
    /// stored; for cards only the last 4 digits are ever accepted.
    fn normalize_identifier(&self, raw: Option<&str>) -> Result<Option<String>, String>;
}

/// Card-only behavior, implemented by the credit/debit kinds alone:
/// being virtual is meaningless for Pix and cash, so it does not exist
/// on the common trait.
pub trait CardPaymentMethodBehavior: PaymentMethodKindBehavior {
    fn normalize_virtual(&self, is_virtual: bool) -> bool;
}

pub struct PixMethod;

impl PaymentMethodKindBehavior for PixMethod {
    fn kind(&self) -> PaymentMethodKind {
        PaymentMethodKind::Pix
    }

    fn multiple_per_account(&self) -> bool {
        true
    }

    fn normalize_identifier(&self, raw: Option<&str>) -> Result<Option<String>, String> {
        let trimmed = raw
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "pix identifier must not be empty".to_string())?;
        if trimmed.chars().count() <= 4 {
            return Ok(Some("•••".to_string()));
        }
        let tail: String = trimmed
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        Ok(Some(format!("•••{tail}")))
    }
}

/// Cards are identified by their last 4 digits only: anything else (in
/// particular a full card number) is rejected, never truncated into
/// storage.
fn normalize_card_last_four(
    kind: PaymentMethodKind,
    raw: Option<&str>,
) -> Result<Option<String>, String> {
    let trimmed = raw.map(str::trim).unwrap_or_default();
    if trimmed.len() == 4 && trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        Ok(Some(trimmed.to_string()))
    } else {
        Err(format!(
            "{} identifier must be exactly 4 digits",
            kind.as_str()
        ))
    }
}

pub struct CreditCardMethod;

impl PaymentMethodKindBehavior for CreditCardMethod {
    fn kind(&self) -> PaymentMethodKind {
        PaymentMethodKind::CreditCard
    }

    fn multiple_per_account(&self) -> bool {
        true
    }

    fn normalize_identifier(&self, raw: Option<&str>) -> Result<Option<String>, String> {
        normalize_card_last_four(PaymentMethodKind::CreditCard, raw)
    }
}

impl CardPaymentMethodBehavior for CreditCardMethod {
    fn normalize_virtual(&self, is_virtual: bool) -> bool {
        is_virtual
    }
}

pub struct DebitCardMethod;

impl PaymentMethodKindBehavior for DebitCardMethod {
    fn kind(&self) -> PaymentMethodKind {
        PaymentMethodKind::DebitCard
    }

    fn multiple_per_account(&self) -> bool {
        true
    }

    fn normalize_identifier(&self, raw: Option<&str>) -> Result<Option<String>, String> {
        normalize_card_last_four(PaymentMethodKind::DebitCard, raw)
    }
}

impl CardPaymentMethodBehavior for DebitCardMethod {
    fn normalize_virtual(&self, is_virtual: bool) -> bool {
        is_virtual
    }
}

pub struct CashMethod;

impl PaymentMethodKindBehavior for CashMethod {
    fn kind(&self) -> PaymentMethodKind {
        PaymentMethodKind::Cash
    }

    fn multiple_per_account(&self) -> bool {
        false
    }

    fn normalize_identifier(&self, raw: Option<&str>) -> Result<Option<String>, String> {
        match raw.map(str::trim) {
            None | Some("") => Ok(None),
            Some(_) => Err("cash identifier must be empty".to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentMethod {
    pub id: i64,
    pub account_id: i64,
    pub kind: PaymentMethodKind,
    pub identifier: Option<String>,
    pub is_virtual: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPaymentMethod {
    pub account_id: i64,
    pub kind: PaymentMethodKind,
    #[serde(default)]
    pub identifier: Option<String>,
    #[serde(default)]
    pub is_virtual: bool,
}

impl NewPaymentMethod {
    pub fn normalized(self) -> Result<Self, String> {
        let is_virtual = match self.kind.card_behavior() {
            Some(card) => card.normalize_virtual(self.is_virtual),
            None if self.is_virtual => {
                return Err(format!(
                    "virtual is only supported for credit_card and debit_card payment methods, not {}",
                    self.kind.as_str()
                ));
            }
            None => false,
        };
        let identifier = self
            .kind
            .behavior()
            .normalize_identifier(self.identifier.as_deref())?;
        Ok(Self {
            identifier,
            is_virtual,
            ..self
        })
    }
}

#[async_trait]
pub trait PaymentMethodStore: Send + Sync {
    async fn list_payment_methods(&self) -> Result<Vec<PaymentMethod>, StoreError>;
    async fn get_payment_method(&self, id: i64) -> Result<Option<PaymentMethod>, StoreError>;
    async fn create_payment_method(
        &self,
        new: NewPaymentMethod,
    ) -> Result<PaymentMethod, StoreError>;
    async fn update_payment_method(
        &self,
        id: i64,
        new: NewPaymentMethod,
    ) -> Result<Option<PaymentMethod>, StoreError>;
    async fn delete_payment_method(&self, id: i64) -> Result<bool, StoreError>;
}

#[derive(Clone)]
pub struct PaymentMethodState {
    pub payment_methods: Arc<dyn PaymentMethodStore>,
    pub accounts: Arc<dyn AccountStore>,
}

pub fn router(state: PaymentMethodState) -> Router {
    Router::new()
        .route(
            "/payment-methods",
            get(list_payment_methods).post(create_payment_method),
        )
        .route(
            "/payment-methods/{id}",
            get(get_payment_method)
                .put(update_payment_method)
                .delete(delete_payment_method),
        )
        .with_state(state)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PaymentMethodPayload {
    account_id: i64,
    kind: PaymentMethodKind,
    #[serde(default)]
    identifier: Option<String>,
    #[serde(default)]
    is_virtual: bool,
}

/// Payment methods belong to a wallet account; savings buckets inherit
/// their parent wallet's methods instead of owning their own.
async fn validated_wallet(
    accounts: &Arc<dyn AccountStore>,
    account_id: i64,
) -> Result<(), AppError> {
    let account = accounts
        .get_account(account_id)
        .await?
        .ok_or_else(|| AppError::validation(format!("wallet account {account_id} not found")))?;
    if account.kind != AccountKind::Wallet {
        return Err(AppError::validation(format!(
            "payment methods belong to wallet accounts, not {}",
            account.kind.as_str()
        )));
    }
    Ok(())
}

fn normalized(payload: PaymentMethodPayload) -> Result<NewPaymentMethod, AppError> {
    NewPaymentMethod {
        account_id: payload.account_id,
        kind: payload.kind,
        identifier: payload.identifier,
        is_virtual: payload.is_virtual,
    }
    .normalized()
    .map_err(AppError::validation)
}

async fn list_payment_methods(
    State(state): State<PaymentMethodState>,
) -> Result<Json<Vec<PaymentMethod>>, AppError> {
    Ok(Json(state.payment_methods.list_payment_methods().await?))
}

async fn get_payment_method(
    State(state): State<PaymentMethodState>,
    Path(id): Path<i64>,
) -> Result<Json<PaymentMethod>, AppError> {
    found(
        state.payment_methods.get_payment_method(id).await?,
        format!("payment method {id} not found"),
    )
}

async fn create_payment_method(
    State(state): State<PaymentMethodState>,
    ApiJson(payload): ApiJson<PaymentMethodPayload>,
) -> Result<(StatusCode, Json<PaymentMethod>), AppError> {
    validated_wallet(&state.accounts, payload.account_id).await?;
    let new = normalized(payload)?;
    let created = state.payment_methods.create_payment_method(new).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_payment_method(
    State(state): State<PaymentMethodState>,
    Path(id): Path<i64>,
    ApiJson(payload): ApiJson<PaymentMethodPayload>,
) -> Result<Json<PaymentMethod>, AppError> {
    validated_wallet(&state.accounts, payload.account_id).await?;
    let new = normalized(payload)?;
    found(
        state.payment_methods.update_payment_method(id, new).await?,
        format!("payment method {id} not found"),
    )
}

async fn delete_payment_method(
    State(state): State<PaymentMethodState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    deleted(
        state.payment_methods.delete_payment_method(id).await?,
        format!("payment method {id} not found"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pix_identifier_is_stored_only_as_a_masked_label() {
        let behavior = PaymentMethodKind::Pix.behavior();
        assert_eq!(
            behavior
                .normalize_identifier(Some("chave-fake-1234"))
                .unwrap(),
            Some("•••1234".to_string())
        );
    }

    #[test]
    fn card_identifiers_are_exactly_the_last_four_digits() {
        for kind in [PaymentMethodKind::CreditCard, PaymentMethodKind::DebitCard] {
            let behavior = kind.behavior();
            assert_eq!(
                behavior.normalize_identifier(Some("1234")).unwrap(),
                Some("1234".to_string()),
                "{kind:?}"
            );
            assert_eq!(
                behavior.normalize_identifier(Some(" 4321 ")).unwrap(),
                Some("4321".to_string()),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn card_identifiers_reject_anything_but_four_digits() {
        for kind in [PaymentMethodKind::CreditCard, PaymentMethodKind::DebitCard] {
            let behavior = kind.behavior();
            for raw in [
                None,
                Some(""),
                Some("123"),
                Some("12345"),
                Some("12a4"),
                Some("9999888877776666"),
            ] {
                assert!(
                    behavior.normalize_identifier(raw).is_err(),
                    "{kind:?} must reject {raw:?}"
                );
            }
        }
    }

    #[test]
    fn cash_identifier_must_be_absent() {
        let behavior = PaymentMethodKind::Cash.behavior();
        assert_eq!(behavior.normalize_identifier(None).unwrap(), None);
        assert_eq!(behavior.normalize_identifier(Some("  ")).unwrap(), None);
        assert!(behavior.normalize_identifier(Some("1234")).is_err());
    }

    #[test]
    fn virtual_is_only_allowed_for_cards() {
        let virtual_credit = NewPaymentMethod {
            account_id: 1,
            kind: PaymentMethodKind::CreditCard,
            identifier: Some("1234".to_string()),
            is_virtual: true,
        }
        .normalized()
        .unwrap();
        assert!(virtual_credit.is_virtual);

        for kind in [PaymentMethodKind::Pix, PaymentMethodKind::Cash] {
            let identifier = match kind {
                PaymentMethodKind::Pix => Some("chave-fake-1234".to_string()),
                _ => None,
            };
            let rejected = NewPaymentMethod {
                account_id: 1,
                kind,
                identifier,
                is_virtual: true,
            }
            .normalized();
            assert!(rejected.is_err(), "{kind:?} must reject virtual");
        }
    }

    #[test]
    fn virtual_behavior_exists_only_for_cards() {
        assert!(PaymentMethodKind::Pix.card_behavior().is_none());
        assert!(PaymentMethodKind::Cash.card_behavior().is_none());
        for kind in [PaymentMethodKind::CreditCard, PaymentMethodKind::DebitCard] {
            let card = kind.card_behavior().expect("cards expose virtual behavior");
            assert!(card.normalize_virtual(true));
            assert!(!card.normalize_virtual(false));
        }
    }

    #[test]
    fn only_cash_is_single_per_account() {
        for kind in [
            PaymentMethodKind::Pix,
            PaymentMethodKind::CreditCard,
            PaymentMethodKind::DebitCard,
        ] {
            assert!(kind.behavior().multiple_per_account(), "{kind:?}");
        }
        assert!(!PaymentMethodKind::Cash.behavior().multiple_per_account());
    }

    #[test]
    fn pix_identifier_is_required() {
        let behavior = PaymentMethodKind::Pix.behavior();
        assert!(behavior.normalize_identifier(None).is_err());
        assert!(behavior.normalize_identifier(Some("  ")).is_err());
    }
}
