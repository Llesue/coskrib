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
    pub nickname: Option<String>,
    pub avatar_key: Option<String>,
}

impl Identity {
    pub fn anon_name(&self) -> String {
        anon_name(self.anon_number)
    }

    pub fn display_name(&self) -> String {
        match self
            .nickname
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            Some(nickname) => nickname.to_string(),
            None => self.anon_name(),
        }
    }

    pub fn avatar_url(&self) -> Option<String> {
        self.avatar_key
            .as_ref()
            .map(|_| format!("/api/avatars/{}", self.id))
    }
}

#[derive(Clone, Debug)]
pub struct OwnerToken {
    pub hash: String,
}

#[derive(Clone, Debug)]
pub struct ShareToken {
    pub hash: String,
    pub role: String,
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
    pub deleted_at: Option<i64>,
    pub owner_identity_id: Option<String>,
    pub pin_upgraded: bool,
    pub created_at: i64,
    pub updated_at: i64,
    /// Active paired/recovered owner device token hashes from `article_owners`.
    pub owner_tokens: Vec<String>,
    /// Active share-link token hashes with their roles.
    pub share_tokens: Vec<ShareToken>,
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
    /// One of `owner`, `editor`, `comment`, `viewer`.
    pub role: String,
    pub can_edit: bool,
    pub can_comment: bool,
    pub ownerless: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Article {
    pub fn public_dto(&self, is_owner: bool, is_member: bool) -> PublicArticleDto {
        let role = if is_owner {
            "owner"
        } else if is_member {
            "editor"
        } else {
            "viewer"
        };
        self.public_dto_with_role(is_owner, is_member, role)
    }

    pub fn public_dto_with_role(
        &self,
        is_owner: bool,
        is_member: bool,
        role: &str,
    ) -> PublicArticleDto {
        let can_edit = role == "owner" || role == "editor";
        PublicArticleDto {
            slug: self.slug.clone(),
            visibility: self.visibility.clone(),
            locked: self.locked,
            indexable: self.is_indexable(),
            is_owner,
            is_member,
            role: role.to_string(),
            can_edit,
            can_comment: can_edit || role == "comment",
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
    pub nickname: Option<String>,
    pub avatar_url: Option<String>,
}

impl From<&Identity> for MeDto {
    fn from(identity: &Identity) -> Self {
        Self {
            anon_name: identity.anon_name(),
            anon_number: identity.anon_number,
            nickname: identity.nickname.clone(),
            avatar_url: identity.avatar_url(),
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
    pub generation: i64,
    pub snapshot_version: i64,
    pub state_version: i64,
}
