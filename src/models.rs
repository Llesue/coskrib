use serde::Serialize;

pub fn anon_name(anon_number: i64) -> String {
    if anon_number <= 9999 {
        format!("Anon{anon_number:04}")
    } else {
        format!("Anon{anon_number}")
    }
}

#[derive(Clone, Debug)]
pub struct Identity {
    pub id: String,
    pub anon_number: i64,
}

impl Identity {
    pub fn anon_name(&self) -> String {
        anon_name(self.anon_number)
    }
}

#[derive(Clone, Debug)]
pub struct Article {
    pub id: String,
    pub slug: String,
    pub owner_hash: Option<String>,
    pub visibility: String,
    pub pin_hash: Option<String>,
    pub pin_version: i64,
    pub locked: bool,
    pub indexable: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Article {
    pub fn is_private(&self) -> bool {
        self.visibility == "private"
    }

    pub fn is_indexable(&self) -> bool {
        !self.is_private() && self.indexable
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentDto {
    pub id: String,
    pub url: String,
    pub filename: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicArticleDto {
    pub slug: String,
    pub visibility: String,
    pub locked: bool,
    pub indexable: bool,
    pub is_owner: bool,
    pub is_member: bool,
    pub can_edit: bool,
    pub ownerless: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Article {
    pub fn public_dto(&self, is_owner: bool, is_member: bool) -> PublicArticleDto {
        PublicArticleDto {
            slug: self.slug.clone(),
            visibility: self.visibility.clone(),
            locked: self.locked,
            indexable: self.is_indexable(),
            is_owner,
            is_member,
            can_edit: is_owner || is_member,
            ownerless: self.owner_hash.is_none(),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeDto {
    pub anon_name: String,
    pub anon_number: i64,
}

impl From<&Identity> for MeDto {
    fn from(identity: &Identity) -> Self {
        Self {
            anon_name: identity.anon_name(),
            anon_number: identity.anon_number,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentSnapshotDto {
    pub markdown: String,
    pub text: String,
    pub updated_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArticleStateDto {
    pub article: PublicArticleDto,
    pub me: MeDto,
    pub document: DocumentSnapshotDto,
}

#[derive(Clone, Debug)]
pub struct DocumentRow {
    pub state: Vec<u8>,
    pub content_md: String,
    pub content_text: String,
    pub updated_at: i64,
}
