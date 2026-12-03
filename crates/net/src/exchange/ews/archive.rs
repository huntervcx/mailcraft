//! EWS: the account's online archive (its second mailbox, on the same server), listed as a
//! folder of its own beside the mail folders.

use super::*;

/// The distinguished folder an online archive's mail folders hang under.
const ARCHIVE_ROOT: &str = "archivemsgfolderroot";

impl Client {
    /// The online archive's mail folders, under a folder named for it (`top`), or none when the
    /// account has no archive (Exchange answers a request for it with an error, as it does a
    /// server that doesn't know it: Exchange 2010 before its first service pack). The archive is
    /// the account's own, so its folders are asked for as the account's, with no mailbox named.
    pub(super) fn archive_folders(&self, top: &str) -> Result<Vec<Mailbox>> {
        let root = format!("<t:DistinguishedFolderId Id=\"{ARCHIVE_ROOT}\"/>");
        let found = self.call_one(&format!(
            "<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape><m:FolderIds>{root}</m:FolderIds></m:GetFolder>"
        ));
        let root_id = match found {
            Ok(m) => m.find("FolderId").and_then(|f| f.attr("Id")).map(str::to_string),
            // No archive (one may be turned on later, so it's asked for at each listing), or
            // none this server knows: left out.
            Err(NetError::Protocol(_) | NetError::No(_) | NetError::Bad(_)) => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let Some(root_id) = root_id else { return Ok(Vec::new()) };
        // Its Outbox and the like stay out, as the mailbox's own do; its other folders are just
        // folders (a Deleted Items there isn't where this account's deletions go).
        let mut out = vec![Mailbox { id: root_id.clone(), name: top.to_string(), parent: None, role: FolderRole::Other, total: 0, unread: 0 }];
        for mut m in self.mail_folders(&root, &[], MAX_FOLDERS.saturating_sub(1))? {
            // One whose parent isn't said goes under the one named for the archive.
            m.parent = m.parent.or_else(|| Some(root_id.clone()));
            if m.parent.as_deref() == Some(root_id.as_str()) && is_outbox(&m) {
                continue;
            }
            out.push(m);
        }
        keep_rooted(&mut out);
        Ok(out)
    }
}

/// Whether a folder right under the archive's root is one of the server's bookkeeping folders
/// the mailbox's own listing keeps out (its Outbox).
fn is_outbox(m: &Mailbox) -> bool {
    m.name.eq_ignore_ascii_case("outbox")
}

/// The name the archive's folder has in the list (as Outlook names it, with the address).
pub(crate) fn archive_name(email: &str) -> String {
    format!("Online Archive - {email}")
}
