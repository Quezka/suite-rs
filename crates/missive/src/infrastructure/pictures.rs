//! remote pictures, only after user asks ; public internet only (`remote_image_allowed`), size capped

use std::io::Read;
use std::time::Duration;

use crate::application::ports::PictureFetch;
use crate::domain::sanitize::remote_image_allowed;

const MAX: u64 = 5_000_000;

pub struct HttpPictures;

impl PictureFetch for HttpPictures {
    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        if !remote_image_allowed(url) {
            return None;
        }
        // no redirects: a redirect could point at user's own network
        let agent = ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(20)).build();
        let r = agent.get(url).set("User-Agent", "Missive").call().ok()?;
        let mut buf = Vec::new();
        r.into_reader().take(MAX).read_to_end(&mut buf).ok()?;
        Some(buf)
    }
}
