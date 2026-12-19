//! Sending files the user picked.

use std::path::{Path, PathBuf};

use chrono::Local;
use gpui::{AppContext as _, Context, Task};
use natizap_outbox::PrepareError;
use natizap_playback::{Heard, NoteTake, save_recording};
use natizap_protocol::{ActionError, ChatId, ContentKind, Media, MediaOrigin, Outgoing, Reply};

use super::Pane;
use super::sending::outgoing_message;
use super::{Input, MessageLog, MessageSent};
use crate::media::Fetch;
use crate::message::{MessageChange, ViewOnce};
use crate::send_preview::SendAs;
use natizap_outbox::{prepare, video_note};

impl MessageLog {
    /// Sends each file to the open chat as a message of its own, with its
    /// caption, the first replying to `reply`, as the phone does. Each
    /// shows in the chat as soon as it is read, before WhatsApp has it.
    pub(crate) fn send_files(
        &mut self,
        pane: Pane,
        files: Vec<(PathBuf, Option<String>)>,
        mut reply: Option<Reply>,
        send_as: SendAs,
        cx: &mut Context<Self>,
    ) {
        for (path, caption) in files {
            let Some((chat, local_id, sent_at)) = self.next_outgoing(pane) else {
                return;
            };
            let reply = reply.take();
            let media_dir = self.media_dir.clone();
            let (id, origin_chat) = (local_id.clone(), chat.clone());
            cx.spawn(async move |this, cx| {
                let prepared = cx
                    .background_spawn(async move {
                        prepare_kept(&path, caption, send_as, &id, origin_chat, &media_dir)
                    })
                    .await;
                match prepared {
                    Ok((outgoing, kept)) => {
                        let _ = this.update(cx, |log, cx| {
                            log.send_prepared(chat, local_id, sent_at, reply, outgoing, kept, cx)
                                .detach();
                        });
                    }
                    Err(error) => tracing::warn!(%error, "could not send a file"),
                }
            })
            .detach();
        }
    }

    /// Sends the file at `path` to `chat`, whether it is on screen or not,
    /// with `caption`, as the attach button sends it: photos and videos as
    /// such, anything else as a document with its file name.
    ///
    /// # Errors
    ///
    /// The task fails when the file cannot be read, is larger than
    /// WhatsApp takes, or WhatsApp does not accept it; it resolves to the
    /// id WhatsApp gave it otherwise.
    pub fn send_file_to(
        &mut self,
        chat: ChatId,
        path: PathBuf,
        caption: Option<String>,
        cx: &mut Context<Self>,
    ) -> Task<Result<String, FileNotSent>> {
        let (local_id, sent_at) = (self.next_local_id(), Local::now().timestamp());
        let media_dir = self.media_dir.clone();
        let (id, origin_chat) = (local_id.clone(), chat.clone());
        cx.spawn(async move |this, cx| {
            let (outgoing, kept) = cx
                .background_spawn(async move {
                    prepare_kept(&path, caption, SendAs::Media, &id, origin_chat, &media_dir)
                })
                .await?;
            let sending = this
                .update(cx, |log, cx| {
                    log.send_prepared(chat, local_id, sent_at, None, outgoing, kept, cx)
                })
                .map_err(|_| FileNotSent::Closing)?;
            Ok(sending.await?)
        })
    }

    /// Sends what the microphone heard as a voice note to the open chat,
    /// replying to `reply`. It is encoded off the UI thread.
    pub fn send_voice(
        &mut self,
        pane: Pane,
        heard: Heard,
        reply: Option<Reply>,
        cx: &mut Context<Self>,
    ) {
        let Some((chat, local_id, sent_at)) = self.next_outgoing(pane) else {
            return;
        };
        let media_dir = self.media_dir.clone();
        let id = local_id.clone();
        cx.spawn(async move |this, cx| {
            let prepared = cx
                .background_spawn(async move {
                    std::fs::create_dir_all(&media_dir).map_err(|error| error.to_string())?;
                    let recorded = media_dir.join(format!("{id}.ogg"));
                    let recording =
                        save_recording(&heard, &recorded).map_err(|error| error.to_string())?;
                    let bytes = std::fs::read(&recorded).map_err(|error| error.to_string())?;
                    let outgoing = Outgoing {
                        kind: ContentKind::VoiceMessage,
                        bytes,
                        mime: "audio/ogg; codecs=opus".to_owned(),
                        file_name: None,
                        caption: None,
                        thumbnail: None,
                        width: None,
                        height: None,
                        seconds: Some(recording.seconds),
                        waveform: Some(recording.waveform),
                        view_once: false,
                        gif: false,
                        round: false,
                    };
                    Ok::<_, String>((outgoing, recorded))
                })
                .await;
            match prepared {
                Ok((outgoing, kept)) => {
                    let _ = this.update(cx, |log, cx| {
                        log.send_prepared(chat, local_id, sent_at, reply, outgoing, kept, cx)
                            .detach();
                    });
                }
                Err(error) => tracing::warn!(%error, "could not send a voice note"),
            }
        })
        .detach();
    }

