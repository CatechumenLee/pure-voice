pub mod dashscope;
mod proxy;

use anyhow::Result;
use async_trait::async_trait;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub type Preview = Arc<dyn Fn(String) + Send + Sync>;

#[async_trait]
pub trait StreamingAsrProvider: Send + Sync {
    async fn transcribe(
        &self,
        audio: mpsc::Receiver<Vec<u8>>,
        preview: Preview,
        cancel: CancellationToken,
    ) -> Result<String>;
    async fn test(&self) -> Result<()>;
}
