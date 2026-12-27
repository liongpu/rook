//! Broker-side frame references bind the worker artifact to this session/document.
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    frame: String,
    mime: String,
    bytes: usize,
    width: u32,
    height: u32,
    revision: u64,
    chunk_bytes: usize,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Chunk {
    frame: String,
    mime: String,
    encoding: String,
    offset: usize,
    bytes: usize,
    total_bytes: usize,
    revision: u64,
    width: u32,
    height: u32,
    data: String,
}
pub struct Capture {
    public: String,
    meta: Metadata,
    embedded: BTreeMap<usize, Embedded>,
}
#[derive(Clone)]
pub struct Embedded {
    pub session: String,
    pub native: String,
    pub descendants: BTreeMap<usize, Embedded>,
}
fn result(value: &Value) -> Result<&str, String> {
    value
        .pointer("/page/result")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing native PNG result".into())
}
impl Capture {
    pub fn new(value: &Value, public: String) -> Result<Self, String> {
        Self::from_native(result(value)?, public)
    }
    pub fn from_native(result: &str, public: String) -> Result<Self, String> {
        let meta: Metadata =
            serde_json::from_str(result).map_err(|e| format!("invalid PNG metadata: {e}"))?;
        if meta.mime != "image/png"
            || meta.frame.len() > 128
            || meta.frame.is_empty()
            || meta.bytes == 0
            || meta.bytes > 16 * 1024 * 1024 + 65536
            || meta.width == 0
            || meta.height == 0
            || meta.width > 16384
            || meta.height > 16384
            || u64::from(meta.width) * u64::from(meta.height) > 4_194_304
            || meta.chunk_bytes != 32768
        {
            return Err("invalid PNG capture bounds".into());
        }
        Ok(Self {
            public,
            meta,
            embedded: BTreeMap::new(),
        })
    }
    pub fn set_embedded(&mut self, embedded: BTreeMap<usize, Embedded>) {
        self.embedded = embedded;
    }
    pub fn embedded(&self) -> &BTreeMap<usize, Embedded> {
        &self.embedded
    }
    pub fn native_id(&self) -> &str {
        &self.meta.frame
    }
    pub fn byte_count(&self) -> usize {
        self.meta.bytes
    }
    pub fn viewport(&self) -> rook_protocol::Viewport {
        rook_protocol::Viewport {
            width: self.meta.width,
            height: self.meta.height,
        }
    }
    pub fn metadata(&self) -> Result<String, String> {
        let mut value = serde_json::to_value(&self.meta).map_err(|e| e.to_string())?;
        value["frame"] = self.public.clone().into();
        Ok(value.to_string())
    }
    pub fn point(&self, frame: &str, x: f64, y: f64) -> Result<String, String> {
        if self.public != frame {
            return Err("stale or foreign PNG frame".into());
        }
        if !x.is_finite()
            || !y.is_finite()
            || x < 0.
            || y < 0.
            || x >= f64::from(self.meta.width)
            || y >= f64::from(self.meta.height)
        {
            return Err("point outside PNG frame".into());
        }
        Ok(self.meta.frame.clone())
    }
    pub fn native(&self, frame: &str, offset: usize, length: usize) -> Result<String, String> {
        if self.public != frame {
            return Err("stale or foreign PNG frame".into());
        }
        if length == 0 || length > 32768 || offset >= self.meta.bytes {
            return Err("invalid PNG chunk range".into());
        }
        Ok(self.meta.frame.clone())
    }
    pub fn chunk(
        &self,
        value: &Value,
        frame: &str,
        offset: usize,
        length: usize,
    ) -> Result<String, String> {
        self.native(frame, offset, length)?;
        let mut c = self.validate_chunk(result(value)?, offset, length)?;
        c.frame = self.public.clone();
        serde_json::to_string(&c).map_err(|e| e.to_string())
    }
    pub fn native_chunk(
        &self,
        result: &str,
        offset: usize,
        length: usize,
    ) -> Result<String, String> {
        Ok(self.validate_chunk(result, offset, length)?.data)
    }
    fn validate_chunk(&self, result: &str, offset: usize, length: usize) -> Result<Chunk, String> {
        if offset >= self.meta.bytes || length == 0 || length > 32768 {
            return Err("invalid PNG chunk range".into());
        }
        let c: Chunk =
            serde_json::from_str(result).map_err(|e| format!("invalid PNG chunk: {e}"))?;
        let expected = length.min(self.meta.bytes - offset);
        if c.frame != self.meta.frame
            || c.mime != "image/png"
            || c.encoding != "base64"
            || c.offset != offset
            || c.bytes != expected
            || c.total_bytes != self.meta.bytes
            || c.revision != self.meta.revision
            || c.width != self.meta.width
            || c.height != self.meta.height
            || c.data.len() > 44 * 1024
        {
            return Err("invalid PNG chunk metadata/bounds".into());
        }
        let data = base64::engine::general_purpose::STANDARD
            .decode(&c.data)
            .map_err(|_| "invalid PNG chunk base64")?;
        if data.len() != expected {
            return Err("PNG chunk size mismatch".into());
        }
        Ok(c)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn value(v: Value) -> Value {
        serde_json::json!({"page":{"result":v.to_string()}})
    }
    #[test]
    fn public_frame_references_bind_identical_native_ids_to_the_session() {
        let v = value(
            serde_json::json!({"frame":"1:1","mime":"image/png","bytes":4,"width":1,"height":1,"revision":3,"chunk_bytes":32768}),
        );
        let a = Capture::new(&v, "sessionA:frame1".into()).unwrap();
        let b = Capture::new(&v, "sessionB:frame1".into()).unwrap();
        assert!(a.native("sessionB:frame1", 0, 1).is_err());
        assert!(a.point("sessionA:frame1", 0.5, 0.5).is_ok());
        assert!(a.point("sessionA:frame1", 1., 0.).is_err());
        assert!(b.native("sessionA:frame1", 0, 1).is_err());
        assert!(a.native("sessionA:frame1", 4, 1).is_err());
        let mut c = serde_json::json!({"frame":"1:1","mime":"image/png","encoding":"base64","offset":0,"bytes":4,"total_bytes":4,"revision":3,"width":1,"height":1,"data":"AQIDBA=="});
        assert!(
            a.chunk(&value(c.clone()), "sessionA:frame1", 0, 32768)
                .unwrap()
                .contains("sessionA:frame1")
        );
        c["revision"] = 4.into();
        assert!(a.chunk(&value(c), "sessionA:frame1", 0, 32768).is_err());
    }
}
