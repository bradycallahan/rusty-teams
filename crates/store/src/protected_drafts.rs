//! The managed cache remains in memory. Only drafts go here, after identity sync.
//! The database never receives plaintext, including in its rollback journal.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use zeroize::{Zeroize, Zeroizing};

use crate::{AttachmentImage, DraftRecord, Error, Result, Store};

pub const DRAFT_FOLDER: &str = "protected-drafts";

pub(crate) struct Vault {
    owner: Option<([u8; 32], PathBuf)>,
}

impl Store {
    pub fn open_with_protected_drafts(scope: &Path) -> Result<Self> {
        let mut store = Self::open_in_memory()?;
        store.draft_scope = Some(scope.to_owned());
        Ok(store)
    }

    pub(crate) fn protected_drafts(&self, scope: &Path) -> Result<Vault> {
        let identity: Option<(String, String)> = self
            .read()?
            .query_row(
                "SELECT u.value, t.value FROM meta u, meta t
             WHERE u.key='me_user_id' AND t.key='me_tenant_id'
             AND trim(u.value) <> '' AND trim(t.value) <> ''",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((user, tenant)) = identity else {
            return Ok(Vault { owner: None });
        };
        if !scope.is_absolute() {
            return Err(Error::ProtectedDraft);
        }
        let encoded = serde_json::to_vec(&("RustyTeamsLab/v1", scope, user, tenant))
            .map_err(|_| Error::ProtectedDraft)?;
        let owner = Sha256::digest(encoded);
        let path = scope
            .with_file_name(DRAFT_FOLDER)
            .join(format!("{owner:x}.sqlite3"));
        Ok(Vault {
            owner: Some((owner.into(), path)),
        })
    }
}

// The optional entropy binds each field to its account, conversation and purpose.
// It is not a second secret. DPAPI uses the current Windows user, never machine scope.
fn transform(input: &[u8], entropy: &[u8], protect: bool) -> Result<Zeroizing<Vec<u8>>> {
    fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: bytes.len().try_into().map_err(|_| Error::ProtectedDraft)?,
            pbData: bytes.as_ptr().cast_mut(),
        })
    }
    let data = blob(input)?;
    let bound = blob(entropy)?;
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: both input buffers live through the call and are read-only per DPAPI.
    // On success DPAPI returns a LocalAlloc buffer with the stated length.
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &data,
                null(),
                &bound,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &data,
                null_mut(),
                &bound,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(Error::ProtectedDraft);
        }
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

type Header = (String, String, String, DateTime<Utc>);
type Image = (String, String, String, Option<u32>, Option<u32>);

fn key(owner: &[u8; 32], id: &str) -> [u8; 32] {
    Sha256::new()
        .chain_update(owner)
        .chain_update(id.as_bytes())
        .finalize()
        .into()
}

fn seal<T: serde::Serialize>(key: &[u8], field: u8, value: &T) -> Result<Zeroizing<Vec<u8>>> {
    let bytes = Zeroizing::new(serde_json::to_vec(value).map_err(|_| Error::ProtectedDraft)?);
    transform(&bytes, &[key, &[field]].concat(), true)
}

fn unseal<T: serde::de::DeserializeOwned>(key: &[u8], field: u8, data: &[u8]) -> Result<T> {
    let bytes = transform(data, &[key, &[field]].concat(), false)?;
    serde_json::from_slice(&bytes).map_err(|_| Error::ProtectedDraft)
}

