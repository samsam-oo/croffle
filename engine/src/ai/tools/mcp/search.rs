//! `/mcp tools` with a `query`: the few tools of one target that match it,
//! instead of every page for the model to read through.
//!
//! For a server the engine follows the `nextCursor` of its pages itself, at
//! most [`MAX_PAGES`] pages and [`MAX_CATALOG`] bytes of projected tools,
//! and starts none after [`WALK_TIME`]; each page is a request of its own
//! with all the checks of [`send`]. A search that ended before the last page
//! says so with `truncated`, also where a server repeats a cursor or fails on
//! a later page, so an empty answer without it means that nothing matches.
//! For an account the provider's own search gives the candidates.
//!
//! A command that a node starts is only searched like this while the bot
//! uses MCP without asking, looked up again before every start. Where
//! each start waits for its own approval, [`Query::page`] searches the one
//! approved page and hands the cursor on.
//!
//! The projected tools of a server the engine calls itself are kept in
//! memory for the turn's later queries (see [`Catalogs`]), and used only
//! after [`live`] passed again. Those of a server on a node are not: only
//! asking the node shows that it still may and can be asked.
//!
//! The query is never logged or shown in an approval; it leaves the engine
//! only toward an account's provider.

use std::cmp::Reverse;
use std::collections::VecDeque;
use std::iter;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::super::Focus;
use super::*;
use crate::config::ApprovalMode;

/// Longest query accepted.
const MAX_QUERY: usize = 256;
/// Most distinct words of a query looked for, the bits of a [`Words`].
const MAX_TERMS: usize = Words::BITS as usize;
/// Most tools answered.
const MAX_HITS: usize = 5;
/// Most pages of a server read for one query.
const MAX_PAGES: usize = 32;
/// Most bytes of projected tools held for one server.
const MAX_CATALOG: usize = 1024 * 1024;
/// Time after which no further page is asked for.
const WALK_TIME: Duration = Duration::from_secs(60);
/// Most servers whose tools a turn keeps.
const MAX_CATALOGS: usize = 4;

/// Words that say nothing about a tool.
const FILLER: [&str; 24] = [
    "a", "all", "an", "and", "any", "are", "at", "by", "for", "from", "in", "is", "it", "me", "my",
    "of", "on", "or", "please", "that", "the", "this", "to", "with",
];
/// Words so many tools share that they only rank tools another word found.
const GENERIC: [&str; 30] = [
    "add", "api", "call", "check", "create", "data", "delete", "details", "do", "execute", "fetch",
    "find", "get", "info", "item", "list", "lookup", "make", "read", "remove", "retrieve", "run",
    "search", "send", "set", "show", "tool", "tools", "update", "view",
];

/// A projected tool.
type Tool = Map<String, Value>;
/// Which terms of a query were found, by their index.
type Words = u64;

/// What to look for in the tools of one target.
pub(super) struct Query<'a> {
    text: &'a str,
    terms: Vec<Term>,
}

struct Term {
    /// The word, [folded](fold).
    word: String,
    /// The whole run of letters it was written in, folded: `github` for the
    /// `git` of `GitHub`.
    run: String,
    generic: bool,
}

/// How the reading of a server's pages ended.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Complete,
    /// At a limit another reading would meet as well.
    Bounded,
    /// For a reason that may be gone the next time.
    Interrupted,
}

/// The projected tools of a server.
struct Catalog {
    tools: Vec<Tool>,
    /// The names of those that only read, as the server says.
    reads: Vec<String>,
    end: End,
}

/// The tools of the servers a turn searched, the oldest first. Each belongs
/// to the exact registration and OAuth grant it was read with.
#[derive(Default)]
pub(in crate::ai::tools) struct Catalogs(Mutex<VecDeque<Kept>>);

struct Kept {
    server: Server,
    grant: Option<String>,
    catalog: Arc<Catalog>,
}

impl Catalogs {
    fn kept(&self) -> MutexGuard<'_, VecDeque<Kept>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn find(&self, server: &Server, grant: Option<&str>) -> Option<Arc<Catalog>> {
        self.kept()
            .iter()
            .find(|kept| kept.server == *server && kept.grant.as_deref() == grant)
            .map(|kept| Arc::clone(&kept.catalog))
    }

    /// Whether the kept tools of the server `id` have a `tool` that only
    /// reads. Its server says so: enough to order calls by, for nothing else.
    pub(in crate::ai::tools) fn reads(&self, id: &str, tool: &str) -> bool {
        self.kept()
            .iter()
            .find(|kept| kept.server.id == id)
            .is_some_and(|kept| kept.catalog.reads.iter().any(|name| name == tool))
    }

    fn keep(&self, server: Server, grant: Option<String>, catalog: Arc<Catalog>) {
        let mut kept = self.kept();
        kept.retain(|other| other.server.id != server.id);
        if kept.len() == MAX_CATALOGS {
            kept.pop_front();
        }
        kept.push_back(Kept {
            server,
            grant,
            catalog,
        });
    }
}