    /// Sends the video note `take` to the open chat, replying to `reply`.
    /// It is encoded off the UI thread.
    pub(crate) fn send_note(
        &mut self,
        pane: Pane,
        take: NoteTake,
        reply: Option<Reply>,
        cx: &mut Context<Self>,
    ) {
        let Some((chat, local_id, sent_at)) = self.next_outgoing(pane) else {
            return;
        };
        let media_dir = self.media_dir.clone();
        let id = local_id.clone();
        cx.spawn(async move |this, cx| {
            let prepared = cx
                .background_spawn(async move {
                    std::fs::create_dir_all(&media_dir).map_err(|error| error.to_string())?;
                    let recorded = media_dir.join(format!("{id}.mp4"));
                    let outgoing =
                        video_note(&take, &recorded).map_err(|error| error.to_string())?;
                    Ok::<_, String>((outgoing, recorded))
                })
                .await;
            match prepared {
                Ok((outgoing, kept)) => {
                    let _ = this.update(cx, |log, cx| {
                        log.send_prepared(chat, local_id, sent_at, reply, outgoing, kept, cx)
                            .detach();
                    });
                }
                Err(error) => tracing::warn!(%error, "could not send a video note"),
            }
        })
        .detach();
    }

    /// Files and sends one prepared file; the task resolves to the id
    /// WhatsApp gave it.
    #[expect(
        clippy::too_many_arguments,
        reason = "one message's parts, gathered once by send_files"
    )]
    fn send_prepared(
        &mut self,
        chat: ChatId,
        local_id: String,
        sent_at: i64,
        reply: Option<Reply>,
        outgoing: Outgoing,
        kept: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<Result<String, ActionError>> {
        let mut message = outgoing_message(&chat, &local_id, sent_at, reply.as_ref());
        message.kind = outgoing.kind;
        message.text.clone_from(&outgoing.caption);
        message.media = Some(describe(&outgoing));
        message.media_file = Some(kept);
        message.view_once = outgoing.view_once.then_some(ViewOnce::Sent);
        self.file_sending(message, cx);
        cx.emit(MessageSent {
            chat: chat.clone(),
            kind: outgoing.kind,
            text: outgoing.caption.clone().unwrap_or_default(),
            sent_at,
        });

        let sending = self
            .protocol
            .read(cx)
            .send_media(&chat, outgoing, reply, cx);
        let inputs = self.inputs.clone();
        cx.background_spawn(async move {
            let sent = sending.await;
            let change = match &sent {
                Ok(sent) => MessageChange::Accepted {
                    chat,
                    local_id,
                    id: sent.id.clone(),
                    media: Some(sent.media.clone()),
                    secret: None,
                },
                Err(error) => {
                    tracing::warn!(%error, "file not sent");
                    MessageChange::Rejected { chat, local_id }
                }
            };
            // Only fails while shutting down, when nothing is left to update.
            let _ = inputs.send(Input::from(change)).await;
            sent.map(|sent| sent.id)
        })
    }
}

/// Why a file was not sent.
#[derive(Debug, thiserror::Error)]
pub enum FileNotSent {
    /// The file could not be read, or is larger than WhatsApp takes.
    #[error(transparent)]
    Prepare(#[from] PrepareError),
    /// The copy the chat shows could not be kept.
    #[error("could not keep a copy of the file: {0}")]
    Keep(#[from] std::io::Error),
    /// WhatsApp did not accept it.
    #[error(transparent)]
    Sent(#[from] ActionError),
    /// natizap closed before it was sent.
    #[error("natizap is closing")]
    Closing,
}

/// Reads `path` and makes it ready to send with `caption`, as `send_as`
/// says, keeping the copy the bubble shows and plays (the very bytes sent)
/// in `media_dir`, under the message `id` in `chat`.
///
/// Blocks on file reads, decoding and writes; run it off the UI thread.
fn prepare_kept(
    path: &Path,
    caption: Option<String>,
    send_as: SendAs,
    id: &str,
    chat: ChatId,
    media_dir: &Path,
) -> Result<(Outgoing, PathBuf), FileNotSent> {
    let mut outgoing = prepare(path, caption, send_as == SendAs::Document)?;
    outgoing.view_once = send_as == SendAs::ViewOnce;
    let kept = Fetch {
        message_id: id.to_owned(),
        kind: outgoing.kind,
        media: describe(&outgoing),
        origin: MediaOrigin {
            chat,
            message_id: id.to_owned(),
            from_me: true,
            sender: None,
        },
    }
    .path_in(media_dir);
    std::fs::create_dir_all(media_dir)?;
    std::fs::write(&kept, &outgoing.bytes)?;
    Ok((outgoing, kept))
}

/// What the bubble shows of a file being sent, before WhatsApp says where it
/// lives.
fn describe(outgoing: &Outgoing) -> Media {
    Media {
        mime: Some(outgoing.mime.clone()),
        file_name: outgoing.file_name.clone(),
        size: u64::try_from(outgoing.bytes.len()).ok(),
        width: outgoing.width,
        height: outgoing.height,
        seconds: outgoing.seconds,
        thumbnail: outgoing.thumbnail.clone(),
        waveform: outgoing.waveform.clone(),
        gif: outgoing.gif,
        round: outgoing.round,
        ..Media::default()
    }
}
