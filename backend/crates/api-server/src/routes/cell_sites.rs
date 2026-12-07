//! Phase C14a OpenCelliD JSON endpoints.
//!
//! Both routes are authenticated and current-only. `/api/v1/cell-sites`
//! requires a `min_lon,min_lat,max_lon,max_lat` bbox, accepts radio/MCC/MNC
//! filters, and caps a page at 5000 rows. `/api/v1/cell-sites/{id}` returns
//! one active cell and 404s for unknown, inactive, or source-gated rows.
//! Responses repeat the estimated-position caveat and the exact CC BY-SA 4.0
//! license/attribution; `raw` is never selected. No route writes the UKE,
//! C11, C8a, C12a, or C13a tables.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::cell_sites::{self, CellSiteFilters};
use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{CellSite, CellSiteDetailQuery, CellSiteQuery, Page};
use crate::routes::normalize;

use super::live::parse_bbox;

/// Default page size for the cell list.
pub const CELL_SITES_DEFAULT_LIMIT: u32 = 5000;
/// Hard cap on a cell page. Matches the zoom-gated MVT limit.
pub const CELL_SITES_MAX_LIMIT: u32 = 5000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/cell-sites", get(list_cell_sites))
        .route("/api/v1/cell-sites/{id}", get(get_cell_site))
}

/// Active cells inside the required bbox with radio/MCC/MNC filters.
pub async fn list_cell_sites(
    State(state): State<AppState>,
    Query(query): Query<CellSiteQuery>,
) -> Result<Json<Page<CellSite>>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    let bbox = parse_bbox(query.bbox.as_deref())?
        .ok_or_else(|| ApiError::bad_request("bbox is required"))?;
    if bbox.min_lat <= -85.0 || bbox.max_lat >= 85.0 {
        return Err(ApiError::bad_request("bbox latitude span is too large"));
    }
    let radio = normalize(query.radio)
        .map(|value| {
            cell_sites::parse_radio(&value).ok_or_else(|| {
                ApiError::bad_request("radio must be one of GSM, UMTS, LTE, NR, CDMA")
            })
        })
        .transpose()?;
    let filters = CellSiteFilters {
        bbox,
        radio,
        mcc: parse_plmn("mcc", query.mcc)?,
        mnc: parse_plmn("mnc", query.mnc)?,
    };
    let page = cell_sites_pagination(query.limit, query.offset);

    Ok(Json(
        cell_sites::list_cell_sites(&state.db, &filters, page).await?,
    ))
}

/// One active cell by internal id.
pub async fn get_cell_site(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<CellSiteDetailQuery>,
) -> Result<Json<CellSite>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    cell_sites::get_cell_site(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("cell site not found"))
}

fn parse_plmn(name: &str, value: Option<i32>) -> Result<Option<i16>, ApiError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let range = 0..=999;
    if !range.contains(&value) {
        return Err(ApiError::bad_request(format!(
            "{name} must be between 0 and 999"
        )));
    }

    Ok(Some(value as i16))
}

/// Clamps the list page to 1..=5000; an oversized request returns at most 5000
/// rows and reports the effective limit.
fn cell_sites_pagination(limit: Option<u32>, offset: Option<u32>) -> Pagination {
    Pagination {
        limit: i64::from(
            limit
                .unwrap_or(CELL_SITES_DEFAULT_LIMIT)
                .clamp(1, CELL_SITES_MAX_LIMIT),
        ),
        offset: i64::from(offset.unwrap_or(0)),
    }
}

/// Current-state endpoints do not support time travel.
fn reject_as_of(as_of: Option<&str>) -> Result<(), ApiError> {
    if as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for current data",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::cell_sites_pagination;

    #[test]
    fn page_defaults_and_caps_at_5000() {
        let default = cell_sites_pagination(None, None);
        assert_eq!(default.limit, 5000);
        assert_eq!(default.offset, 0);

        assert_eq!(cell_sites_pagination(Some(99_999), None).limit, 5000);
        assert_eq!(cell_sites_pagination(Some(2), Some(3)).limit, 2);
        assert_eq!(cell_sites_pagination(Some(2), Some(3)).offset, 3);
        assert_eq!(cell_sites_pagination(Some(0), None).limit, 1);
    }
}