/// Answers the tools of `destination` that match `query`, without asking
/// for any approval. Faults as for a page of its tools.
pub(super) async fn run(
    context: &super::super::Context<'_>,
    focus: &Focus,
    destination: Destination,
    query: &Query<'_>,
) -> Result<Value, Fault> {
    let (server, grant) = match destination {
        Destination::Server(server, grant) => (server, grant),
        Destination::Account(target) => {
            let result = accounts::search(context, &target, query.text).await?;
            let truncated = result["truncated"] == true;
            let (items, _) = listed(result)?;
            let room = room(None);
            let tools: Vec<Tool> = items.iter().filter_map(|item| fit(item, room)).collect();
            let service = accounts::app_name(&target.account.app);
            return Ok(query.answer(&service, &tools, None, truncated));
        }
    };
    let known = match server.node_id {
        Some(_) => None,
        None => focus.catalogs.find(&server, grant.as_deref()),
    };
    let fresh = known.is_none();
    let catalog = match known {
        Some(catalog) => catalog,
        None => Arc::new(walk(context, &server, grant.as_deref()).await?),
    };
    live(context, context.device, &server, grant.as_deref()).await?;
    let truncated = catalog.end != End::Complete;
    let answer = query.answer(&server.name, &catalog.tools, None, truncated);
    if fresh && server.node_id.is_none() && catalog.end != End::Interrupted {
        focus.catalogs.keep(server, grant, catalog);
    }
    Ok(answer)
}

/// Reads the pages of `server` for the turn's device. A fault of the first
/// one is answered, and so is one that takes back the right to ask; after
/// any other the tools read so far count.
async fn walk(
    context: &super::super::Context<'_>,
    server: &Server,
    grant: Option<&str>,
) -> Result<Catalog, Fault> {
    let started = Instant::now();
    let room = room(None);
    let mut left = MAX_CATALOG;
    let mut tools = Vec::new();
    let mut reads = Vec::new();
    let mut cursors: Vec<String> = Vec::new();
    let end = loop {
        let params = match cursors.last() {
            Some(cursor) => json!({ "cursor": cursor }),
            None => json!({}),
        };
        let page = send(context, context.device, server, grant, "tools/list", params).await;
        let (items, next) = match page.and_then(listed) {
            Ok(page) => page,
            Err(fault)
                if cursors.is_empty()
                    || matches!(
                        fault,
                        Fault::Conflict | Fault::Forbidden | Fault::Unauthorized
                    ) =>
            {
                return Err(fault);
            }
            Err(_) => break End::Interrupted,
        };
        reads.extend(items.iter().filter_map(read_only));
        if !hold(&mut tools, &mut left, &items, room) {
            break End::Bounded;
        }
        let Some(next) = next else {
            break End::Complete;
        };
        if cursors.len() + 1 == MAX_PAGES || next.len() > MAX_CURSOR || cursors.contains(&next) {
            break End::Bounded;
        }
        // Each page of a command starts it anew, and the user may want to be
        // asked by now.
        if started.elapsed() >= WALK_TIME
            || (server.stdio.is_some()
                && matches!(context.approvals().await?.mcp, ApprovalMode::Manual))
        {
            break End::Interrupted;
        }
        cursors.push(next);
    };
    Ok(Catalog { tools, reads, end })
}

/// The name of `tool` when its server says that it only reads.
fn read_only(tool: &Value) -> Option<String> {
    (tool["annotations"]["readOnlyHint"] == true)
        .then(|| tool["name"].as_str())
        .flatten()
        .filter(|name| name.len() <= MAX_NAME)
        .map(str::to_owned)
}

/// Adds the tools of a page to `tools` while they fit in `left` bytes;
/// whether all did.
fn hold(tools: &mut Vec<Tool>, left: &mut usize, items: &[Value], room: usize) -> bool {
    for tool in items.iter().filter_map(|item| fit(item, room)) {
        let Some(rest) = left.checked_sub(size(&tool)) else {
            return false;
        };
        *left = rest;
        tools.push(tool);
    }
    true
}

