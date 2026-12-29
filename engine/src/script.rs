//! Runs one short JavaScript program that a model wrote, for
//! `/browser {"type":"script"}`.
//!
//! The model may have read a hostile page, so the program counts as hostile.
//! It runs in QuickJS in a process of its own: this executable, started with
//! [`WORKER`], an empty environment, and only two pipes. Before it reads the
//! program, that process gives up for good what it does not need
//! ([`confine`]): it can open no file or socket, start no process or thread,
//! and use no more than [`CPU`] seconds and [`DATA`] bytes. Whoever breaks out
//! of the interpreter is still in there. A limit inside the interpreter alone
//! would not do: it looks for an interruption only between its own steps, and
//! one step of a built-in function can take seconds.
//!
//! The program gets the language, `page`, `sleep`, and `console.log`
//! (`script/prelude.js`), and nothing else: no module, timer, network, or way
//! to run text as code. A call of `page` goes over the pipe to the engine,
//! which decides about it like about any other action of the bot and answers.
//! What the process says is checked like the text of a stranger.
//!
//! Dropping a [`Program`] kills its process.

use std::cell::{Cell, RefCell};
use std::io::{self, BufRead as _, Write as _};
use std::os::unix::process::ExitStatusExt as _;
use std::path::PathBuf;
use std::process::{ExitCode, Stdio};
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use rquickjs::context::{EvalOptions, intrinsic};
use rquickjs::{CatchResultExt as _, CaughtError, Context, Ctx, Exception, Function, Runtime};
use rustix::process::{Resource, Rlimit, nice, setrlimit};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

/// The only argument of the process that runs a program.
pub const WORKER: &str = "--croffle-script";
/// Most bytes of what a program returns, as JSON.
pub(crate) const MAX_RESULT: usize = 16 * 1024;
/// Most bytes of what it logs.
pub(crate) const MAX_CONSOLE: usize = 8 * 1024;
/// Most bytes of the message of what it throws.
const MAX_MESSAGE: usize = 500;
/// Longest `sleep`, in milliseconds.
const MAX_SLEEP: f64 = 15_000.0;

/// Memory of the interpreter.
const HEAP: usize = 32 * 1024 * 1024;
/// Stack of the interpreter.
const STACK: usize = 256 * 1024;
/// Memory of the whole process, for what the interpreter does not count.
const DATA: u64 = 128 * 1024 * 1024;
/// Computing time of the whole process, in seconds. Waiting is none.
pub(crate) const CPU: u64 = 3;
/// How far it stands back behind the engine.
const NICENESS: i32 = 10;
/// The signal at the end of [`CPU`].
const SIGXCPU: i32 = 24;

/// Longest line between the two processes, escapes included.
const MAX_LINE: u64 = 256 * 1024;
const PRELUDE: &str = include_str!("script/prelude.js");
/// Names the program in the stack of an error.
const FILE: &str = "program";

/// What the interpreter offers besides the core of the language.
type Features = (
    intrinsic::Eval,
    intrinsic::Date,
    intrinsic::RegExpCompiler,
    intrinsic::RegExp,
    intrinsic::Json,
    intrinsic::Proxy,
    intrinsic::MapSet,
    intrinsic::TypedArrays,
    intrinsic::Promise,
);

/// What a program says, one line each.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Said {
    /// It asks for something of its page and waits for the answer.
    Call(Value),
    /// A line for its console, with the line break.
    Log(String),
    /// It ended and returned this JSON, empty for nothing.
    Done(String),
    /// It ended with an error.
    Threw(Thrown),
}

/// An error that a program did not catch.
#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct Thrown {
    pub(crate) message: String,
    /// The line of the program it is from, if known.
    pub(crate) line: Option<u32>,
}

/// The answer to a [`Said::Call`]: a value, or why it failed.
pub(crate) type Answer = Result<Value, String>;

/// Why the process of a program is gone without a word.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Broken {
    /// It used up its computing time.
    Busy,
    Crashed,
}

/// A running program.
pub(crate) struct Program {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Program {
    /// Starts `source` in a process of its own.
    pub(crate) async fn start(source: &str) -> io::Result<Self> {
        let mut child = Command::new(executable()?)
            .arg(WORKER)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        input.write_all(&line(&source)?).await?;
        Ok(Self {
            child,
            input,
            output: BufReader::new(output),
        })
    }

