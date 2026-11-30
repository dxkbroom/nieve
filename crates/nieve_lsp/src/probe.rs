use std::{
    io::{self, BufReader},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use lsp_server::{Message, Notification, Request, RequestId};
use serde_json::{Value, json};
use url::Url;

use crate::{Result, position};

pub enum Query {
    Hover,
    Definition,
    Completion,
}

impl Query {
    fn method(self) -> &'static str {
        match self {
            Self::Hover => "textDocument/hover",
            Self::Definition => "textDocument/definition",
            Self::Completion => "textDocument/completion",
        }
    }
}

pub fn query(executable: &Path, method: Query, file: &Path, coordinate: &str) -> Result<Value> {
    let path = file.canonicalize()?;
    let text = std::fs::read_to_string(&path)?;
    let position = position::from_cli(&text, coordinate)
        .ok_or("expected a 1-based LINE:COLUMN position in the file")?;
    let uri = Url::from_file_path(&path).map_err(|()| "could not create a file URI")?;

    let mut session = Session::start(executable)?;
    session.request(1, "initialize", json!({ "capabilities": {} }))?;
    session.notify("initialized", json!({}))?;
    session.notify("textDocument/didOpen", json!({
        "textDocument": { "uri": uri.as_str(), "languageId": "nieve", "version": 1, "text": text }
    }))?;
    let response = session.request(
        2,
        method.method(),
        json!({
            "textDocument": { "uri": uri.as_str() }, "position": position
        }),
    )?;
    session.request(3, "shutdown", Value::Null)?;
    session.notify("exit", Value::Null)?;
    let status = session.child.wait()?;
    if !status.success() {
        return Err(format!("language server exited with {status}").into());
    }
    Ok(response)
}

struct Session {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Session {
    fn start(executable: &Path) -> io::Result<Self> {
        let mut child = Command::new(executable)
            .args(["lsp", "start"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take().expect("piped stdin");
        let output = BufReader::new(child.stdout.take().expect("piped stdout"));
        Ok(Self {
            child,
            input,
            output,
        })
    }

    fn request(&mut self, id: i32, method: &str, params: Value) -> Result<Value> {
        let id = RequestId::from(id);
        let request = Message::from(Request::new(id.clone(), method.to_owned(), params));
        request.write(&mut self.input)?;
        while let Some(message) = Message::read(&mut self.output)? {
            if let Message::Response(response) = message
                && response.id == id
            {
                return response
                    .response_result
                    .map_err(|error| error.message.into());
            }
        }
        Err(format!("language server closed before replying to {method}").into())
    }

    fn notify(&mut self, method: &str, params: Value) -> io::Result<()> {
        Message::from(Notification::new(method.to_owned(), params)).write(&mut self.input)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