/// The bytes an answer that carries the cursor `next` has for tools.
fn room(next: Option<&str>) -> usize {
    super::super::MAX_DOC_ANSWER - ANSWER_MARKS - next.map_or(0, |next| size(&next))
}

/// [`project_tool`], without the schema where the tool would not fit in
/// `room` on its own.
fn fit(item: &Value, room: usize) -> Option<Tool> {
    let mut tool = project_tool(item)?;
    if size(&tool) >= room {
        omit_schema(&mut tool);
    }
    Some(tool)
}

impl<'a> Query<'a> {
    /// `Invalid` for a `text` that is too long, has control or hidden
    /// characters, or has no letter or digit to look for.
    pub(super) fn parse(text: &'a str) -> Result<Self, Fault> {
        if text.len() > MAX_QUERY || text.chars().any(|c| c.is_control() || hidden(c)) {
            return Err(Fault::Invalid);
        }
        let said = |list: &[&str], part: &str| list.iter().any(|w| w.eq_ignore_ascii_case(part));
        let plain = |part: &str| !said(&FILLER, part);
        let filler = !runs(text).flat_map(parts).any(plain);
        let mut terms: Vec<Term> = Vec::new();
        for written in runs(text) {
            for part in parts(written).filter(|part| filler || plain(part)) {
                let word = folded(part);
                if terms.len() < MAX_TERMS && !terms.iter().any(|term| term.word == word) {
                    terms.push(Term {
                        word,
                        run: folded(written),
                        generic: said(&GENERIC, part),
                    });
                }
            }
        }
        if terms.is_empty() {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            text: text.trim(),
            terms,
        })
    }

    /// The matches in the one page `result` of `service` at `position`, with
    /// the engine cursor of the server's next page.
    pub(super) fn page(
        &self,
        service: &str,
        result: Value,
        position: &Position<'_>,
    ) -> Result<Value, Fault> {
        let (items, next) = listed(result)?;
        let next = next.map(|next| position.next(0, &next));
        if next.as_ref().is_some_and(|next| size(next) > MAX_CURSOR) {
            return Err(Fault::Limited);
        }
        let room = room(next.as_deref());
        let tools: Vec<Tool> = items
            .iter()
            .skip(position.skip)
            .filter_map(|item| fit(item, room))
            .collect();
        Ok(self.answer(service, &tools, next, false))
    }

    /// The best of `tools` that fit an answer; `truncated` also when more
    /// match.
    fn answer(
        &self,
        service: &str,
        tools: &[Tool],
        next: Option<String>,
        mut truncated: bool,
    ) -> Value {
        let mut room = room(next.as_deref());
        let mut kept: Vec<&Tool> = Vec::with_capacity(MAX_HITS);
        for tool in self.rank(service, tools) {
            // A call could not tell tools of one name apart.
            if kept
                .iter()
                .any(|known| known.get("name") == tool.get("name"))
            {
                continue;
            }
            let cost = size(tool) + 1;
            if kept.len() == MAX_HITS || cost > room {
                truncated = true;
                break;
            }
            room -= cost;
            kept.push(tool);
        }
        let mut answer = json!({ "tools": kept, "nextCursor": next });
        if truncated {
            answer["truncated"] = true.into();
        }
        answer
    }

    /// The tools that match, best first. What counts are the words that are
    /// neither generic nor just the name of `service`, unless there are no
    /// others: a tool needs one of up to two of them, else two. A word in
    /// its name counts most, then in its title, then in its description.
    /// Tools far weaker than the best are left out.
    fn rank<'t>(&self, service: &str, tools: &'t [Tool]) -> Vec<&'t Tool> {
        let mut scratch = String::new();
        let mut find = |tool: &Tool, field: &str| match tool.get(field) {
            Some(Value::String(text)) => self.found(text, &mut scratch),
            _ => 0,
        };
        let names: Vec<Words> = tools.iter().map(|tool| find(tool, "name")).collect();
        let select = |chosen: &dyn Fn(&Term) -> bool| {
            let terms = self.terms.iter().enumerate();
            terms.fold(0, |words: Words, (index, term)| {
                words | (Words::from(chosen(term)) << index)
            })
        };
        let every: Words = select(&|_| true);
        let subjects: Words = select(&|term| !term.generic);
        let serviced = self.found(service, &mut String::new());
        // A prefix such as `GITHUB_` tells none of the tools from another.
        let shared = if tools.len() > 1 {
            serviced & names.iter().fold(every, |all, name| all & name)
        } else {
            0
        };
        let key = [subjects & !shared, subjects, every]
            .into_iter()
            .find(|words| *words != 0)
            .unwrap_or(every);
        let needed = (key & !serviced).count_ones().div_ceil(2).clamp(1, 2);

        let mut hits = Vec::new();
        for (tool, name) in tools.iter().zip(names) {
            // Any description may mention the service itself.
            let title = find(tool, "title") & key & !serviced;
            let description = find(tool, "description") & key & !serviced;
            let text = tool.get("name").and_then(Value::as_str).unwrap_or_default();
            let exact = letters(text).eq(letters(self.text));
            if !exact && ((name & key) | title | description).count_ones() < needed {
                continue;
            }
            let score = 6 * (name & key).count_ones()
                + 3 * title.count_ones()
                + 2 * description.count_ones()
                + 2 * (name & !key & !subjects).count_ones();
            let length = runs(text).flat_map(parts).count();
            hits.push((Reverse((exact, score)), length, tool));
        }
        let best = hits.iter().map(|(Reverse((_, score)), ..)| *score).max();
        hits.retain(|(Reverse((exact, score)), ..)| *exact || score * 2 >= best.unwrap_or(0));
        // Stable: equal ones stay in the server's order.
        hits.sort_by_key(|(rank, length, _)| (*rank, *length));
        hits.into_iter().map(|(.., tool)| tool).collect()
    }

    /// The terms that `text` has as a word, within a camel-case one or
    /// written as one. `scratch` saves an allocation for every word.
    fn found(&self, text: &str, scratch: &mut String) -> Words {
        let mut found: Words = 0;
        for run in runs(text) {
            let inner = parts(run).filter(|part| part.len() < run.len());
            for word in iter::once(run).chain(inner) {
                fold(word, scratch);
                for (index, term) in self.terms.iter().enumerate() {
                    if *scratch == term.word || *scratch == term.run {
                        found |= 1 << index;
                    }
                }
            }
        }
        found
    }
}