    /// Hands over the `answer` to its last call, if it made one, and waits for
    /// what it says next.
    pub(crate) async fn go_on(&mut self, answer: Option<Answer>) -> Result<Said, Broken> {
        if let Some(answer) = answer {
            let answer = line(&answer).map_err(|_| Broken::Crashed)?;
            if self.input.write_all(&answer).await.is_err() {
                return Err(self.broken().await);
            }
        }
        let mut said = Vec::new();
        let mut output = (&mut self.output).take(MAX_LINE);
        match output.read_until(b'\n', &mut said).await {
            Ok(read) if read > 0 && said.ends_with(b"\n") => {
                serde_json::from_slice(&said).map_err(|_| Broken::Crashed)
            }
            _ => Err(self.broken().await),
        }
    }

    async fn broken(&mut self) -> Broken {
        // One that still runs has closed its pipe or said too much.
        let _killed = self.child.start_kill();
        match self.child.wait().await {
            Ok(status) if status.signal() == Some(SIGXCPU) => Broken::Busy,
            _ => Broken::Crashed,
        }
    }
}

/// `value` as one line of JSON.
fn line(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    Ok(line)
}

/// The engine's executable: this very one, or beside a test of it, whose
/// binary lies in `deps`.
fn executable() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    if let Some(deps) = exe.parent().filter(|dir| dir.ends_with("deps")) {
        return Ok(deps.with_file_name("croffle-engine"));
    }
    // Linux can execute this exact inode even while the installed binary is
    // being replaced.
    Ok(if cfg!(target_os = "linux") {
        "/proc/self/exe".into()
    } else {
        exe
    })
}

/// The process of [`WORKER`]: runs the program it reads and exits.
pub fn run_worker() -> ExitCode {
    let mut source = String::new();
    if confine().is_ok()
        && io::stdin().lock().read_line(&mut source).is_ok()
        && let Ok(source) = serde_json::from_str::<String>(&source)
        && say(&run(&source)).is_ok()
    {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Gives up all that a program does not need, for good.
fn confine() -> rustix::io::Result<()> {
    nice(NICENESS)?;
    for (resource, most) in [
        // Only the three streams there are.
        (Resource::Nofile, 3),
        (Resource::Nproc, 0),
        (Resource::Fsize, 0),
        (Resource::Core, 0),
        (Resource::Data, DATA),
    ] {
        limit(resource, most, most)?;
    }
    // The first one tells the engine why, by its signal; the second one kills.
    limit(Resource::Cpu, CPU, CPU + 1)
}

fn limit(resource: Resource, current: u64, maximum: u64) -> rustix::io::Result<()> {
    setrlimit(
        resource,
        Rlimit {
            current: Some(current),
            maximum: Some(maximum),
        },
    )
}

fn say(said: &Said) -> io::Result<()> {
    let mut output = io::stdout().lock();
    output.write_all(&line(said)?)?;
    output.flush()
}

/// Runs `source` as the body of an async function and tells how it ended.
fn run(source: &str) -> Said {
    let started = Runtime::new().and_then(|runtime| {
        runtime.set_memory_limit(HEAP);
        runtime.set_max_stack_size(STACK);
        Context::custom::<Features>(&runtime).map(|context| (runtime, context))
    });
    let Ok((runtime, context)) = started else {
        return Said::Threw(thrown("out of memory"));
    };
    let lost = Rc::new(Lost::default());
    let tracker = Rc::clone(&lost);
    runtime.set_host_promise_rejection_tracker(Some(Box::new(move |_, _, reason, handled| {
        tracker.note(handled, || {
            reason.as_exception().map_or_else(
                || thrown("a value that is no error"),
                |exception| described(exception),
            )
        });
    })));
    context.with(|ctx| {
        let ended = evaluate(&ctx, source, &lost).catch(&ctx);
        match ended {
            Ok(result) => lost
                .take()
                .map_or(Said::Done(cut(result, MAX_RESULT)), Said::Threw),
            Err(CaughtError::Exception(exception)) => Said::Threw(described(&exception)),
            Err(CaughtError::Value(value)) => {
                let text = value.as_string().and_then(|text| text.to_string().ok());
                Said::Threw(thrown(
                    text.as_deref().unwrap_or("a value that is no error"),
                ))
            }
            Err(CaughtError::Error(rquickjs::Error::WouldBlock)) => {
                Said::Threw(thrown("it waits for something that never happens"))
            }
            Err(CaughtError::Error(_)) => Said::Threw(thrown("it could not run")),
        }
    })
}

/// The JSON that `source` returns, empty for nothing.
fn evaluate(ctx: &Ctx<'_>, source: &str, lost: &Rc<Lost>) -> rquickjs::Result<String> {
    let prelude: Function = ctx.eval(PRELUDE)?;
    let lost = Rc::clone(lost);
    let left = Cell::new(MAX_CONSOLE);
    prelude.call::<_, ()>((
        Function::new(ctx.clone(), move |ctx: Ctx<'_>, asked: String| {
            call(&ctx, &asked, &lost)
        })?,
        Function::new(ctx.clone(), move |text: String| log(text, &left))?,
        Function::new(ctx.clone(), |ctx: Ctx<'_>, ms: f64| {
            if !(0.0..=MAX_SLEEP).contains(&ms) {
                return Err(Exception::throw_range(&ctx, "sleep takes 0 to 15000 ms"));
            }
            thread::sleep(Duration::from_secs_f64(ms / 1_000.0));
            Ok(())
        })?,
    ))?;
    let mut options = EvalOptions::default();
    options.filename = Some(FILE.to_owned());
    // On the same line as its start, so that the lines of an error are its own.
    let body = format!("(async () => {{{source}\n}})()");
    let promise: rquickjs::Promise = ctx.eval_with_options(body, options)?;
    let value: rquickjs::Value = promise.finish()?;
    // What it did not wait for, such as the rest of a callback after `await`.
    if ctx.drain_jobs().is_err() {
        return Err(rquickjs::Error::Unknown);
    }
    ctx.json_stringify(value)?
        .map_or_else(|| Ok(String::new()), |json| json.to_string())
}

