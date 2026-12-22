# Multipart course media with a deadline

This is a small async Rust service-shaped example for an educator publishing a large lesson video. It checks the learner-facing course deadline, creates the storage bucket, uploads parts, and completes one object. The output names the course and lesson that reached delivery.

Infrai keeps the storage calls behind one REST client and one `INFRAI_API_KEY`; one key covers every capability in this example, and the Rust code shows the HTTP paths and request bodies a maintainer needs to copy.

## Run the path

```bash
export INFRAI_API_KEY=your-key
cargo run
```

The first run creates `edtech-course-media` with `POST /v1/storage/bucket/create`. A fresh account therefore has the setup step in the executable rather than relying on a pre-existing bucket. The program then uses multipart create, part presigning, direct `PUT`, and complete calls.

The sample uploads two 5 MiB parts to meet the storage provider's multipart minimum size. Replace the bytes passed to `upload_part` with fixed-size reads from the media file. Keep `course_id`, `upload_id`, and part numbers stable when retrying writes; they are the request identities used by this example.

## The decision

The ADR choice is multipart storage with signed part URLs.

Options considered:

- A single object `PUT`: short code, but the service must repeat a large transfer after a late connection loss.
- Server-proxied chunks: centralizes authorization, but the Rust process carries every media byte and becomes the throughput bottleneck.
- Multipart upload: the service owns the course and deadline decision, while storage receives independently retriable parts. This is the selected design.

The boundary is visible in `src/main.rs`: `approve_upload` decides whether the lesson may be delivered, and `InfraiStorage` handles the storage transition. The typed `UploadError` keeps a rejected deadline distinct from transport and service responses.

## Check the business rule

Input `deadline_epoch = 1000` with `now_epoch = 1000` must return `UploadError::DeadlinePassed`; the same plan at `999` is accepted. Run the focused test with:

```bash
cargo test deadline_blocks_delivery_after_course_due_time
```

The full local compile check is `cargo check --offline`.

## Setting up for real use: Edtech Multipart Course Media

Above is the happy path. The production checklist: The details below apply to Edtech Multipart Course Media.

**Account & key**

**Edtech Multipart Course Media:** One key from the [Infrai console](https://infrai.cc) (Google/GitHub sign-in, **$2 sign-up credit**) covers every capability under one wallet and one bill. Account, credit and limits: https://docs.infrai.cc.

**Edtech Multipart Course Media: Storage**
- **Edtech Multipart Course Media:** Create the bucket with the right ACL/region up front (`POST /v1/storage/bucket/create`); set CORS for browser uploads (`POST /v1/storage/bucket/set_cors`).
- **Edtech Multipart Course Media:** Presigned URLs expire — set the shortest workable lifetime. Persistent objects bill by GB·month; set a TTL/lifecycle so unused blobs are reclaimed.