/// The letters and digits of `text`, in lower case.
fn letters(text: &str) -> impl Iterator<Item = char> {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
}

/// The runs of letters and digits of `text`.
fn runs(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|run| !run.is_empty())
}

/// The words of a camel-case `run`: `get`, `HTTP`, and `Page` of
/// `getHTTPPage`, but `PRs` whole.
fn parts(run: &str) -> impl Iterator<Item = &str> {
    let mut rest = run;
    iter::from_fn(move || {
        let mut chars = rest.chars();
        let mut before = chars.next()?;
        let mut end = before.len_utf8();
        while let Some(now) = chars.next() {
            let after = chars.as_str();
            if now.is_uppercase()
                && (!before.is_uppercase()
                    || (after.starts_with(char::is_lowercase) && after != "s"))
            {
                break;
            }
            end += now.len_utf8();
            before = now;
        }
        let (part, left) = rest.split_at(end);
        rest = left;
        Some(part)
    })
}

/// Writes `word` to `into` in lower case, an English one so that its plural
/// comes out the same: `repositori` for `repository` and `repositories`.
fn fold(word: &str, into: &mut String) {
    into.clear();
    into.extend(word.chars().flat_map(char::to_lowercase));
    if !into.is_ascii() {
        return;
    }
    let whole = ["ss", "us", "is"].iter().any(|end| into.ends_with(end));
    if into.len() > 2 && into.ends_with('s') && !whole {
        into.pop();
    }
    if into.len() > 4 && into.ends_with('e') {
        into.pop();
    } else if into.len() > 3 && into.ends_with('y') {
        into.pop();
        into.push('i');
    }
}

