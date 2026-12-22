use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use thiserror::Error;

const BASE_URL: &str = "https://api.infrai.cc";

#[derive(Debug, Error)]
pub enum UploadError {
    #[error("INFRAI_API_KEY is required")]
    MissingKey,
    #[error("request failed: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("service rejected the request: {0}")]
    Service(String),
    #[error("course deadline has passed")]
    DeadlinePassed,
    #[error("invalid service response: {0}")]
    Decode(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize)]
pub struct UploadPlan {
    pub course_id: String,
    pub lesson_key: String,
    pub content_type: String,
    pub part_count: u32,
    pub deadline_epoch: u64,
}

#[derive(Debug, Deserialize)]
struct Envelope<T> {
    ok: bool,
    data: Option<T>,
    error: Option<ServiceError>,
}

#[derive(Debug, Deserialize)]
struct ServiceError {
    code: Option<String>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MultipartUpload {
    upload_id: String,
}

#[derive(Debug, Deserialize)]
struct PresignedPart {
    url: String,
}

#[derive(Debug, Serialize)]
struct CompletedPart {
    part_number: u32,
    etag: String,
}

pub fn approve_upload(plan: &UploadPlan, now_epoch: u64) -> Result<(), UploadError> {
    if now_epoch >= plan.deadline_epoch {
        return Err(UploadError::DeadlinePassed);
    }
    if plan.part_count == 0 {
        return Err(UploadError::Service("part_count must be positive".into()));
    }
    Ok(())
}

pub struct InfraiStorage {
    http: Client,
    key: String,
}

impl InfraiStorage {
    pub fn from_env() -> Result<Self, UploadError> {
        let key = std::env::var("INFRAI_API_KEY").map_err(|_| UploadError::MissingKey)?;
        Ok(Self { http: Client::new(), key })
    }

    async fn request<T: for<'de> Deserialize<'de>>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: serde_json::Value,
    ) -> Result<T, UploadError> {
        let mut delay = Duration::from_millis(250);
        for attempt in 0..4 {
            let response = self.http
                .request(method.clone(), format!("{BASE_URL}{path}"))
                .header("Authorization", format!("Bearer {}", self.key))
                .json(&body)
                .send().await?;
            let retry_after = response.headers().get("retry-after")
                .and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
            let status = response.status();
            let envelope: Envelope<T> = response.json().await?;
            if envelope.ok {
                return envelope.data.ok_or_else(|| UploadError::Service("missing data".into()));
            }
            let message = envelope.error.and_then(|e| e.message.or(e.code)).unwrap_or_else(|| "request rejected".into());
            if status == StatusCode::TOO_MANY_REQUESTS && attempt < 3 {
                tokio::time::sleep(Duration::from_secs(retry_after.unwrap_or(delay.as_secs().max(1)))).await;
                delay *= 2;
                continue;
            }
            return Err(UploadError::Service(message));
        }
        Err(UploadError::Service("request retry budget exhausted".into()))
    }

    pub async fn create_bucket(&self, name: &str) -> Result<(), UploadError> {
        let _: serde_json::Value = self.request(reqwest::Method::POST, "/v1/storage/bucket/create", serde_json::json!({"name": name})).await?;
        Ok(())
    }

    pub async fn create_upload(&self, bucket: &str, plan: &UploadPlan) -> Result<String, UploadError> {
        // Capability name: storage.multipart.create.
        let result: MultipartUpload = self.request(reqwest::Method::POST, &format!("/v1/storage/multipart/create/{bucket}"), serde_json::json!({
            "key": plan.lesson_key, "content_type": plan.content_type, "idempotency_key": plan.course_id
        })).await?;
        Ok(result.upload_id)
    }

    pub async fn presign_part(&self, upload_id: &str, part_number: u32) -> Result<String, UploadError> {
        let result: PresignedPart = self.request(reqwest::Method::POST, &format!("/v1/storage/multipart/presign_part/{upload_id}/{part_number}"), serde_json::json!({
            "upload_id": upload_id, "part_number": part_number, "idempotency_key": format!("{upload_id}-{part_number}")
        })).await?;
        Ok(result.url)
    }

    pub async fn upload_part(&self, url: &str, bytes: Vec<u8>) -> Result<String, UploadError> {
        let response = self.http.put(url).body(bytes).send().await?;
        if !response.status().is_success() { return Err(UploadError::Service(response.status().to_string())); }
        Ok(response.headers().get("etag").and_then(|v| v.to_str().ok()).unwrap_or("uploaded").to_string())
    }

    pub async fn complete(&self, upload_id: &str, parts: Vec<(u32, String)>) -> Result<(), UploadError> {
        let parts: Vec<CompletedPart> = parts.into_iter().map(|(part_number, etag)| CompletedPart { part_number, etag }).collect();
        let _: serde_json::Value = self.request(reqwest::Method::POST, &format!("/v1/storage/multipart/complete/{upload_id}"), serde_json::json!({"parts": parts, "idempotency_key": upload_id})).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadline_blocks_delivery_after_course_due_time() {
        let plan = UploadPlan { course_id: "course-7".into(), lesson_key: "course-7/lesson.mp4".into(), content_type: "video/mp4".into(), part_count: 2, deadline_epoch: 1_000 };
        assert!(matches!(approve_upload(&plan, 1_000), Err(UploadError::DeadlinePassed)));
        assert!(approve_upload(&plan, 999).is_ok());
    }
}
