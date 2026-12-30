//! Execution-only secret templates. Plans contain metadata, never values;
//! callers approve the original templates and pin their target before resolving.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use sqlx::{Postgres, Transaction};
use zeroize::{Zeroize, Zeroizing};

use super::{Field, Item, Provider, StoredProvider, Values, access, catalog, providers, store};
use crate::db::PgPool;
use crate::{Fault, nodes::Hub};

const MAX_INPUTS: usize = 256;
const MAX_REFERENCES: usize = 128;
const MAX_EXPANDED: usize = 1024 * 1024;
const MAX_MASKS: usize = 2048;
const MAX_MASK_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy)]
pub(crate) enum Destination<'a> {
    Node,
    Site(&'a str),
}

pub(crate) fn marked(input: &str) -> bool {
    input.contains("<vault:") || input.contains("<login:")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Saved,
    Login,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Transform {
    Plain,
    Base64,
    Url,
    Bearer,
    Basic,
    Join,
}

struct Reference {
    source: Source,
    revision: String,
    fields: Vec<String>,
    transform: Transform,
}

struct Occurrence {
    start: usize,
    end: usize,
    reference: usize,
}

struct Input {
    template: String,
    occurrences: Vec<Occurrence>,
}

struct Selection {
    source: Source,
    revision: String,
    fields: Vec<Field>,
    approval: bool,
}

pub(crate) struct Plan {
    inputs: Vec<Input>,
    references: Vec<Reference>,
    selections: Vec<Selection>,
    origin: Option<String>,
    epoch: i64,
    bot: i64,
    approved: bool,
}

// No Debug or serialization: values can leave only on the private transport.
pub(crate) struct Resolved {
    pub inputs: Vec<String>,
    pub masks: Vec<String>,
}

impl Drop for Resolved {
    fn drop(&mut self) {
        self.inputs.zeroize();
        self.masks.zeroize();
    }
}

pub(crate) async fn command_items(
    pool: &PgPool,
    device: i64,
    bot: i64,
    epoch: i64,
) -> Result<Vec<Item>, Fault> {
    access::command_items(pool, device, bot, epoch).await
}

fn revision(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn field_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id.as_bytes()[0].is_ascii_alphabetic()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn parse(token: &str) -> Result<Reference, Fault> {
    let (path, transform) = match token.split_once('|') {
        None => (token, Transform::Plain),
        Some((path, "base64")) => (path, Transform::Base64),
        Some((path, "url")) => (path, Transform::Url),
        Some((path, "bearer")) => (path, Transform::Bearer),
        Some((path, "basic")) => (path, Transform::Basic),
        Some((path, "join")) => (path, Transform::Join),
        _ => return Err(Fault::Invalid),
    };
    let mut parts = path.split(':');
    let source = match parts.next() {
        Some("vault") => Source::Saved,
        Some("login") => Source::Login,
        _ => return Err(Fault::Invalid),
    };
    let id = parts
        .next()
        .filter(|id| revision(id))
        .ok_or(Fault::Invalid)?;
    let fields: Vec<_> = parts.map(str::to_owned).collect();
    if !(1..=2).contains(&fields.len())
        || fields.iter().any(|id| !field_id(id))
        || (fields.len() == 2 && fields[0] == fields[1])
        || (fields.len() == 2
            && !matches!(
                transform,
                Transform::Base64 | Transform::Basic | Transform::Join
            ))
        || (fields.len() == 1 && matches!(transform, Transform::Basic | Transform::Join))
        || (source == Source::Login
            && fields
                .iter()
                .any(|id| !matches!(id.as_str(), "username" | "password" | "code")))
    {
        return Err(Fault::Invalid);
    }
    Ok(Reference {
        source,
        revision: id.into(),
        fields,
        transform,
    })
}

fn templates(inputs: &[&str]) -> Result<(Vec<Input>, Vec<Reference>), Fault> {
    if inputs.is_empty()
        || inputs.len() > MAX_INPUTS
        || inputs.iter().map(|input| input.len()).sum::<usize>() > super::MAX_BYTES
    {
        return Err(Fault::Invalid);
    }
    let mut references = Vec::new();
    let mut parsed = Vec::with_capacity(inputs.len());
    for template in inputs {
        let mut at = 0;
        let mut occurrences = Vec::new();
        while let Some(relative) = template[at..].find('<') {
            let start = at + relative;
            if !template[start..].starts_with("<vault:")
                && !template[start..].starts_with("<login:")
            {
                at = start + 1;
                continue;
            }
            let end = start + template[start..].find('>').ok_or(Fault::Invalid)? + 1;
            let reference = parse(&template[start + 1..end - 1])?;
            if references.len() == MAX_REFERENCES {
                return Err(Fault::Limited);
            }
            occurrences.push(Occurrence {
                start,
                end,
                reference: references.len(),
            });
            references.push(reference);
            at = end;
        }
        parsed.push(Input {
            template: (*template).into(),
            occurrences,
        });
    }
    if references.is_empty() {
        return Err(Fault::Invalid);
    }
    Ok((parsed, references))
}

/// Exact revision lookup under the shared Vault lock. It opens no sealed file.
async fn saved(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
    bot: i64,
    origin: Option<&str>,
) -> Result<Item, Fault> {
    let row = store::Entry::get(tx, "item", id).await?;
    let item: Item = row.parse()?;
    let provider: Option<Provider> = if let Some(id) = &item.provider {
        let (row, _) = store::Entry::linked(tx, id).await?;
        let stored: StoredProvider = row.parse()?;
        let provider = stored.provider;
        if let Some(node) = provider.node {
            providers::granted_bot(tx, node, Some(&[bot])).await?;
        }
        Some(provider)
    } else {
        None
    };
    match origin {
        Some(origin) => access::granted(item, provider.as_ref(), bot, origin, access::now()?),
        None => access::command_granted(item, provider.as_ref(), bot, access::now()?),
    }
    .ok_or(Fault::Forbidden)
}

impl Plan {
    /// Metadata-only preflight: no value file is opened and no reader is called.
    pub(crate) async fn prepare(
        pool: &PgPool,
        nodes: &Hub,
        device: i64,
        bot: i64,
        destination: Destination<'_>,
        inputs: &[&str],
    ) -> Result<Self, Fault> {
        let origin = match destination {
            Destination::Node => None,
            Destination::Site(origin) => {
                super::validate_origin(origin)?;
                Some(origin.to_owned())
            }
        };
        let (inputs, references) = templates(inputs)?;
        let epoch = super::unlocked(pool).await?;
        let connections = if references
            .iter()
            .any(|reference| reference.source == Source::Login)
        {
            if origin.is_none() {
                return Err(Fault::Forbidden);
            }
            catalog::connections(pool, nodes, device, epoch, bot).await?
        } else {
            Vec::new()
        };
        let mut tx = store::authorized(pool, device).await?;
        super::require_unlocked(&mut tx, epoch).await?;
        store::active_bot(&mut tx, bot).await?;
        let mut selections: Vec<Selection> = Vec::new();
        for reference in &references {
            let index = selections.iter().position(|selection| {
                selection.source == reference.source && selection.revision == reference.revision
            });
            let fields = match reference.source {
                Source::Saved => {
                    let item = saved(&mut tx, &reference.revision, bot, origin.as_deref()).await?;
                    let fields = reference
                        .fields
                        .iter()
                        .map(|id| {
                            item.fields
                                .iter()
                                .find(|field| field.id == *id)
                                .cloned()
                                .ok_or(Fault::Forbidden)
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    if !access::permitted(&item, &fields, false) {
                        return Err(Fault::Forbidden);
                    }
                    (fields, item.approval == "ask")
                }
                Source::Login => {
                    if !connections
                        .iter()
                        .any(|connection| connection.id == reference.revision)
                    {
                        return Err(Fault::Forbidden);
                    }
                    providers::connection(&mut tx, &reference.revision, Some(bot)).await?;
                    let fields = reference
                        .fields
                        .iter()
                        .map(|id| Field {
                            id: id.clone(),
                            label: id.clone(),
                            kind: match id.as_str() {
                                "username" => "text",
                                "password" => "password",
                                _ => "otp",
                            }
                            .into(),
                        })
                        .collect();
                    // The connection grant permits a fresh exact-site Login;
                    // live lookup alone does not require a paired approval.
                    // The caller still applies the MCP category's Manual mode.
                    (fields, false)
                }
            };
            let selection = if let Some(index) = index {
                &mut selections[index]
            } else {
                selections.push(Selection {
                    source: reference.source,
                    revision: reference.revision.clone(),
                    fields: Vec::new(),
                    approval: fields.1,
                });
                selections.last_mut().ok_or(Fault::Unavailable)?
            };
            for field in fields.0 {
                if !selection
                    .fields
                    .iter()
                    .any(|existing| existing.id == field.id)
                {
                    selection.fields.push(field);
                }
            }
            super::validate_fields(&selection.fields)?;
        }
        tx.commit().await?;
        Ok(Self {
            inputs,
            references,
            selections,
            origin,
            epoch,
            bot,
            approved: false,
        })
    }

    pub(crate) fn requires_approval(&self) -> bool {
        self.selections.iter().any(|selection| selection.approval)
    }

    /// The caller invokes this only after its one target-bound paired approval.
    pub(crate) fn approved(&mut self) {
        self.approved = true;
    }

    fn consent(&self) -> Result<(), Fault> {
        if self.requires_approval() && !self.approved {
            Err(Fault::Forbidden)
        } else {
            Ok(())
        }
    }

    pub(crate) async fn resolve(
        &self,
        pool: &PgPool,
        nodes: &Hub,
        device: i64,
    ) -> Result<Resolved, Fault> {
        self.consent()?;
        let mut values = Vec::with_capacity(self.selections.len());
        for selection in &self.selections {
            let selected = match selection.source {
                Source::Saved => {
                    let fields = &selection.fields;
                    let values = match self.origin.as_deref() {
                        None => {
                            access::resolve_commands(
                                pool,
                                nodes,
                                (device, self.epoch),
                                self.bot,
                                &selection.revision,
                                fields,
                            )
                            .await?
                        }
                        Some(origin) => {
                            access::resolve(
                                pool,
                                nodes,
                                (device, self.epoch),
                                self.bot,
                                origin,
                                &selection.revision,
                                fields,
                            )
                            .await?
                        }
                    };
                    Values(values)
                }
                Source::Login => {
                    let origin = self.origin.as_deref().ok_or(Fault::Forbidden)?;
                    let login = super::logins::tool_login(
                        pool,
                        nodes,
                        super::Search {
                            device,
                            epoch: self.epoch,
                            bot: self.bot,
                            origin,
                            fields: &selection.fields,
                            query: "",
                            names: super::Names::Fresh,
                        },
                        &selection.revision,
                    )
                    .await?;
                    // Still unambiguous at value resolution, not just at discovery.
                    login
                        .resolve(pool, nodes, device, self.epoch, self.bot, true)
                        .await?
                }
            };
            values.push(selected);
        }
        let mut resolved = Resolved {
            inputs: Vec::with_capacity(self.inputs.len()),
            masks: Vec::new(),
        };
        let mut substitutions = Zeroizing::new(Vec::with_capacity(self.references.len()));
        for reference in &self.references {
            let index = self
                .selections
                .iter()
                .position(|selection| {
                    selection.source == reference.source && selection.revision == reference.revision
                })
                .ok_or(Fault::Unavailable)?;
            let selected = &values[index];
            let fields = reference
                .fields
                .iter()
                .map(|field| {
                    selected
                        .0
                        .get(field)
                        .map(String::as_str)
                        .ok_or(Fault::Unavailable)
                })
                .collect::<Result<Vec<_>, _>>()?;
            substitutions.push(transform(
                reference.transform,
                &fields,
                &mut resolved.masks,
            )?);
        }
        let mut total = 0usize;
        for input in &self.inputs {
            let mut expanded = Zeroizing::new(String::new());
            let mut at = 0;
            for occurrence in &input.occurrences {
                expanded.push_str(&input.template[at..occurrence.start]);
                expanded.push_str(&substitutions[occurrence.reference]);
                if expanded.len() > MAX_EXPANDED {
                    return Err(Fault::Limited);
                }
                at = occurrence.end;
            }
            expanded.push_str(&input.template[at..]);
            total = total.checked_add(expanded.len()).ok_or(Fault::Limited)?;
            if total > MAX_EXPANDED || expanded.contains('\0') {
                return Err(Fault::Invalid);
            }
            // Recognize literal header concatenation too. Non-header tool
            // strings may legitimately contain newlines (for example a key).
            if header(&expanded) && expanded.chars().any(char::is_control) {
                return Err(Fault::Invalid);
            }
            if !input.occurrences.is_empty()
                && !matches!(
                    input.occurrences.as_slice(),
                    [occurrence] if occurrence.start == 0 && occurrence.end == input.template.len()
                )
            {
                forms(&mut resolved.masks, &expanded)?;
            }
            resolved.inputs.push(std::mem::take(&mut *expanded));
        }
        // Recheck the device/epoch/revisions after slow readers; authorize
        // repeats this under the caller's dispatch transaction.
        let mut tx = store::authorized(pool, device).await?;
        self.check(&mut tx).await?;
        tx.commit().await?;
        Ok(resolved)
    }

    async fn check(&self, tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
        store::shared(tx).await?;
        super::require_unlocked(tx, self.epoch).await?;
        store::active_bot(tx, self.bot).await?;
        for selection in &self.selections {
            match selection.source {
                Source::Saved => {
                    let item =
                        saved(tx, &selection.revision, self.bot, self.origin.as_deref()).await?;
                    if !access::permitted(&item, &selection.fields, !selection.approval) {
                        return Err(Fault::Forbidden);
                    }
                    super::check_expiry(item.expires_at)?;
                }
                Source::Login => {
                    providers::connection(tx, &selection.revision, Some(self.bot)).await?;
                }
            }
        }
        Ok(())
    }

    /// Call after target, running-turn and device checks, immediately before
    /// private dispatch. The notice reports dispatch, never remote success.
    pub(crate) async fn authorize(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        device: i64,
    ) -> Result<(), Fault> {
        self.consent()?;
        crate::mcp::oauth::active(tx, device).await?;
        self.check(tx).await?;
        super::dispatch(
            tx,
            self.bot,
            self.origin.as_deref().unwrap_or("command"),
            !self.approved,
        )
        .await?;
        // The activity lock may have waited past an item's expiry.
        for selection in &self.selections {
            if selection.source == Source::Saved {
                let item: Item = store::Entry::get(tx, "item", &selection.revision)
                    .await?
                    .parse()?;
                super::check_expiry(item.expires_at)?;
            }
        }
        Ok(())
    }
}

fn header(value: &str) -> bool {
    let value = value.trim_start();
    value.split_once(' ').is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("bearer") || scheme.eq_ignore_ascii_case("basic")
    }) || value.split_once(':').is_some_and(|(name, _)| {
        !name.is_empty()
            && name.bytes().all(|byte| {
                byte.is_ascii_alphanumeric()
                    || matches!(
                        byte,
                        b'!' | b'#'
                            | b'$'
                            | b'%'
                            | b'&'
                            | b'\''
                            | b'*'
                            | b'+'
                            | b'-'
                            | b'.'
                            | b'^'
                            | b'_'
                            | b'`'
                            | b'|'
                            | b'~'
                    )
            })
    })
}

fn url(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    encoded
}

fn add_mask(masks: &mut Vec<String>, value: &str) -> Result<(), Fault> {
    if value.is_empty() || masks.iter().any(|mask| mask == value) {
        return Ok(());
    }
    if masks.len() == MAX_MASKS
        || masks
            .iter()
            .map(String::len)
            .sum::<usize>()
            .saturating_add(value.len())
            > MAX_MASK_BYTES
    {
        return Err(Fault::Limited);
    }
    masks.push(value.into());
    Ok(())
}

fn forms(
    masks: &mut Vec<String>,
    value: &str,
) -> Result<(Zeroizing<String>, Zeroizing<String>), Fault> {
    add_mask(masks, value)?;
    let base64 = Zeroizing::new(STANDARD.encode(value));
    add_mask(masks, &base64)?;
    let url = Zeroizing::new(url(value));
    add_mask(masks, &url)?;
    Ok((base64, url))
}

fn transform(
    operation: Transform,
    values: &[&str],
    masks: &mut Vec<String>,
) -> Result<String, Fault> {
    // For a single field, the joined value is already its raw value.
    if values.len() > 1 {
        for (index, value) in values.iter().enumerate() {
            if !values[..index].contains(value) {
                forms(masks, value)?;
            }
        }
    }
    let mut joined = Zeroizing::new(values.join(":"));
    if matches!(operation, Transform::Bearer | Transform::Basic)
        && joined.chars().any(char::is_control)
    {
        return Err(Fault::Invalid);
    }
    let (mut base64, mut url) = forms(masks, &joined)?;
    let mut transformed = Zeroizing::new(match operation {
        Transform::Plain | Transform::Join => return Ok(std::mem::take(&mut *joined)),
        Transform::Base64 => std::mem::take(&mut *base64),
        Transform::Url => std::mem::take(&mut *url),
        Transform::Bearer => format!("Bearer {}", *joined),
        Transform::Basic => format!("Basic {}", *base64),
    });
    if *transformed != *joined && !values.contains(&transformed.as_str()) {
        forms(masks, &transformed)?;
    }
    Ok(std::mem::take(&mut *transformed))
}

#[cfg(test)]
mod tests;
