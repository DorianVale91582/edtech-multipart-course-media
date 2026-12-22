use edtech_multipart_delivery::{approve_upload, InfraiStorage, UploadPlan};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let plan = UploadPlan { course_id: "course-7".into(), lesson_key: "course-7/lesson-3.mp4".into(), content_type: "video/mp4".into(), part_count: 2, deadline_epoch: 4_000_000_000 };
    approve_upload(&plan, 1_700_000_000)?;
    let storage = InfraiStorage::from_env()?;
    let bucket = "edtech-course-media";
    storage.create_bucket(bucket).await?;
    let upload_id = storage.create_upload(bucket, &plan).await?;
    let mut parts = Vec::new();
    for part_number in 1..=plan.part_count {
        let url = storage.presign_part(&upload_id, part_number).await?;
        // Use provider-compatible multipart sizes, including for this demo.
        let etag = storage.upload_part(&url, vec![part_number as u8; 5 * 1024 * 1024]).await?;
        parts.push((part_number, etag));
    }
    storage.complete(&upload_id, parts).await?;
    println!("uploaded {} for {}", plan.lesson_key, plan.course_id);
    Ok(())
}
