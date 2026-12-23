use std::{
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream},
    process::ExitCode,
    time::Duration,
};

use clap::Parser;
use ipsum_server::{
    ApiKey, AppState, Console,
    config::{Cli, Command, Config},
    router,
};
use tokio::{net::TcpListener, sync::watch};

/// Name of the first API key in the console.
const STARTUP_KEY: &str = "Startup key";
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Some(Command::Healthcheck) => healthcheck(&cli.config),
        None => serve(cli.config),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn serve(mut config: Config) -> io::Result<()> {
    tracing_subscriber::fmt().with_target(false).init();

    let api_key = if let Some(key) = config.api_key.take() {
        ApiKey::from_plaintext(STARTUP_KEY, &key)
    } else {
        let (key, plaintext) = ApiKey::generate(STARTUP_KEY);
        println!("Generated API key (shown only once): {plaintext}");
        key
    };
    let console = if let Some(password) = config.console_password.take() {
        Console::new(&config.console_user, &password)
    } else {
        let (console, password) = Console::generate(&config.console_user);
        println!(
            "Generated console password for user '{}' (shown only once): {password}",
            config.console_user
        );
        console
    };

    let listener = TcpListener::bind((config.host, config.port)).await?;
    tracing::info!(address = %listener.local_addr()?, "ipsum-llm is ready");

    let (stop, stopped) = watch::channel(false);
    tokio::spawn(async move {
        shutdown_signal().await;
        tracing::info!("shutting down");
        let _ = stop.send(true);
    });

    let app = router(AppState::new(config, api_key, console));
    let server = axum::serve(listener, app).with_graceful_shutdown(wait_for(stopped.clone()));
    tokio::select! {
        result = server.into_future() => result,
        () = async { wait_for(stopped).await; tokio::time::sleep(SHUTDOWN_GRACE).await } => {
            tracing::warn!("some streams were still open and have been cut");
            Ok(())
        }
    }
}

async fn wait_for(mut stopped: watch::Receiver<bool>) {
    let _ = stopped.wait_for(|stopped| *stopped).await;
}

async fn shutdown_signal() {
    let interrupt = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
}

fn healthcheck(config: &Config) -> io::Result<()> {
    let timeout = Duration::from_secs(2);
    let host = if config.host.is_unspecified() {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else {
        config.host
    };
    let mut stream = TcpStream::connect_timeout(&SocketAddr::new(host, config.port), timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut status = [0; 12];
    stream.read_exact(&mut status)?;
    if status == *b"HTTP/1.1 200" {
        Ok(())
    } else {
        Err(io::Error::other("server is not healthy"))
    }
}
