//! The error answers of the API: a status and {"detail": text}.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::app::state::ChangeError;
use crate::models::changes::Refused;

/// An error answer: {"detail": text}
pub struct ApiError(pub StatusCode, pub String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "detail": self.1 }))).into_response()
    }
}

pub type Answer = Result<Json<Value>, ApiError>;

pub fn not_found(text: &str) -> ApiError {
    ApiError(StatusCode::NOT_FOUND, text.into())
}

pub fn invalid(name: &str) -> ApiError {
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, format!("the value of {name} is not valid"))
}

/// A known address with a method that it does not have
pub async fn wrong_method() -> ApiError {
    ApiError(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed".into())
}

/// The answer of a server with --read-only to a change
pub fn read_only() -> ApiError {
    ApiError(StatusCode::METHOD_NOT_ALLOWED, "this server only reads: start it without --read-only to change the data".into())
}

/// The answer for a change that failed: 405 on a server with --read-only, 400 for a change that
/// the user cannot make, else 500
impl From<ChangeError> for ApiError {
    fn from(error: ChangeError) -> ApiError {
        match error {
            ChangeError::ReadOnly => read_only(),
            ChangeError::Failed(error) => match error.downcast_ref::<Refused>() {
                Some(refused) => ApiError(StatusCode::BAD_REQUEST, refused.to_string()),
                None => ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("{error:#}")),
            },
        }
    }
}