/// Sends the call `asked` to the engine and answers its reply, both as JSON.
fn call(ctx: &Ctx<'_>, asked: &str, lost: &Lost) -> rquickjs::Result<String> {
    // The program went on although a call failed: what follows was written
    // for a page where it had worked.
    if let Some(thrown) = lost.take() {
        end(&Said::Threw(thrown));
    }
    let asked = serde_json::from_str(asked)
        .map_err(|_| Exception::throw_type(ctx, "a value that is no text"))?;
    let mut answer = String::new();
    if say(&Said::Call(asked)).is_err()
        || !io::stdin()
            .lock()
            .read_line(&mut answer)
            .is_ok_and(|read| read > 0)
    {
        std::process::exit(1);
    }
    Ok(answer)
}

/// Says a last word and exits, whatever the program would still do.
fn end(said: &Said) -> ! {
    let _said = say(said);
    std::process::exit(0)
}

/// Logs `text`, as far as there is something `left` of the console.
fn log(mut text: String, left: &Cell<usize>) {
    let room = left.get();
    if room == 0 {
        return;
    }
    text.push('\n');
    left.set(room.saturating_sub(text.len()));
    let _said = say(&Said::Log(cut(text, room)));
}

/// Failed promises that nothing waits for yet.
#[derive(Default)]
struct Lost {
    count: Cell<usize>,
    last: RefCell<Option<Thrown>>,
}

impl Lost {
    /// Notes one that failed, or that a failed one is `handled` after all.
    fn note(&self, handled: bool, reason: impl FnOnce() -> Thrown) {
        if handled {
            self.count.set(self.count.get().saturating_sub(1));
        } else {
            self.count.set(self.count.get() + 1);
            self.last.replace(Some(reason()));
        }
    }

    fn take(&self) -> Option<Thrown> {
        (self.count.get() > 0).then(|| self.last.take()).flatten()
    }
}

fn thrown(message: &str) -> Thrown {
    Thrown {
        message: message.to_owned(),
        line: None,
    }
}

/// `exception` as the engine reports it.
fn described(exception: &Exception<'_>) -> Thrown {
    let message = exception.message().unwrap_or_default();
    let name: String = exception.get("name").unwrap_or_default();
    // A failed call of `page` is a plain `Error`.
    let message = if name.is_empty() || name == "Error" {
        message
    } else {
        format!("{name}: {message}")
    };
    let line = exception.stack().and_then(|stack| {
        let (_, at) = stack.split_once("program:")?;
        at.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
    });
    Thrown {
        message: cut(message, MAX_MESSAGE),
        line,
    }
}