impl Vault {
    fn open(&self, create: bool) -> Result<Option<([u8; 32], Connection)>> {
        let Some((owner, path)) = &self.owner else {
            return if create {
                Err(Error::ProtectedDraft)
            } else {
                Ok(None)
            };
        };
        if create {
            std::fs::create_dir_all(path.parent().ok_or(Error::ProtectedDraft)?)
                .map_err(|_| Error::ProtectedDraft)?;
        } else if !path.try_exists().map_err(|_| Error::ProtectedDraft)? {
            return Ok(None);
        }
        let db = Connection::open(path)?;
        db.pragma_update(None, "trusted_schema", "OFF")?;
        db.pragma_update(None, "secure_delete", "ON")?;
        if create {
            db.execute_batch(
                "CREATE TABLE IF NOT EXISTS sealed (
                id BLOB PRIMARY KEY, body BLOB NOT NULL, images BLOB NOT NULL
            ) WITHOUT ROWID",
            )?;
        }
        Ok(Some((*owner, db)))
    }

    pub(crate) fn save(&self, record: &DraftRecord, text_only: bool) -> Result<()> {
        let (owner, db) = self.open(true)?.ok_or(Error::ProtectedDraft)?;
        let id = key(&owner, &record.conversation_id);
        let body = seal(
            &id,
            1,
            &(
                &record.conversation_id,
                &record.preview,
                &record.payload,
                record.updated_at,
            ),
        )?;
        if text_only
            && db.execute(
                "UPDATE sealed SET body=?2 WHERE id=?1",
                params![id.as_slice(), body.as_slice()],
            )? == 1
        {
            return Ok(());
        }
        let images: Vec<_> = record
            .images
            .iter()
            .map(|i| {
                (
                    &i.name,
                    &i.format,
                    STANDARD.encode(&i.bytes),
                    i.width,
                    i.height,
                )
            })
            .collect();
        let encrypted = seal(&id, 2, &images)?;
        db.execute(
            "INSERT OR REPLACE INTO sealed VALUES (?1, ?2, ?3)",
            params![id.as_slice(), body.as_slice(), encrypted.as_slice()],
        )?;
        Ok(())
    }

    pub(crate) fn get(&self, conversation: &str) -> Result<Option<DraftRecord>> {
        if self.owner.is_none() {
            return Err(Error::ProtectedDraft);
        }
        let Some((owner, db)) = self.open(false)? else {
            return Ok(None);
        };
        let id = key(&owner, conversation);
        let row: Option<(Vec<u8>, Vec<u8>)> = db
            .query_row(
                "SELECT body, images FROM sealed WHERE id=?1",
                [id.as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((body, encrypted)) = row else {
            return Ok(None);
        };
        let (conversation_id, preview, payload, updated_at): Header = unseal(&id, 1, &body)?;
        if conversation_id != conversation {
            return Err(Error::ProtectedDraft);
        }
        let images: Vec<Image> = unseal(&id, 2, &encrypted)?;
        let images = images
            .into_iter()
            .map(|(name, format, bytes, width, height)| {
                Ok(AttachmentImage {
                    name,
                    format,
                    width,
                    height,
                    bytes: STANDARD.decode(bytes).map_err(|_| Error::ProtectedDraft)?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Some(DraftRecord {
            conversation_id,
            preview,
            payload,
            updated_at,
            images,
        }))
    }

    pub(crate) fn delete(&self, conversation: &str) -> Result<()> {
        if let Some((owner, db)) = self.open(false)? {
            db.execute(
                "DELETE FROM sealed WHERE id=?1",
                [key(&owner, conversation).as_slice()],
            )?;
        }
        Ok(())
    }

    pub(crate) fn previews(&self) -> Result<HashMap<String, String>> {
        let mut previews = HashMap::new();
        if let Some((owner, db)) = self.open(false)? {
            let mut stmt = db.prepare("SELECT id, body FROM sealed")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let id = row
                    .get_ref(0)?
                    .as_blob()
                    .map_err(|_| Error::ProtectedDraft)?;
                let body: Vec<u8> = row.get(1)?;
                if let Ok((chat, preview, _, _)) = unseal::<Header>(id, 1, &body)
                    && key(&owner, &chat).as_slice() == id
                {
                    previews.insert(chat, preview);
                }
            }
        }
        Ok(previews)
    }
}
