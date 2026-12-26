//! Talking through the loudspeaker of the camera.

use crate::adpcm::State;
use crate::xml::{self, Element};
use crate::{Camera, Error, cmd};

/// A conversation. Dropping it hangs up.
pub struct Talk {
    camera: Camera,
    channel: u8,
    rate: u32,
    block: usize,
    waiting: Vec<i16>,
    state: State,
}

impl Camera {
    /// Starts to talk.
    pub async fn talk(&self, channel: u8) -> Result<Talk, Error> {
        let ability = self.ask(cmd::TALK_ABILITY, Some(channel), "").await?;
        let configs = ability.all("audioConfig");
        let config = configs.iter().find(|c| c.get("audioType") == Some("adpcm")).ok_or(Error::Unsupported)?;
        let number = |name, usual| config.number::<u32>(name).unwrap_or(usual);
        let (rate, precision) = (number("sampleRate", 16000), number("samplePrecision", 16));
        let block = number("lengthPerEncoder", 1024).clamp(64, 8192);
        let (duplex, mode) =
            (first(&ability, "duplex", "FDX"), first(&ability, "audioStreamMode", "followVideoStream"));
        let inside = format!(
            "<channelId>{channel}</channelId>\n<duplex>{duplex}</duplex>\n<audioStreamMode>{mode}</audioStreamMode>\n\
             <audioConfig>\n<audioType>adpcm</audioType>\n<sampleRate>{rate}</sampleRate>\n\
             <samplePrecision>{precision}</samplePrecision>\n<lengthPerEncoder>{block}</lengthPerEncoder>\n\
             <soundTrack>mono</soundTrack>\n</audioConfig>"
        );
        let body = xml::body("TalkConfig", &inside);
        if let Err(Error::Refused(_)) = self.ask(cmd::TALK_START, Some(channel), &body).await {
            // Somebody was cut off in the middle, and the camera still thinks that they are there.
            let _ = self.ask(cmd::TALK_STOP, Some(channel), "").await;
            self.ask(cmd::TALK_START, Some(channel), &body).await?;
        }
        let block = block as usize & !1;
        Ok(Talk { camera: self.clone(), channel, rate, block, waiting: Vec::new(), state: State::default() })
    }
}

fn first(ability: &Element, name: &str, usual: &str) -> String {
    let all = ability.all(name);
    let texts = || all.iter().map(|e| e.text.as_str()).filter(|t| !t.is_empty());
    xml::escape(texts().find(|t| *t == usual).or_else(|| texts().next()).unwrap_or(usual)).into_owned()
}

impl Talk {
    /// Samples per second that it takes, of one channel.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Says something. It is sent in blocks: the end waits for the rest of its block.
    pub async fn say(&mut self, samples: &[i16]) -> Result<(), Error> {
        self.waiting.extend_from_slice(samples);
        while self.waiting.len() >= self.block {
            let sound = self.state.encode(&self.waiting[..self.block]);
            self.waiting.drain(..self.block);
            // The length twice, a mark, and half of the size of the block in words.
            let len = (sound.len() + 4) as u16;
            let mut data = b"01wb".to_vec();
            data.extend_from_slice(&len.to_le_bytes());
            data.extend_from_slice(&len.to_le_bytes());
            data.extend_from_slice(&[0, 1]);
            data.extend_from_slice(&(((sound.len() - 4) / 2 + 2) as u16).to_le_bytes());
            data.extend_from_slice(&sound);
            self.camera.tell(cmd::TALK, self.channel, &data).await?;
        }
        Ok(())
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        let (camera, channel) = (self.camera.clone(), self.channel);
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move { drop(camera.ask(cmd::TALK_STOP, Some(channel), "").await) });
        }
    }
}
