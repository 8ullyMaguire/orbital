# docs/PLAN-UI.md — plan card

Source: `docs/PLAN-UI.md`. Translated 2026-11-26 into the uniform card shape; no new work is invented. The source document remains authoritative.

## Exact file paths

<!-- uniform-docs: current state -> docs/STATUS.md; repo-specific detail below is retained unchanged -->
> Current state is the single pointer in `docs/STATUS.md`. The list below is retained as repo-specific detail, not as a second status authority.
Source of truth for the problem and the acceptance criteria: `docs/SPEC.md` §8.
Files: `Cargo.toml`, `src/error.rs`, `tests/api_error_contract.rs`.
2. In `src/error.rs`, keep `AppError` (it carries this product's meaning) and delegate the wire
4. `tests/api_error_contract.rs`:
Files: `static/site.css`, `src/html.rs`, `templates/home.html`, `templates/search.html`.
Add `aria-hidden="true"` to the generated `<span>` in `src/html.rs::avatar`; the name is always
Files: `scripts/site-audit/probe.js`, `scripts/site-audit/sweep.json`.
`polaris-core` commit is additive except for `src/error.rs`, and `Cargo.lock` is in the same commit.
deploy is not hidden behind the edge's five-minute cache. Full measurements: `docs/SPEC.md` §8

## Copy-pasteable code / commands

# The estate's error envelope: closed code set, 300-char message cap, status/code agreement.
polaris-core = { path = "../../polaris-core-rust" }

use polaris_core::{ApiError as EstateApiError, ErrorCode};

impl AppError {
    pub fn code(&self) -> ErrorCode {
        match self {
            AppError::Validation(_) => ErrorCode::InvalidRequest,
            AppError::NotFound | AppError::Db(sqlx::Error::RowNotFound) => ErrorCode::NotFound,
            AppError::Unauthorized => ErrorCode::Unauthenticated,
            AppError::Forbidden => ErrorCode::Forbidden,
            AppError::Conflict(_) => ErrorCode::Conflict,
            AppError::Db(_) | AppError::Other(_) => ErrorCode::Internal,
        }
    }

    pub fn status(&self) -> StatusCode {
        self.code().default_status()
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let code = self.0.code();
        let status = code.default_status();
        if status == StatusCode::INTERNAL_SERVER_ERROR {
            tracing::error!(error = %self.0, "api error");
        }
        let message = self.0.to_string();
        let body = match code {
            ErrorCode::InvalidRequest => EstateApiError::invalid_request(message),
            ErrorCode::NotFound => EstateApiError::not_found(message),
            ErrorCode::Unauthenticated => EstateApiError::unauthenticated(message),
            ErrorCode::Forbidden => EstateApiError::forbidden(message),
            ErrorCode::Conflict => EstateApiError::conflict(message),
            _ => EstateApiError::internal(message),
        };
        body.into_response()
    }
}

## Verification command and expected output

#[tokio::test]
#[tokio::test]
#[tokio::test]
#[tokio::test]
    assert!(!body.to_string().contains("password"));
Verify: `cargo test --test api_error_contract` → `4 passed`.
Verify: `cargo test --test ui_contract` and the live probe in Task 5.
Verify: `cargo test --test ui_contract` → `4 passed`; `cargo test --test http` → `69+ passed`.
list: `/`, `/v/nsfw`, `/search?q=patreon`, `/about`, `/does-not-exist`. The next pass is then a
## Task 5 — live gate
1. `cargo test --test api_error_contract` → 4 passed.
2. `cargo test --test ui_contract` → 4 passed.
3. `cargo test --test http` → all passed.

## RED/GREEN evidence

Verify: `cargo test --test api_error_contract` → `4 passed`.
Verify: `cargo test --test ui_contract` → `4 passed`; `cargo test --test http` → `69+ passed`.
1. `cargo test --test api_error_contract` → 4 passed.
2. `cargo test --test ui_contract` → 4 passed.
3. `cargo test --test http` → all passed.
became a 44 px target. `api_error_contract` finished at **7 passed**, not 4; `ui_contract` 4 and