/// The first `most` bytes of `text`, marked where something is left out.
fn cut(mut text: String, most: usize) -> String {
    const LEFT_OUT: &str = "… [the rest is left out]";
    if text.len() > most {
        text.truncate(text.floor_char_boundary(most.saturating_sub(LEFT_OUT.len())));
        text.push_str(LEFT_OUT);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn returned(source: &str) -> String {
        match run(source) {
            Said::Done(json) => json,
            Said::Threw(thrown) => panic!("{source}: {thrown:?}"),
            Said::Call(_) | Said::Log(_) => panic!("{source}: not its end"),
        }
    }

    fn failed(source: &str) -> Thrown {
        match run(source) {
            Said::Threw(thrown) => thrown,
            _ => panic!("{source}: an error"),
        }
    }

    #[test]
    fn a_program_returns_json() {
        assert_eq!(
            returned("return { a: [1, 'é'], b: undefined }"),
            r#"{"a":[1,"é"]}"#
        );
        assert_eq!(
            returned("const f = async () => 2; return await f() // two"),
            "2"
        );
        assert_eq!(returned(""), "");
        assert_eq!(returned("await sleep(1); return 'x'.at(0)"), r#""x""#);
        let long = returned("return 'é'.repeat(20000)");
        assert!(long.len() <= MAX_RESULT && long.ends_with("[the rest is left out]"));
    }

    #[test]
    fn an_error_tells_its_line() {
        for (source, message, line) in [
            ("throw new Error('no')", "no", Some(1)),
            ("let a;\n\na.b()", "TypeError: ", Some(3)),
            ("let a;\nlet a;", "SyntaxError: ", Some(2)),
            ("throw 'text'", "text", None),
            ("await new Promise(() => {})", "it waits for", None),
            (
                "(async () => { throw new Error('lost') })()",
                "lost",
                Some(1),
            ),
            ("await sleep(1e9)", "RangeError: sleep takes", Some(1)),
        ] {
            let thrown = failed(source);
            assert!(thrown.message.starts_with(message), "{source}: {thrown:?}");
            assert_eq!(thrown.line, line, "{source}: {thrown:?}");
        }
    }

    #[test]
    fn a_program_reaches_only_the_language_and_its_page() {
        let globals = "Object.getOwnPropertyNames(globalThis)";
        let found = returned(&format!(
            "return {globals}.filter((name) => /^[a-z]/.test(name))"
        ));
        let mut found: Vec<String> = serde_json::from_str(&found).expect("names");
        found.sort();
        assert_eq!(
            found,
            [
                "console",
                "decodeURI",
                "decodeURIComponent",
                "encodeURI",
                "encodeURIComponent",
                "escape",
                "globalThis",
                "isFinite",
                "isNaN",
                "page",
                "parseFloat",
                "parseInt",
                "queueMicrotask",
                "sleep",
                "undefined",
                "unescape",
            ]
        );
        assert_eq!(
            returned(
                "return ['process', 'require', 'fetch', 'XMLHttpRequest', 'WebSocket', 'Deno', \
                 'Bun', 'std', 'os', 'setTimeout', 'Function', 'eval', 'WebAssembly', 'Worker'] \
                 .filter((name) => name in globalThis)"
            ),
            "[]"
        );
        assert_eq!(returned("return Object.keys(console)"), r#"["log"]"#);
    }

    #[test]
    fn text_never_runs_as_code() {
        for source in [
            "return (() => {}).constructor('return 1')()",
            "return (async () => {}).constructor('return 1')()",
            "return (function* () {}).constructor('yield 1')().next()",
            "return page.open.constructor('return 1')()",
            "return console.log.constructor.constructor('return 1')()",
            "return Reflect.construct(class {}.constructor, ['return 1'])()",
            "return eval('1')",
            "return (0, globalThis['ev' + 'al'])('1')",
            "return new Function('return 1')()",
            "return await import('os')",
            "return await import('/etc/passwd')",
        ] {
            failed(source);
        }
    }

    #[test]
    fn deep_recursion_and_too_much_memory_are_errors() {
        for (source, message) in [
            ("const f = () => f() + 1; f()", "call stack"),
            (
                "let a = []; for (let i = 0; i < 1e5; i++) a = [a]; return a",
                "call stack",
            ),
            (
                "const a = []; for (;;) a.push('x'.repeat(1e6) + a.length)",
                "out of memory",
            ),
            ("let s = 'x'; for (;;) s += s", "too long"),
        ] {
            let thrown = failed(source);
            assert!(thrown.message.contains(message), "{source}: {thrown:?}");
        }
    }
}
