//! Product MIDI surface. The Phase 4 driver is compiled only for regression tests.
#[cfg(test)]
mod legacy;
mod property;
mod router;
#[path = "midi/cycles.rs"]
mod thru;
mod winrt;
use chainhub::config::midi::{Device, Settings};
pub use router::{Router, Step};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tokio::sync::Notify;
use uuid::Uuid;
#[derive(Clone, Copy, Debug)]
pub struct Request {
    pub root: Uuid,
    pub execution: u64,
    pub id: u64,
    pub generation: u64,
    pub output: Uuid,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failed(u32),
    Disconnected,
    Expired,
    Unknown,
    Cancelled,
}
impl Outcome {
    pub fn diagnostic(self) -> serde_json::Value {
        use serde_json::json;
        let code = match self {
            Self::Success => "dispatch.stale_success",
            Self::Failed(n) => {
                return json!({"code":"midi.send_failed","args":{"code":format!("{n:08X}")}});
            }
            Self::Disconnected => "midi.unsent",
            Self::Expired => "midi.timeout",
            Self::Unknown => "midi.unknown",
            Self::Cancelled => "midi.canceled",
        };
        json!({"code":code})
    }
}
impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Success => "送信API成功",
            Self::Failed(code) => {
                return write!(
                    f,
                    "送信API失敗 (0x{code:08X})。出力の接続を確認してください"
                );
            }
            Self::Disconnected => "未送信・出力切断。Settings で接続を確認してください",
            Self::Expired => "未送信・待機期限超過。出力の負荷を確認してください",
            Self::Unknown => "送信開始後の結果不明。期限後に遅れて到達する可能性あり。自動再送なし",
            Self::Cancelled => "送信前に取消",
        })
    }
}
#[cfg(test)]
pub(crate) use winrt::managed::v6::simulated_io;
pub(crate) use winrt::managed::v6::{Midi, Receipt};
const CAP: usize = 256;
pub(crate) const PAIR_LIMIT: usize = chainhub::config::midi::LIMIT * (CAP + 1);
const SECOND: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug)]
struct Short {
    status: u8,
    data: [u8; 2],
    len: u8,
}
fn short_len(status: u8) -> Option<u8> {
    Some(match status {
        0x80..=0xbf | 0xe0..=0xef | 0xf2 => 3,
        0xc0..=0xdf | 0xf1 | 0xf3 => 2,
        0xf6 | 0xf8 | 0xfa..=0xfc | 0xfe | 0xff => 1,
        _ => return None,
    })
}
impl Short {
    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != short_len(*bytes.first()?)? as usize
            || bytes[1..].iter().any(|b| *b >= 128)
        {
            return None;
        }
        let mut data = [0; 2];
        data[..bytes.len() - 1].copy_from_slice(&bytes[1..]);
        Some(Self {
            status: bytes[0],
            data,
            len: bytes.len() as u8,
        })
    }
    fn len(self) -> usize {
        self.len as usize
    }
    fn packed(self) -> u32 {
        u32::from_le_bytes([self.status, self.data[0], self.data[1], 0])
    }
}
