use std::io::Write;

use clap::Parser;
use genkai::Agent;
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::{
    args::{Args, ChatArgs, Command, GlobalArgs, SessionsCommand},
    config::{CliResult, load_config, open_store, resolve_config},
    messages::{render_message, title_from_prompt},
};

pub async fn run() -> CliResult<()> {
    let args = Args::parse();
    match args.command {
        Command::Chat(chat) => run_chat(&args.global, chat).await,
        Command::Sessions { command } => run_sessions(&args.global, command),
    }
}

async fn run_chat(global: &GlobalArgs, chat: ChatArgs) -> CliResult<()> {
    let config = load_config(global.config.as_deref())?;
    let resolved = resolve_config(&config, global)?;
    let mut store = open_store(global)?;
    let prompt = chat.prompt.join(" ");

    let session_id = match chat.session {
        Some(id) => {
            if store.get_session(id)?.is_none() {
                return Err(format!("session not found: {id}").into());
            }
            id
        }
        None => {
            let title = chat.title.clone().or_else(|| title_from_prompt(&prompt));
            store
                .create_session_in_workspace(title.as_deref(), global.project.as_deref())?
                .id
        }
    };

    let mut agent = Agent::new(
        resolved.api_key,
        resolved.base_url,
        resolved.model,
        resolved.working_dir,
    );
    if let Some(project) = resolved.project.as_ref() {
        agent = agent.with_project(project);
    }
    let mut agent = agent.with_session(store, session_id)?;

    eprintln!("session: {session_id}");

    let prompt = prompt.trim();
    if !prompt.is_empty() {
        let answer = agent.run(prompt).await?;
        println!("{answer}");
        return Ok(());
    }

    run_interactive(&mut agent).await
}

async fn run_interactive(agent: &mut Agent) -> CliResult<()> {
    eprintln!("Interactive chat. Type 'exit' or press Ctrl-D to quit.");
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    loop {
        eprint!("> ");
        std::io::stderr().flush()?;
        let Some(line) = lines.next_line().await? else {
            break;
        };
        let input = line.trim();
        if input.is_empty() {
            continue;
        }
        if matches!(input, "exit" | "quit") {
            break;
        }
        match agent.run(input).await {
            Ok(answer) => println!("{answer}"),
            Err(err) => eprintln!("error: {err}"),
        }
    }
    Ok(())
}

fn run_sessions(global: &GlobalArgs, command: SessionsCommand) -> CliResult<()> {
    let mut store = open_store(global)?;
    match command {
        SessionsCommand::List => {
            let sessions = store.list_sessions()?;
            if sessions.is_empty() {
                println!("no sessions");
            }
            for session in sessions {
                let title = session.title.as_deref().unwrap_or("(untitled)");
                println!("{}\t{}", session.id, title);
            }
        }
        SessionsCommand::Show { id } => {
            let session = store
                .get_session(id)?
                .ok_or_else(|| format!("session not found: {id}"))?;
            println!("session: {}", session.id);
            println!(
                "title: {}",
                session.title.as_deref().unwrap_or("(untitled)")
            );
            for message in store.load_messages(id)? {
                println!("{}", render_message(&message));
            }
        }
        SessionsCommand::Rename { id, title } => {
            if !store.rename_session(id, Some(&title))? {
                return Err(format!("session not found: {id}").into());
            }
            println!("renamed {id}");
        }
        SessionsCommand::Delete { id } => {
            if !store.delete_session(id)? {
                return Err(format!("session not found: {id}").into());
            }
            println!("deleted {id}");
        }
    }
    Ok(())
}
