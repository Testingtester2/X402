//! Facilitator-side payment verification and settlement for V2 EIP-155 exact scheme.
//!
//! This module implements the facilitator logic for V2 protocol payments on EVM chains.
//! It reuses most of the V1 verification and settlement logic but handles V2-specific
//! payload structures with embedded requirements and CAIP-2 chain IDs.

pub mod eip2612;
pub mod eip3009;
pub mod permit2;

use alloy_primitives::Address;
use alloy_provider::Provider;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use x402_types::chain::ChainProviderOps;
use x402_types::proto;
use x402_types::proto::PaymentVerificationError;
use x402_types::proto::v2;
use x402_types::scheme::{
    ExtensionKey, X402SchemeFacilitator, X402SchemeFacilitatorBuilder, X402SchemeFacilitatorError,
};
#[cfg(feature = "telemetry")]
use x402_types::util::telemetry::record_payment_context;

use crate::V2Eip155Exact;
use crate::chain::Eip155MetaTransactionProvider;
use crate::eip2612_gas_sponsoring::Eip2612GasSponsoring;
use crate::v1_eip155_exact::ExactScheme;
use crate::v1_eip155_exact::facilitator::Eip155ExactError;
use crate::v2_eip155_exact::types;

impl<P> X402SchemeFacilitatorBuilder<P> for V2Eip155Exact
where
    P: Eip155MetaTransactionProvider + ChainProviderOps + Send + Sync + 'static,
    Eip155ExactError: From<P::Error>,
{
    fn build(
        &self,
        provider: P,
        config: Option<serde_json::Value>,
    ) -> Result<Box<dyn X402SchemeFacilitator>, Box<dyn std::error::Error>> {
        // A config that does not parse must not fall back to the defaults: that would
        // silently drop the token allowlist.
        let config = config
            .map(V2Eip155ExactFacilitatorConfig::deserialize)
            .transpose()?
            .unwrap_or_default();
        Ok(Box::new(V2Eip155ExactFacilitator::new(provider, config)))
    }
}

/// Configuration for the V2 EIP-155 exact scheme facilitator.
///
/// This struct holds optional configuration parameters that control
/// the facilitator's behavior for V2 exact payments on EVM chains.
///
/// # Fields
///
/// - `eip2612_gas_sponsoring`: Whether to enable EIP-2612 gas-sponsoring extension.
///   When enabled, the facilitator supports atomic settlement with EIP-2612 permits,
///   allowing the payer to have their gas fees covered by the facilitator.
/// - `allowed_assets`: If set, only these token contracts are verified and settled.
///   The facilitator pays the gas, so on expensive chains an arbitrary token contract
///   is a way to make it burn gas. Unset means any token.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct V2Eip155ExactFacilitatorConfig {
    #[serde(default)]
    pub eip2612_gas_sponsoring: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_assets: Option<Vec<Address>>,
}

impl V2Eip155ExactFacilitatorConfig {
    /// Rejects a token that is not on the allowlist, if there is one.
    pub fn assert_asset_allowed(&self, asset: Address) -> Result<(), PaymentVerificationError> {
        match &self.allowed_assets {
            Some(allowed) if !allowed.contains(&asset) => {
                Err(PaymentVerificationError::AssetMismatch)
            }
            _ => Ok(()),
        }
    }
}

/// Extra data for the V2 EIP-155 exact scheme facilitator.
///
/// This struct holds additional response data returned by the facilitator's
/// `supported` method, including supported extensions.
///
/// # Fields
///
/// - `extensions`: Optional list of supported extension identifiers.
///   These extensions indicate additional features the facilitator supports,
///   such as EIP-2612 gas sponsoring.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct V2Eip155ExactFacilitatorExtra {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<String>,
}

/// Facilitator for V2 EIP-155 exact scheme payments.
///
/// This struct implements the [`X402SchemeFacilitator`] trait to provide payment
/// verification and settlement services for ERC-3009 based payments on EVM chains
/// using the V2 protocol.
///
/// # Type Parameters
///
/// - `P`: The provider type, which must implement [`Eip155MetaTransactionProvider`]
///   and [`ChainProviderOps`]
pub struct V2Eip155ExactFacilitator<P> {
    provider: P,
    config: V2Eip155ExactFacilitatorConfig,
}

impl<P> V2Eip155ExactFacilitator<P> {
    /// Creates a new V2 EIP-155 exact scheme facilitator with the given provider.
    pub fn new(provider: P, config: V2Eip155ExactFacilitatorConfig) -> Self {
        Self { provider, config }
    }
}