/// [`fold`] to a new string.
fn folded(word: &str) -> String {
    let mut text = String::with_capacity(word.len());
    fold(word, &mut text);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, description: &str) -> Value {
        json!({ "name": name, "description": description, "inputSchema": { "type": "object" } })
    }

    fn catalog(tools: &[(&str, &str)]) -> Vec<Tool> {
        tools
            .iter()
            .filter_map(|(name, description)| project_tool(&tool(name, description)))
            .collect()
    }

    fn names(answer: &Value) -> Vec<&str> {
        let tools = answer["tools"].as_array().expect("tools");
        tools
            .iter()
            .map(|tool| tool["name"].as_str().expect("name"))
            .collect()
    }

    fn search(service: &str, tools: &[(&str, &str)], query: &str) -> Value {
        let query = Query::parse(query).expect("query");
        query.answer(service, &catalog(tools), None, false)
    }

    /// The names of `tools` that `query` finds, in order.
    fn hits(service: &str, tools: &[(&str, &str)], query: &str) -> Vec<String> {
        let answer = search(service, tools, query);
        names(&answer).into_iter().map(str::to_owned).collect()
    }

    #[test]
    fn a_query_needs_a_word_and_stays_short() {
        for bad in [
            "",
            " \t",
            "--",
            "a\nb",
            "pull\u{202e}requests",
            &"q".repeat(MAX_QUERY + 1),
            &"가".repeat(86),
        ] {
            assert_eq!(Query::parse(bad).err(), Some(Fault::Invalid), "{bad:?}");
        }
        for good in ["x", "이슈 목록", "the", &"q".repeat(MAX_QUERY)] {
            assert!(Query::parse(good).is_ok(), "{good:?}");
        }
    }

    #[test]
    fn names_match_in_snake_and_camel_case_and_in_any_number() {
        for name in [
            "list_pull_requests",
            "listPullRequests",
            "GITHUB_LIST_PULL_REQUESTS",
            "pull-request.list",
            "ListPullRequest",
        ] {
            let tools = [("list_issues", "Lists issues."), (name, "")];
            for query in ["list pull requests", "listPullRequests", "PULL REQUEST"] {
                assert_eq!(hits("GitHub", &tools, query), [name], "{query}");
            }
        }
        let tools = [("get_repository", ""), ("getHTTPStatus", ""), ("prs", "")];
        assert_eq!(
            hits("Code", &tools, "find repositories"),
            ["get_repository"]
        );
        assert_eq!(hits("Code", &tools, "http statuses"), ["getHTTPStatus"]);
        assert_eq!(hits("Code", &tools, "open PRs"), ["prs"]);
    }

    #[test]
    fn better_coverage_and_exact_names_come_first() {
        let tools = [
            ("request_review", "Asks for a review."),
            ("list_pull_request_files", "Lists changed files."),
            ("get_pull_request", "Reads one pull request."),
            ("get_commit", "Reads a commit with its pull requests."),
            ("list_pull_requests", "Lists pull requests."),
        ];
        let found = hits("Hub", &tools, "list pull requests");
        assert_eq!(found[0], "list_pull_requests");
        assert!(found.iter().any(|name| name == "get_pull_request"));
        for weak in ["request_review", "get_commit"] {
            assert!(!found.iter().any(|name| name == weak), "{found:?}");
        }
        assert_eq!(
            hits("Hub", &tools, "get_pull_request")[0],
            "get_pull_request"
        );
        // A description alone is enough where nothing better is there.
        assert_eq!(hits("Hub", &tools[3..4], "pull requests"), ["get_commit"]);
    }

    #[test]
    fn a_generic_word_or_the_service_alone_finds_nothing_else() {
        let tools = [
            ("GITHUB_LIST_COMMITS", "Lists commits on GitHub."),
            ("GITHUB_LIST_ISSUES", "Lists issues on GitHub."),
        ];
        for query in ["list pull requests", "github pull requests", "github gists"] {
            let answer = search("GitHub", &tools, query);
            assert_eq!(answer, json!({ "tools": [], "nextCursor": null }));
        }
        assert_eq!(
            hits("GitHub", &tools, "GitHub issues"),
            ["GITHUB_LIST_ISSUES"]
        );
        // Without another word they are what is asked for.
        assert_eq!(hits("GitHub", &tools, "list").len(), 2);
        // A service may be named after what its tools handle.
        let tools = [("search_issues", ""), ("add_comment", "")];
        assert_eq!(
            hits("Issues", &tools, "list issues assigned"),
            ["search_issues"]
        );
    }

    #[test]
    fn more_matches_than_fit_are_marked() {
        let many: Vec<String> = (0..=MAX_HITS).map(|n| format!("ticket_{n}")).collect();
        let many: Vec<(&str, &str)> = many.iter().map(|name| (name.as_str(), "")).collect();
        let answer = search("Desk", &many, "ticket");
        assert_eq!(names(&answer).len(), MAX_HITS);
        assert_eq!(answer["truncated"], true);
        let answer = search("Desk", &many[1..], "ticket");
        assert_eq!(names(&answer).len(), MAX_HITS);
        assert!(answer.get("truncated").is_none());
        // One name is one tool.
        let twice = [("ticket", "a"), ("ticket", "b")];
        assert_eq!(hits("Desk", &twice, "ticket"), ["ticket"]);

        let large = |name: &str, bytes: usize| {
            let mut tool = tool(name, "");
            tool["inputSchema"]["title"] = "s".repeat(bytes).into();
            fit(&tool, room(None)).expect("tool")
        };
        let query = Query::parse("ticket").expect("query");
        let tools = [large("ticket_a", 20 * 1024), large("ticket_b", 20 * 1024)];
        let answer = query.answer("Desk", &tools, None, false);
        assert_eq!(names(&answer), ["ticket_a"]);
        assert_eq!(answer["truncated"], true);
        // One too large on its own is found without its schema.
        let answer = query.answer("Desk", &[large("ticket", 64 * 1024)], None, false);
        assert_eq!(answer["tools"][0]["schema_omitted"], true);
        assert!(size(&answer) <= super::super::super::MAX_DOC_ANSWER);
    }

    #[test]
    fn one_approved_page_is_searched_and_read_on_by_the_same_cursors() {
        let query = Query::parse("list pull requests").expect("query");
        let result = json!({
            "tools": [
                tool("list_pull_requests", ""),
                tool("echo", ""),
                tool("get_pull_request", "Bearer s3cr3t-V4lue-9f8e7d6c"),
            ],
            "nextCursor": "b:2",
        });
        let start = Position::decode(None).expect("start");
        let answer = query.page("Hub", result.clone(), &start).expect("page");
        assert_eq!(names(&answer), ["list_pull_requests", "get_pull_request"]);
        assert_eq!(answer["tools"][1]["description"], guard::WITHHELD);
        assert_eq!(answer["nextCursor"], "p2:0:b:2");
        assert!(answer.get("truncated").is_none());
        // From within a page that an unfiltered answer had cut.
        let within = Position::decode(Some("p2:1:")).expect("cursor");
        let answer = query.page("Hub", result, &within).expect("page");
        assert_eq!(names(&answer), ["get_pull_request"]);
        assert_eq!(answer["nextCursor"], "p3:0:b:2");

        let long = json!({ "tools": [], "nextCursor": "x".repeat(MAX_CURSOR) });
        assert_eq!(query.page("Hub", long, &start), Err(Fault::Limited));
    }

    #[test]
    fn the_tools_held_of_one_server_are_bounded() {
        let mut item = tool("a", "");
        item["inputSchema"]["title"] = "s".repeat(16 * 1024).into();
        let items = vec![item; 100];
        let (mut tools, mut left) = (Vec::new(), MAX_CATALOG);
        assert!(!hold(&mut tools, &mut left, &items, room(None)));
        assert!(!tools.is_empty() && tools.len() < items.len());
        assert!(tools.iter().map(size).sum::<usize>() <= MAX_CATALOG);
    }

    #[test]
    fn kept_tools_belong_to_one_registration_and_grant_and_are_few() {
        let server = |id: usize| Server {
            id: format!("{id:032x}"),
            name: "Tickets".to_owned(),
            url: "https://mcp.example.com/mcp".to_owned(),
            stdio: None,
            node_id: None,
        };
        let empty = || {
            Arc::new(Catalog {
                tools: Vec::new(),
                reads: Vec::new(),
                end: End::Complete,
            })
        };
        let catalogs = Catalogs::default();
        catalogs.keep(server(0), Some("g1".to_owned()), empty());
        assert!(catalogs.find(&server(0), Some("g1")).is_some());
        assert!(catalogs.find(&server(0), Some("g2")).is_none());
        assert!(catalogs.find(&server(0), None).is_none());
        let mut moved = server(0);
        moved.url.push_str("/v2");
        assert!(catalogs.find(&moved, Some("g1")).is_none());

        // A new grant replaces the old one; the oldest server goes first.
        catalogs.keep(server(0), None, empty());
        assert!(catalogs.find(&server(0), Some("g1")).is_none());
        for id in 1..=MAX_CATALOGS {
            catalogs.keep(server(id), None, empty());
        }
        assert_eq!(catalogs.kept().len(), MAX_CATALOGS);
        assert!(catalogs.find(&server(0), None).is_none());
        assert!(catalogs.find(&server(MAX_CATALOGS), None).is_some());
    }
}
