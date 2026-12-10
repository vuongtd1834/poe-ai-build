//! Provider abstraction; poe.ninja is the only impl (poe2scout slot reserved).
use super::price_entry::PriceEntry;
use crate::AppError;

#[allow(async_fn_in_trait)]
pub trait PriceProvider {
    /// `Ok(None)` = overview loaded but item unknown; `Err` = no data at all.
    async fn lookup(
        &self,
        league: &str,
        category: &str,
        name: &str,
    ) -> Result<Option<PriceEntry>, AppError>;
}