#[async_trait::async_trait]
impl<P> X402SchemeFacilitator for V2Eip155ExactFacilitator<P>
where
    P: Eip155MetaTransactionProvider + ChainProviderOps + Send + Sync,
    P::Inner: Provider,
    Eip155ExactError: From<P::Error>,
{
    #[cfg_attr(feature = "telemetry", tracing::instrument(skip_all, err, fields(
        otel.kind = "internal",
        chain_id = tracing::field::Empty,
        payer = tracing::field::Empty,
        pay_to = tracing::field::Empty
    )))]
    async fn verify(
        &self,
        request: &proto::VerifyRequest,
    ) -> Result<proto::VerifyResponse, X402SchemeFacilitatorError> {
        let verify_request = types::FacilitatorVerifyRequest::try_from(request.clone())?;
        let verify_response = match verify_request {
            types::FacilitatorVerifyRequest::Eip3009 {
                payment_payload,
                payment_requirements,
                x402_version: _,
            } => {
                #[cfg(feature = "telemetry")]
                record_payment_context(
                    &payment_payload.accepted.network,
                    payment_payload.payload.authorization.from,
                    payment_requirements.pay_to,
                );
                self.config
                    .assert_asset_allowed(payment_requirements.asset.into())?;
                eip3009::verify_eip3009_payment(
                    &self.provider,
                    &payment_payload,
                    &payment_requirements,
                )
                .await?
            }
            types::FacilitatorVerifyRequest::Permit2 {
                payment_payload,
                payment_requirements,
                x402_version: _,
            } => {
                #[cfg(feature = "telemetry")]
                {
                    let authorization = &payment_payload.payload.permit_2_authorization;
                    record_payment_context(
                        &payment_payload.accepted.network,
                        authorization.from,
                        payment_requirements.pay_to,
                    );
                }
                self.config
                    .assert_asset_allowed(payment_requirements.asset.into())?;
                permit2::verify_permit2_payment(
                    &self.provider,
                    self.config.eip2612_gas_sponsoring,
                    &payment_payload,
                    &payment_requirements,
                )
                .await?
            }
        };
        Ok(verify_response.into())
    }

    #[cfg_attr(feature = "telemetry", tracing::instrument(skip_all, err, fields(
        otel.kind = "internal",
        chain_id = tracing::field::Empty,
        payer = tracing::field::Empty,
        pay_to = tracing::field::Empty
    )))]
    async fn settle(
        &self,
        request: &proto::SettleRequest,
    ) -> Result<proto::SettleResponse, X402SchemeFacilitatorError> {
        let settle_request = types::FacilitatorSettleRequest::try_from(request.clone())?;
        let settle_response = match settle_request {
            types::FacilitatorSettleRequest::Eip3009 {
                payment_payload,
                payment_requirements,
                x402_version: _,
            } => {
                #[cfg(feature = "telemetry")]
                record_payment_context(
                    &payment_payload.accepted.network,
                    payment_payload.payload.authorization.from,
                    payment_requirements.pay_to,
                );
                self.config
                    .assert_asset_allowed(payment_requirements.asset.into())?;
                eip3009::settle_eip3009_payment(
                    &self.provider,
                    &payment_payload,
                    &payment_requirements,
                )
                .await?
            }
            types::FacilitatorSettleRequest::Permit2 {
                payment_requirements,
                payment_payload,
                x402_version: _,
            } => {
                #[cfg(feature = "telemetry")]
                {
                    let authorization = &payment_payload.payload.permit_2_authorization;
                    record_payment_context(
                        &payment_payload.accepted.network,
                        authorization.from,
                        payment_requirements.pay_to,
                    );
                }
                self.config
                    .assert_asset_allowed(payment_requirements.asset.into())?;
                permit2::settle_permit2_payment(
                    &self.provider,
                    self.config.eip2612_gas_sponsoring,
                    &payment_payload,
                    &payment_requirements,
                )
                .await?
            }
        };
        Ok(settle_response.into())
    }

    async fn supported(&self) -> Result<proto::SupportedResponse, X402SchemeFacilitatorError> {
        let chain_id = self.provider.chain_id();
        let mut extensions = vec![];
        // Conditionally include EIP-2612 gas-sponsoring extension based on config.
        // This tells the client it may include an EIP-2612 permit in the payload,
        // allowing the facilitator to call `settleWithPermit` atomically.
        if self.config.eip2612_gas_sponsoring {
            extensions.push(Eip2612GasSponsoring::EXTENSION_KEY.to_string());
        }
        let extra = V2Eip155ExactFacilitatorExtra {
            extensions: extensions.clone(),
        };
        let extra = serde_json::to_value(extra).ok();
        let kinds = vec![proto::SupportedPaymentKind {
            x402_version: v2::X402Version2.into(),
            scheme: ExactScheme.to_string(),
            network: chain_id.clone().into(),
            extra,
        }];
        let signers = {
            let mut signers = HashMap::with_capacity(1);
            signers.insert(chain_id, self.provider.signer_addresses());
            signers
        };
        Ok(proto::SupportedResponse {
            kinds,
            extensions,
            signers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::address;
    use serde_json::json;

    const SHIB: Address = address!("0x9Ded28d9EC69F97efd718CE768dc39D78fd014F8");
    const OTHER: Address = address!("0x1111111111111111111111111111111111111111");

    #[test]
    fn no_allowlist_accepts_any_asset() {
        let config = V2Eip155ExactFacilitatorConfig::default();
        assert!(config.assert_asset_allowed(OTHER).is_ok());
    }

    #[test]
    fn allowlist_rejects_other_assets() {
        // Lowercase on purpose: matching must not depend on checksum casing.
        let config = V2Eip155ExactFacilitatorConfig::deserialize(json!({
            "allowed_assets": ["0x9ded28d9ec69f97efd718ce768dc39d78fd014f8"]
        }))
        .unwrap();
        assert!(config.assert_asset_allowed(SHIB).is_ok());
        assert!(matches!(
            config.assert_asset_allowed(OTHER),
            Err(PaymentVerificationError::AssetMismatch)
        ));
    }

    #[test]
    fn misspelled_or_invalid_config_is_an_error() {
        for bad in [
            json!({ "allowed_asset": [SHIB] }),
            json!({ "allowed_assets": ["nope"] }),
        ] {
            assert!(V2Eip155ExactFacilitatorConfig::deserialize(bad).is_err());
        }
    }
}
