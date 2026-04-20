use clap::Parser;

#[derive(Debug, Parser)]
struct Args {
    #[clap(long, env = "KOMRADE_PORT", default_value = "3000")]
    port: u16,
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    let app = komrade::router();

    tracing::info!("dimitri reporting for duty! (dev mode)");
    komrade::serve(app, args.port).await
}
