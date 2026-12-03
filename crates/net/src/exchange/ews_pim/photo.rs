//! A contact's picture. Exchange keeps it as a file attached to the contact (`ContactPicture.jpg`,
//! flagged `IsContactPhoto`), which the contact's `HasPicture` says is there: read into the card's
//! `PHOTO`, and made again as that file when the contact is written (a changed contact is made
//! again whole, which would drop its picture otherwise).

use std::collections::HashMap;

use mailcraft_model::vcard::Card;

use super::*;

/// Pictures asked for in one `GetAttachment`: they're up to [`MAX_PHOTO`] each, in base64.
const PICTURES_AT_ONCE: usize = 8;
/// Pictures read in one pass at most.
const MAX_PICTURES: usize = 2000;
const MAX_PHOTO: usize = crate::ews::MAX_PHOTO;

/// The id of the attachment holding the picture of a contact as `GetItem` gave it, when it has
/// one of a size that is read.
fn picture_id(it: &El) -> Option<String> {
    let files = it.child("Attachments")?;
    let file = files.children("FileAttachment").find(|f| f.text_of("IsContactPhoto").is_some_and(|v| v.trim() == "true"))?;
    let size = file.text_of("Size").and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0);
    if size > MAX_PHOTO {
        log::info!("a contact's picture of {size} bytes isn't read");
        return None;
    }
    file.child("AttachmentId").and_then(|a| a.attr("Id")).map(str::to_string)
}

/// The kind of picture `data` is, by how it starts: what `Card::set_photo` and Exchange's file
/// name take. `None` for what isn't a picture of a kind a card keeps.
pub(super) fn kind_of(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0xFF, 0xD8]) {
        Some("jpeg")
    } else if data.starts_with(b"\x89PNG") {
        Some("png")
    } else if data.starts_with(b"GIF8") {
        Some("gif")
    } else if data.get(..4) == Some(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else {
        None
    }
}

/// The pictures of `items` (contacts as listed, with their attachments), by contact id: those
/// the server has, asked for a few at a time. `known` holds the contacts whose picture is
/// already at hand (not changed since it was read) and which aren't asked for again. A picture
/// the server won't give is left out (the contact has none here); a connection lost is an error.
pub(super) fn read_pictures(c: &Client, items: &[El], known: &HashMap<String, Vec<u8>>) -> Result<HashMap<String, Vec<u8>>> {
    let wanted: Vec<(String, String)> = items
        .iter()
        .filter_map(|it| {
            let id = it.child("ItemId")?.attr("Id")?;
            if known.contains_key(id) {
                return None;
            }
            Some((id.to_string(), picture_id(it)?))
        })
        .take(MAX_PICTURES)
        .collect();
    let mut found = HashMap::new();
    for chunk in wanted.chunks(PICTURES_AT_ONCE) {
        let ids: String = chunk.iter().map(|(_, a)| format!("<t:AttachmentId Id=\"{}\"/>", esc(a))).collect();
        let doc = match c.call(&format!("<m:GetAttachment><m:AttachmentShape/><m:AttachmentIds>{ids}</m:AttachmentIds></m:GetAttachment>")) {
            Ok(doc) => doc,
            Err(e @ (NetError::Protocol(_) | NetError::No(_) | NetError::Bad(_))) => {
                log::info!("contacts' pictures not read: {e}");
                continue;
            }
            Err(e) => return Err(e),
        };
        // One answer for each, in the order asked.
        for ((uid, _), m) in chunk.iter().zip(crate::ews::into_messages(doc)) {
            if m.attr("ResponseClass") == Some("Error") {
                log::info!("a contact's picture: {}", m.text_of("ResponseCode").unwrap_or("refused"));
                continue;
            }
            let Some(content) = m.find("Content").map(|c| c.text.trim()).filter(|t| !t.is_empty()) else { continue };
            // Base64 is four characters for three bytes: one too big isn't decoded at all.
            if content.len() / 4 * 3 > MAX_PHOTO {
                continue;
            }
            if let Some(bytes) = crate::ews::unb64(content).filter(|b| kind_of(b).is_some()) {
                found.insert(uid.clone(), bytes);
            }
        }
    }
    Ok(found)
}

/// The picture a card keeps, when it's one Exchange holds as a contact's picture.
pub(super) fn card_picture(card: &Card) -> Option<(&'static str, Vec<u8>)> {
    let data = mailcraft_mime::vcard_photo(&card.extra)?;
    Some((kind_of(&data)?, data))
}

/// A contact's picture attached to it, as Outlook does: the file `ContactPicture`, flagged as its
/// photo. Its new change key.
pub(super) fn attach_picture(c: &Client, (id, key): (&str, &str), kind: &str, data: &[u8]) -> Result<String> {
    let (ext, media) = if kind == "jpeg" { ("jpg", "image/jpeg".to_string()) } else { (kind, format!("image/{kind}")) };
    let m = c.call_one(&format!(
        "<m:CreateAttachment><m:ParentItemId Id=\"{}\" ChangeKey=\"{}\"/><m:Attachments><t:FileAttachment>\
         <t:Name>ContactPicture.{ext}</t:Name><t:ContentType>{media}</t:ContentType><t:IsContactPhoto>true</t:IsContactPhoto>\
         <t:Content>{}</t:Content></t:FileAttachment></m:Attachments></m:CreateAttachment>",
        esc(id),
        esc(key),
        mailcraft_model::base64::encode(data)
    ))?;
    Ok(m.find("AttachmentId").and_then(|a| a.attr("RootItemChangeKey")).unwrap_or(key).to_string())
}
